# Install a node and join a network

`[CANDIDATE]`. Nothing in AGC is audited. This is research software, and coins of a test network are worth nothing.

**There is no public testnet yet.** No release is published and no first contact is named, so today these commands join only a private network that you or someone you know runs. When a testnet exists, its operators will give you a **network name** and one or more **first-contact addresses**. Those two lines in step 3 are all you change. Do not use addresses you found somewhere else.

## What you need

- A fresh **Ubuntu 24.04** on x86-64 (a machine, a virtual machine or a container) with internet access.
- About 4 GB of memory and 10 GB of free disk. The first build took 20 to 30 minutes on eight processors.
- A correct clock: a node refuses blocks stamped too far ahead of it. On a machine with `systemd`, `timedatectl` must say `System clock synchronized: yes`.
- No open port. Your node calls the others.

Run the blocks in order, in one terminal.

## 1. Install the packages, as root

Run this one block as root (`sudo -i`, then `exit` when it is done). Run everything after it as your own user. A new container has only root: make a user with `useradd -m -s /bin/bash me`, then `su - me`.

<!-- join:packages -->
```sh
apt-get update
apt-get install -y --no-install-recommends ca-certificates curl git build-essential cmake pkg-config perl protobuf-compiler libprotobuf-dev libssl-dev libsqlite3-dev libudev-dev
```

## 2. Build the node

This installs the pinned Rust version and builds with the locked dependencies. The installer runs only if its hash is the one written here. Each line ends in `&&`, so the block stops at the first command that fails.

<!-- join:build -->
```sh
curl --proto '=https' --tlsv1.2 -sSfLo rustup-init https://static.rust-lang.org/rustup/archive/1.28.2/x86_64-unknown-linux-gnu/rustup-init &&
echo "20a06e644b0d9bd2fbdbfd52d42540bdde820ea7df86e92e533c073da0cdd43c  rustup-init" | sha256sum -c &&
chmod +x rustup-init &&
./rustup-init -y --profile minimal --default-toolchain 1.95.0 &&
. "$HOME/.cargo/env" &&
git clone https://github.com/Aggora-Labs/Fvndamentvm-Aggora.git &&
cd Fvndamentvm-Aggora/node &&
cargo build --release --locked -j 2 -p agc_node --bin agc_node &&
mkdir -p "$HOME/agc/bin" &&
cp target/release/agc_node "$HOME/agc/bin/" &&
cd "$HOME"
```

This builds the newest `main`. If the network's operators name a commit, run `git checkout` with it in the clone before `cargo build`.

## 3. Name the network

Change the first two lines. For several first contacts, write `'"FIRST", "SECOND"'`. In a new terminal, run this block again before any later one.

<!-- join:network -->
```sh
NETWORK=testnet
SEEDS='"PUBLIC_KEY::/ip4/ADDRESS/tcp/18189"'
NODE_DIR="$HOME/agc"
```

## 4. Set up

<!-- join:setup -->
```sh
"$NODE_DIR/bin/agc_node" --network "$NETWORK" --base-path "$NODE_DIR" --init --non-interactive-mode
echo "peer_seeds = [$SEEDS]" > "$NODE_DIR/$NETWORK/config/seeds.toml"
"$NODE_DIR/bin/agc_node" --network "$NETWORK" --print-genesis-id
```

The last line prints your program's **genesis id**. It must be the same as the network's: nodes with different ids do not talk to each other.

## 5. Start

<!-- join:start -->
```sh
nohup "$NODE_DIR/bin/agc_node" --network "$NETWORK" --base-path "$NODE_DIR" --non-interactive-mode -p base_node.http_wallet_query_service.port=9005 > "$NODE_DIR/node.out" 2>&1 &
echo $! > "$NODE_DIR/node.pid"
```

The node keeps running when you close the terminal. It does **not** start again after a reboot or a crash: for that, use a service (see [the seed guide, step 4](operations/seed-operator.md#4-start-it), and change its paths).

Many `WARN` lines about rejected blocks at the start are expected: the node runs its own rules on made-up blocks to work out the genesis id.

## 6. What to watch

Give it three minutes to find the others, then:

<!-- join:watch -->
```sh
curl -s http://127.0.0.1:9005/get_agc_tip; echo
curl -s http://127.0.0.1:9005/get_agc_alerts; echo
curl -s 'http://127.0.0.1:9005/get_agc_hash_at?height=10'; echo
grep AGC_ALERT "$NODE_DIR/$NETWORK/log/base_node/base_layer.log" || true
df -h "$NODE_DIR"
```

**Healthy** is `"health":"healthy"`, `"alerts":[]` and a `height` that keeps up with the network. **You are at the tip** when your `height` and `hash` match those of a node you trust. The third line gives your hash at height 10 (or an error, on a younger chain): change the number to compare at any height. A different hash at the same height means a different chain.

| You see | It means | Do |
|---|---|---|
| `no_peers`, height stays 0 | nobody answers | check `SEEDS`, the network name and that outbound TCP is allowed; [stop and start](#stop-start-and-start-over) |
| `no_outbound` | others call you, but you reached none | check `SEEDS` and outbound TCP |
| `range_concentrated` | more than half of the peers you called share one address range | expected on a small private network; otherwise add first contacts from other networks |
| `stale` | no new block for a while | if others have newer blocks, restart; if not, the miners are quiet |
| `work_not_arriving`, `gate_held` | a peer has more work, or is holding your sync, and few blocks reach you | compare your tip; restart with another first contact |
| `blocks_slow` | blocks have reached you far too slowly for about half an hour | compare your tip with a node you trust; if yours is behind, restart with another first contact |
| `other_history` | a peer holds another chain that parts too deep to switch to | compare with nodes you trust; if yours is the odd one, [start over](#stop-start-and-start-over) |
| `other_chain_claimed`, `no_way_back_soon` | a peer says your node is on a chain with less work. It may be wrong, but after 1,440 blocks your node cannot go back by itself | compare the block it names with a node you trust, then [these steps](operations/incident-runbook.md#25-a-peer-says-it-is-on-another-chain-with-more-work) |
| `clock_wrong` | your clock, or many miners' clocks, are wrong | turn on time synchronisation |
| `pruned_history` | the peers you asked no longer have the old blocks you need. Most nodes keep about one day of full blocks, so this can happen from the second day on, to a new node or one that was off for more than a day | wait a few minutes: your node calls its first contacts, one a minute, to find one that keeps every block. If the alert stays, put a node that keeps every block in `pinned_peers` and restart ([how](operations/eclipse-runbook.md)) |
| `cannot_follow`, or health `stuck:` | your node is on a branch it will not leave by itself | [start over](#stop-start-and-start-over) |
| health `poisoned:`, or the node has ended | its stored chain is damaged, or the disk is full | read the end of `$NODE_DIR/node.out`, free disk space, [start over](#stop-start-and-start-over) |
| `verifier_fault` | your program cannot check proofs | build again; do not rely on this node until it is gone |
| no answer to `curl` for some minutes | it may be switching to a longer chain | wait; do not restart on silence alone |

More on each: the [incident runbook](operations/incident-runbook.md) and, for the peer alerts, the [eclipse runbook](operations/eclipse-runbook.md). To ask for help, see [report a problem](operations/report-a-problem.md).

## Stop, start, and start over

**Stop** (Ctrl-C does not stop a node started as above):

<!-- join:stop -->
```sh
kill "$(cat "$NODE_DIR/node.pid")"
while kill -0 "$(cat "$NODE_DIR/node.pid")" 2>/dev/null; do sleep 1; done
```

**Start** again with the block of step 5.

**Start over:** stop the node, throw away its copy of the chain and what it learned about peers, and start it again. Your settings, first contacts and node identity stay. It fetches the chain again from the beginning.

<!-- join:wipe -->
```sh
rm -rf "$NODE_DIR/$NETWORK/data"
```

**Update:** stop the node, run `git pull` in the clone, then in its `node` folder the `cargo build` and `cp` lines of step 2, and start it. After a testnet reset the node tells you what to move aside: see [after a testnet reset](getting-started.md#after-a-testnet-reset). To keep the old program and be able to return to it, use [upgrade a node, and go back](upgrade-and-go-back.md).

## What this page does not cover

A wallet (see [getting started](getting-started.md#use-the-wallet)), [mining](operations/mine-a-block.md), [paying someone](operations/pay.md), running a node that others can call ([first contacts](operations/seed-operator.md)), building the files of a release and comparing them ([verify a build](operations/verify-a-build.md)), and other systems than Ubuntu on x86-64.
