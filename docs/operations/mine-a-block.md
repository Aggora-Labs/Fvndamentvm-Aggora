# Mine a block

`[CANDIDATE]`. For a **test network only**. The coins are worth nothing and nothing here is audited.

**There is no public testnet yet.** No release is published and no first contact is named, so today these commands work only on a private network that you or someone you know runs.

You mine one block with the downloaded programs alone: no source code, no compiler and no Monero program. [`mine_block.py`](../../testnet/scripts/mine_block.py) runs the commands below, taken from this page, in an empty Ubuntu 24.04 container against a private network.

## What you need

- The release archive, `agc-…-linux-x86_64.tar.gz`, in `~/agc-download`. [Check a download](verify-a-build.md) says how to get it and how to check that it comes from the source.
- A fresh **Ubuntu 24.04** on x86-64. Nothing else has to be installed.
- A correct clock: a miner stamps its blocks from it. See [keep the clock right](../getting-started.md#keep-the-clock-right).
- From the network's operators: one **first-contact address**.
- Under 0.4 GB of memory for the miner, measured in the mode used here ([private testnet](private-testnet.md), "What differs from LocalNet"). What a node needs on a home computer has not been measured.

## How long it takes

`[ESTIMATE]`, not a measurement of your computer.

A test network's lowest difficulty is **60,000**. It means that one block takes **60,000** hashes on average. On a busy laptop with 8 threads, in the light mode that the commands below use, **143 H/s** was measured ([private testnet](private-testnet.md)). So:

    60,000 hashes / 143 H/s = about 420 s, about 7 minutes on average

Luck plays a large part. 1 block in 20 takes more than 3 times the average (about 21 minutes), and 1 in 100 more than 4.6 times (about 32 minutes). Step 3 measures your own computer: `60,000 / hashes_per_second` is your average in seconds.

This holds while the difficulty stays at its lowest. When others mine, it rises, your average grows with it, and someone else may find the block first. Your miner then starts on the next one.

## 1. Unpack

<!-- mine:unpack -->
```sh
cd ~/agc-download
tar -xzf agc-*.tar.gz
cd agc-*-linux-x86_64
sha256sum -c SHA256SUMS
```

Every line must end in `OK`. Run every later command from this folder.

## 2. Start your node

Change the address in the first line.

<!-- mine:network -->
```sh
SEEDS='"PUBLIC_KEY::/ip4/ADDRESS/tcp/18189"'
```

<!-- mine:node -->
```sh
bin/agc_node --network testnet --base-path ~/agc --init --non-interactive-mode
echo "peer_seeds = [$SEEDS]" > ~/agc/testnet/config/seeds.toml
bin/agc_node --network testnet --print-genesis-id
nohup bin/agc_node --network testnet --base-path ~/agc --non-interactive-mode -p base_node.mining_enabled=true > ~/agc/node.out 2>&1 &
echo $! > ~/agc/node.pid
```

The **genesis id** printed must be the same as the network's. `base_node.mining_enabled=true` lets the miner ask your node for work; without it the node refuses the miner. The miner and the wallet reach the node on this machine only (`127.0.0.1:18142`).

Give the node a few minutes to find the network. [Install and join](../install-and-join.md#6-what-to-watch) says what to watch.

## 3. Measure your computer

No node is asked. It prints one line with `hashes_per_second`.

<!-- mine:rate -->
```sh
bin/agc_miner --hashrate-seconds 10
```

## 4. Make a wallet

The block's reward goes to your wallet. Write down the seed words.

<!-- mine:wallet -->
```sh
bin/agc-wallet create --network test
```

## 5. Ask for the next height

<!-- mine:probe -->
```sh
bin/agc_miner --grpc http://127.0.0.1:18142 --network testnet --probe
```

It prints one line. `height` is the number of the next block, and `target_difficulty` is what that block must reach.

## 6. Make your keys

Each block you mine pays its own key, one for each height. Write the `height` from step 5 in place of `HEIGHT`.

<!-- mine:keys -->
```sh
bin/agc-wallet coinbase-keys --from HEIGHT --count 100 --network test > ~/agc/keys.txt
```

The file holds no secret key. Keep it to yourself all the same: it says which blocks are yours. It covers 100 heights. If the chain has moved past them, make it again.

## 7. Mine one block

<!-- mine:mine -->
```sh
bin/agc_miner --grpc http://127.0.0.1:18142 --network testnet --difficulty 60000 --coinbase-keys ~/agc/keys.txt --blocks 1
```

The miner searches until it meets the difficulty your node names. When it prints a line that starts with `{`, **your node has accepted the block**: the line has its `height` and `hash`, and `achieved` is the difficulty your hash reached.

To see that it is the newest block of the chain, ask again:

<!-- mine:check -->
```sh
bin/agc_miner --grpc http://127.0.0.1:18142 --network testnet --probe
```

`tip_hash` is your block's `hash` (unless someone has mined on top of it since). A block is not safe from being undone yet: see [how long to wait](pay.md#how-long-to-wait).

The reward appears in your wallet after **6 more blocks** on a test network (mainnet differs). To see it and to spend it, see [pay someone](pay.md).

## Stop the node

<!-- mine:stop -->
```sh
kill "$(cat ~/agc/node.pid)"
while kill -0 "$(cat ~/agc/node.pid)" 2>/dev/null; do sleep 1; done
```

## When it stops working

**A miner from an older release stops after about 6 days.** Without a Monero node, the miner uses a built-in Monero template. Releases built before this page's change kept one seed in it for ever, and a chain refuses a seed more than 8,256 blocks after its first use ([consensus register](../consensus-register.md), `max_randomx_seed_height`). The miner now changes the seed every 4,096 blocks and asks your node for the block it is made from ([private testnet](private-testnet.md)). If your node does not allow that read (`get_agc_public_notes`), the miner stops and says so.

To report a problem, see [report a problem](report-a-problem.md).
