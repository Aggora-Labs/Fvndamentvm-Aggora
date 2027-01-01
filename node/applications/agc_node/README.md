# Minotari base node

# OSX
## Installation from binaries

If you've downloaded binaries from [the Tari homepage](https://tari.com/downloads), then installing the base node is
relatively simple.

1. Extract the contents of the zip archive to a convenient location (e.g. `/Users/your_name/tari_node`). Since you're
   reading this file, you've probably done this already.
2. Give the `minotari_node` executable permission to run on your machine. Right-click on the `minotari_node`
   executable in Finder, select `Open`, and then click `Open`. The node will exit with an error, but this is fine; all
   we wanted to do is tell your Mac that it's ok to run this program.
3. Run `install.sh` by double clicking on it, or entering `./install.sh` in a terminal.
4. When you see the node prompt, you're good to go!

```
>> help 
Available commands are: 
help, version, get-chain-metadata, list-peers, reset-offline-peers, ban-peer, unban-peer, list-connections,
discover-peer, search-stxo, whoami, get-state-info, quit, exit
```



### Prerequisites

#### Linux
```
sudo apt-get install git curl build-essential cmake clang pkg-config libssl-dev libsqlite3-dev sqlite3
```

Then install `rustup`, which installs the pinned Rust version by itself. The installer runs only if its hash is the one written here:

```bash
curl --proto '=https' --tlsv1.2 -sSfLo rustup-init https://static.rust-lang.org/rustup/archive/1.28.2/x86_64-unknown-linux-gnu/rustup-init &&
echo "20a06e644b0d9bd2fbdbfd52d42540bdde820ea7df86e92e533c073da0cdd43c  rustup-init" | sha256sum -c &&
chmod +x rustup-init &&
./rustup-init -y --profile minimal --default-toolchain 1.95.0 &&
. "$HOME/.cargo/env"
```
### From source

```
cargo install minotari_node
```

## Configuration
