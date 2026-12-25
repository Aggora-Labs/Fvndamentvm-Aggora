# Report a problem

`[CANDIDATE]`. Nothing in AGC is audited, and nothing here clears I-9.

One command writes one text file that describes your node. **It sends nothing anywhere.** You read the file, and you decide whether to send it.

**A possible security problem is never a GitHub issue.** Send it privately, as [`SECURITY.md`](../../SECURITY.md) says. That includes anything that could create or take coins, split the chain, stop other people's nodes, or reveal who paid whom.

## Make it

In the folder of the release archive:

```sh
./agc-report.sh
```

It writes `agc-report-<time>.txt` in the current folder, readable by you alone. It never overwrites a file. From a copy of the source it is `bash toolchain/agc-report.sh --programs <folder of the unpacked archive>`.

| Option | When |
|---|---|
| `--network testnet\|localnet\|mainnet` | your node keeps more than one network under its base path (the first found of these is taken: testnet, localnet, mainnet) |
| `--base-path DIR` | you start the node with `--base-path` (default `~/.tari`) |
| `--http-port N` | you changed the port of the node's read server (default 9005 on TestNet, 9003 on LocalNet) |
| `--miner-log FILE` | the miner keeps no log file: give a file that holds what it printed |
| `--wallet-log FILE` | the wallet keeps no log file either: the same |

To keep what a program prints, run it with its output also going to a file, for example `./bin/agc_miner ... 2>&1 | tee miner.txt`. **Do not do this with `agc-wallet create` or `restore`**: they show your seed words.

It works when the node is stopped or does not start. Each thing it could not read has a line that begins `could not read`.

It is a shell script, not a command of the node, so that it still runs when the node does not, and so that you can read what it does.

## What it writes

- The version of the node, miner and wallet, the source commit of the archive, and the SHA-256 of each program and of the prover, compared with `SHA256SUMS`. The prover is not started.
- The network, and the genesis id of your programs and of the running node.
- The Linux distribution and kernel number, the number of processors, memory, the size and free space of the disk that holds the node's data.
- While the node runs: how long it has run, how many connections it has with other machines (in and out), its height, the hash of its newest block, its health word, and the names of the alerts it has raised.
- From `config.toml`: only `prune_proofs`, `mining_enabled`, `grpc_enabled`, `second_layer_grpc_enabled` and `mempool_max_bytes`, and only when the value is `true`, `false` or a number.
- The last lines of the node's `base_layer.log`, `network.log` and `other.log`, and of the two files you name, each at most 120 lines, taken from the newest 2 MB of each file. Lines that differ only in their time are written once, with the first time, the last time and how often. The whole report is at most 128 KiB.

## What it leaves out, and why

A log line can hold anything that the program was told or was sent. So the script does not remove secrets from lines: **it writes only what it knows**. It does not copy a line of a log.

- For a warning or an error of the node: the time, the level, the part of the program and the place in the source. The message is written only if it is one of a few known ones (the connectivity, the name of an alert, the exit code, the version at start, the count of dropped items with the name of its counter but not the words about a peer that follow), and then only its fixed words and numbers.
- An information line is left out unless it is one of those.
- From the miner: block heights, how often it failed, and which of seven fixed troubles it named. From the wallet: whether it could not reach the node, a command it did not understand, and the place of a crash.
- Never read at all: `grpc.log` and `messages.log` (they record your own requests and your peers' messages), the wallet file, key files, the node's identity file, the peer database and the environment.

So the report holds no key, seed word, view key, address, amount, note, payment id, nullifier, city choice, IP address, host name, user name or home path. The price is that it often says where something went wrong and not what. Somebody who helps you may ask for one more line: read it first.

The block hash and the genesis id are public: every node of the network has them.

## Read it before you send it

Open the file in any text viewer (`less agc-report-*.txt`) and read all of it. Two things in it are yours to judge:

- **Times.** Lines carry the clock of your machine. A warning at the moment you sent a payment tells a reader when you were busy. Delete any line you do not want to give.
- **Your machine.** The sizes of its memory and disk, and its system.

If you find anything secret in it, do not send it, and report that privately as [`SECURITY.md`](../../SECURITY.md) says: it is a fault of this script.

## Send it

Open a [bug report](https://github.com/Aggora-Labs/Fvndamentvm-Aggora/issues/new?template=bug.yml), say what you did and what you expected, and attach the file. An issue is public for good.

## Limits

- A log message that the script does not know is left out, so a new kind of fault may show only its place.
- The connection counts need the report to run as the user who runs the node, and count the first `agc_node` process.
- The script has been tried on the logs of one real node of a private ten-node network, not on a node of a public network.
