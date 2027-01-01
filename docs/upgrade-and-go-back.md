# Upgrade a node, and go back

`[CANDIDATE]`. Nothing in AGC is audited.

This page is for a node installed as in [install a node and join a network](install-and-join.md): a clone in `~/Fvndamentvm-Aggora`, the program in `~/agc/bin`, the node's data in `~/agc`. **There has been no release yet**, so a version here is a commit of `main`.

## What is kept, and when

Upgrading and going back change programs. They delete nothing.

| Where | Holds | Upgrade or go back |
|---|---|---|
| `~/agc/<network>/data` and `peer_db` | the node's copy of the chain, and what it learned about peers | used again as they are |
| `~/agc/<network>/config` | settings, first contacts, the node's identity | used again as it is |
| your wallet's folder | the wallet file, `outbox/`, `archive/` | used again as it is |

**This holds between two versions with the same rules.** A network's rules have one name, the **genesis id**, which every program prints. Two versions that print the same id follow the same chain. A version that prints another id has other rules: see [below](#a-version-with-other-rules).

## Upgrade

Run the blocks in order, in one terminal, as the user who owns the node. The node keeps running while the new version is built. On a machine with 4 GB of memory, stop it first ([step 1 of the switch](#switch)).

### 1. Say what you upgrade

Change what differs for you. `TARGET` is the commit the network's operators name, or `origin/main` for the newest. `NETWORK` is the node's name for the network and `WALLET_NETWORK` the wallet's (`test` for `testnet`, `local` for `localnet`).

<!-- upgrade:set -->
```sh
NETWORK=testnet
WALLET_NETWORK=test
NODE_DIR="$HOME/agc"
WALLET_DIR="$HOME/agc-wallet"
TARGET=origin/main
```

### 2. Keep what you run now

Run this **once** for each upgrade: a second run after the switch would overwrite the old program with the new one.

<!-- upgrade:keep -->
```sh
cp "$NODE_DIR/bin/agc_node" "$NODE_DIR/bin/agc_node.before"
```

If you use the wallet from the same clone, keep its program too, and a copy of its folder:

<!-- upgrade:keep-wallet -->
```sh
cp "$HOME/Fvndamentvm-Aggora/wallet/target/release/agc-wallet" "$NODE_DIR/bin/agc-wallet.before"
cp -a "$WALLET_DIR" "$WALLET_DIR.before"
```

The copy of the folder is for an accident, not for going back: you go back with the same wallet file. An old copy does not know what you did since it was made.

### 3. Build the new version

<!-- upgrade:build -->
```sh
. "$HOME/.cargo/env"
cd "$HOME/Fvndamentvm-Aggora"
git fetch origin
git checkout --detach "$TARGET"
(cd node && cargo build --release --locked -j 2 -p agc_node --bin agc_node)
```

With the wallet:

<!-- upgrade:build-wallet -->
```sh
(cd wallet && cargo build --release --locked -j 2)
```

### 4. Compare the rules before you switch

<!-- upgrade:compare -->
```sh
"$NODE_DIR/bin/agc_node.before" --network "$NETWORK" --print-genesis-id
node/target/release/agc_node --network "$NETWORK" --print-genesis-id
```

**The two lines must be the same.** If they are not, do not switch unless the network's operators have said that the network moved to the new rules: read [a version with other rules](#a-version-with-other-rules).

### <a id="switch"></a>5. Switch

Stop the node:

<!-- upgrade:stop -->
```sh
kill "$(cat "$NODE_DIR/node.pid")"
while kill -0 "$(cat "$NODE_DIR/node.pid")" 2>/dev/null; do sleep 1; done
```

Put the new program in place:

<!-- upgrade:swap -->
```sh
cp node/target/release/agc_node "$NODE_DIR/bin/agc_node"
```

Start it, as before:

<!-- upgrade:start -->
```sh
nohup "$NODE_DIR/bin/agc_node" --network "$NETWORK" --base-path "$NODE_DIR" --non-interactive-mode -p base_node.http_wallet_query_service.port=9005 > "$NODE_DIR/node.out" 2>&1 &
echo $! > "$NODE_DIR/node.pid"
```

Give it a minute, then look. The height must be at least what it was, and the version line names the new commit:

<!-- upgrade:check -->
```sh
curl -s http://127.0.0.1:9005/get_agc_tip; echo
"$NODE_DIR/bin/agc_node" --version
```

## Go back

The same switch with the program you kept. **Stop** the node with the block of step 5, then:

<!-- upgrade:back -->
```sh
cp "$NODE_DIR/bin/agc_node.before" "$NODE_DIR/bin/agc_node"
```

and **start** it with the block of step 5. The node keeps the blocks it took while it ran the new version.

With the wallet, put the old program back. It opens the same wallet file:

<!-- upgrade:back-wallet -->
```sh
cp "$NODE_DIR/bin/agc-wallet.before" "$HOME/Fvndamentvm-Aggora/wallet/target/release/agc-wallet"
```

## A version with other rules

It is refused by name, and nothing is changed. This is the same whether it is newer or older than what you ran.

**The node does not start** on a data directory that holds a chain of another genesis. It ends with:

> This node did not start. Its data directory holds a chain that starts from another genesis (*id of the data*) than this program's *network* chain (*id of the program*). […] Nothing was changed or deleted. To start again, run this one command, then start the node as before:

and one `mv` command that sets the old chain aside under another name. **Run it only if the network really moved to the new rules.** If you only tried another version, put your program back (the blocks of [go back](#go-back)) and start it: it goes on from where it stopped.

If you already ran the `mv` command and want the old chain again: stop the node, rename the folder the node made since out of the way, and give the old folder back its name (the two names are in the command you ran).

**The wallet** shows nothing recorded on a chain of other rules. It says `This wallet file was last scanned on a … chain that starts from another genesis than this program's` and names one `rescan` command, which forgets what was scanned and reads the node's chain; your seed and keys stay. Run it only on the network you mean to follow.

**Peers** of other rules do not exchange blocks with yours. A node says on its console `A peer starts its chain from another genesis than this node, so one of the two is out of date.`

## When going back may not work

A later version may write the data in another format, even with the same rules. No version converts it:

- **The node** then does not start, says `Its data directory was written by another version of the node (store format …)` and names the same kind of `mv` command. Running it fetches the whole chain again from your peers, which needs peers that still keep it.
- **The wallet file** is rewritten in the newest format its program knows. An older program may refuse it with `unknown file version`. Use the newer program.

The two commits this page was tested on have the same formats, so neither case has been run. The [changelog](../CHANGELOG.md) is where a change of format or of rules is announced.

## Tested how

`testnet/scripts/upgrade_and_back.py` runs the blocks of this page on real builds of two commits, on a two-node private network on one machine, with a wallet that is paid, pays and is read before and after each change; then it starts a third commit, with other rules, against the same files. It was not run on a public network, on two machines, on another system than Ubuntu on x86-64, or with a pruning node.
