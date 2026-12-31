# Test coins: the tap

`[CANDIDATE]`. For a **public test network only**. The coins are worth nothing, nothing here is audited, and the tap has not yet run against a running network.

`agc-tap` is a command that sends a few test coins to an address, from a wallet kept for this and nothing else. It is not a service: it listens on nothing. A person (later, perhaps a community bot) runs it on the machine that has the wallet and a node.

In the commands, `PORT` is your node's gRPC port (18142 unless you changed it), `ADDRESS` is the asker's address, `KEY` is the tap's miner key and `COUNT` is a number of blocks. [`test_coins.py`](../../testnet/scripts/test_coins.py) runs these commands, taken from this page, on a private network on one machine.

## Asking for coins

Make a wallet and write down the seed words. Then print your address. It is long, about 1,200 characters; send it whole.

<!-- coins:wallet -->
```bash
agc-wallet create --network test
agc-wallet address --network test
```

Give the address to whoever runs the tap. The project has not yet named a place to ask. After the next block, look for the coins:

<!-- coins:check -->
```bash
agc-wallet scan --network test --node 127.0.0.1:PORT
agc-wallet list --network test
```

## Running the tap

You need a node of your own on the same machine (or reached through a tunnel to it), and the prover, as for any payment ([`../../circuits/plonk/README.md`](../../circuits/plonk/README.md)).

The node must also serve the miner: add `-p base_node.mining_enabled=true` to its start command. A node set up with [the install page](../install-and-join.md) refuses the miner without it.

Build the wallet, the tap and the miner, from the top of the clone:

<!-- coins:build -->
```bash
cd wallet
cargo build --release --locked --bin agc-wallet --bin agc-tap
cd ../node
cargo build --release --locked -p agc_node --bin agc_miner
cd ../wallet
```

Make the tap's wallet and print its miner key, 64 hex digits:

<!-- coins:tap-wallet -->
```bash
target/release/agc-wallet --wallet tap.agcw create --network test
target/release/agc-wallet --wallet tap.agcw city set 6          # any city: a payment names one
target/release/agc-tap --wallet tap.agcw --network test miner-key
```

**Fund it by mining, and in no other way.** Give the miner that key:

<!-- coins:mine -->
```bash
../node/target/release/agc_miner --grpc http://127.0.0.1:PORT --network testnet --difficulty 2 --coinbase-pk KEY --coinbase-tag 0000000000000000000000000000000000000000000000000000000000000000 --blocks COUNT
```

Any `--difficulty` above 1 makes the miner search for a proof of work until it meets the target the node names. Without the flag it does no work, and a TestNet node refuses the block. With no `--monerod`, the miner builds every block on one built-in Monero template. A TestNet chain stops accepting that template some thousands of blocks after it first saw it, so a tap that keeps mining needs `--monerod URL --xmr-addr ADDRESS` (see [`private-testnet.md`](private-testnet.md)).

The coins can be spent once the blocks have matured. A tap mined to one key shows everyone what it mined, which is why this wallet is used for nothing else.

To pay a request:

<!-- coins:pay -->
```bash
target/release/agc-tap --wallet tap.agcw --network test --node 127.0.0.1:PORT pay ADDRESS
```

It asks for the passphrase; `--passphrase-stdin` reads it from the first line of standard input. It is never an argument.

| Setting | Default | Meaning |
|---|---|---|
| `--amount AGC` | 10 | whole coins sent each time; the fee and the demurrage owed come on top |
| `--every-hours N` | 24 | one address is served once in this time |
| `--per-day N` | 20 | requests served in any 24 hours, over all addresses |
| `--network test` or `local` | `test` | `main` is refused, and so is a MainNet wallet file |

The settings come before `pay`, and the address is the one thing after it.

| Exit status | Meaning |
|---|---|
| 0 | sent: the node took the payment |
| 2 | refused by a limit; nothing sent |
| 3 | a payment was built but the node did not take it; it counts against the limits and may still arrive |
| 1 | anything else; nothing sent |

## The record and the limits

`tap.agcw.tap`, beside the wallet file, lists each request that counts: the recipient's key, the amount and the time. It is private to you. A request is written before the payment is built and taken out only if no payment was built. The wallet's lock lets one command use the wallet at a time, so a second request made at the same moment is told the wallet is in use. To let someone ask again early, remove their entry while the tap is not running. If the file is damaged the tap stops.

**Anyone can make any number of addresses.** The limit per address does not stop one person; `--per-day` is what bounds the loss. A bot should also limit by its own user names, pass the address as one argument without a shell, take no setting from what a user types, and not show users the error text, which names files on your machine.

## When it stops paying

- **After exit status 3** the wallet may build no other payment. With no answer from the node, offer the payment again: `agc-wallet --wallet tap.agcw submit FILE --node ...` (the message names the file). A payment the node **refused** stops all sending until a later scan lets it go, which takes a while, or until you run `agc-wallet abandon FILE` and accept its warning.
- **Not enough coins:** each payment holds the coin it spends until a block has it. Mine more, or wait for a block.
- Now and then, run `agc-wallet --wallet tap.agcw status --network test --node ...` to move finished payments out of the outbox.

The tap takes no key file and never signs with the Foundation key or the founder key. It does not spend coins paid to a one-time key, such as a Foundation payment to this wallet. Blocks mined with `--coinbase-keys` are one-time keys too: move them with `agc-wallet sweep` before the tap can use them.
