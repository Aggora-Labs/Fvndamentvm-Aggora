# Check that a download comes from the source

`[CANDIDATE]`. Nothing in AGC is audited, and nothing here clears I-9. A build that repeats says that the files come from this source. It says nothing about whether the source is safe.

You need a x86-64 Linux machine with `git` and Docker, a network connection, and (estimates, not yet measured) about 15 GB of free disk, 8 GB of memory and half an hour to an hour and a half. Rust and Go are not needed: the build installs its own, inside a container.

## Build

Take the commit that the download names (its file name holds the first 12 characters, and `MANIFEST.txt` the whole of it):

```sh
git clone https://github.com/Aggora-Labs/Fvndamentvm-Aggora.git agc
cd agc
git checkout COMMIT
bash toolchain/release_build.sh ~/agc-build
```

The script refuses a working tree with changes in it. It ends by printing the SHA-256 of the archive and of every file in it.

## Compare

Put the files you downloaded (the archive, `MANIFEST.txt`, `packages.txt` and `SHA256SUMS`) in one directory and compare:

```sh
python3 -I toolchain/release_compare.py ~/agc-build ~/agc-download
```

It ends with status 0 when every byte is the same. Otherwise it lists the files, the positions of the bytes that differ and, for a program, the sections they are in. Please report a difference: it is either a fault in the recipe or a sign that the download was not built from this source.

To try your own build on a clean system (this needs `python3` too):

```sh
bash toolchain/release_smoke.sh ~/agc-build
```

## What the archive holds

| Path | What it is |
|---|---|
| `bin/agc_node` | the node, for TestNet and LocalNet; it refuses MainNet |
| `bin/agc_miner` | the miner |
| `bin/agc-wallet` | the wallet |
| `plonk/agc_prover` | the program that proves a payment; the wallet starts it |
| `plonk/*.pk`, `plonk/*.vk` | the proving and verification keys |
| `agc-report.sh` | writes a [problem report](report-a-problem.md) to read and send |
| `MANIFEST.txt` | the commit, the image, the compiler versions and the system libraries each program needs |
| `SHA256SUMS` | the SHA-256 of every file |

The programs are built for Ubuntu 24.04. They are not promised to run on an older system.

## What is fixed

- The system: the `ubuntu:24.04` image by digest, and Ubuntu's packages as they stood at one moment ([`toolchain/release.env`](../../toolchain/release.env)).
- The compilers: Rust and Go at the versions in [`toolchain/pins.env`](../../toolchain/pins.env); Rust dependencies by `Cargo.lock` with `--locked`; Go dependencies from the source tree.
- The build: fixed paths, one CPU baseline (plain x86-64), no build ids, the commit's time as the only time, no feature flags, and an empty environment.
- The archive: sorted entries, one owner, one time.
- The prover, the two proving keys and the two verification keys must equal the hashes in `toolchain/pins.env`, or the build stops. The setup points they are made from must equal their pins too.

No published test key is in any program: the build runs [`testnet/scripts/check_no_localnet_seed.sh`](../../testnet/scripts/check_no_localnet_seed.sh) on each and stops if one is found.

## What is not proven

- **No difference between two machines has been ruled out in general.** The `release build` workflow builds one commit on two separate machines of one provider and compares them. Two machines that are alike can agree and a third, different one disagree. A build by someone outside the project is the real test.
- **Known differences: none recorded yet.** If the node or the wallet is found to differ, the bytes and the reason are written here.
- **You trust the tools.** The container image, Ubuntu's package archive, the Rust and Go distributions, the crates in `Cargo.lock` and the code in the Go `vendor` directory are taken as they are. The Rust installer is pinned by hash; the Rust toolchain it then downloads is checked by the installer against the Rust project's own index, not by a hash in this repository.
- **You trust the setup.** The proving keys rest on Aztec's Ignition ceremony, on the assumption that at least one participant was honest.
- **The download's signature** is a separate matter: a matching build shows where a file came from, not who published it.
- The services the recipe fetches from (Docker Hub, snapshot.ubuntu.com, static.rust-lang.org, go.dev, crs.aztec.network, crates.io and GitHub) must still serve the same files. When one does not, the build stops; it does not take something else.
