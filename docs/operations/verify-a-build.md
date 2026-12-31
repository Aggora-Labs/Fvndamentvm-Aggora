# Check that a download comes from the source

`[CANDIDATE]`. Nothing in AGC is audited, and nothing here clears I-9. No check on this page says that the software is safe to run.

**No release is published, and the project signs nothing.** The only files made for you to download are the artifacts of the `release build` workflow: it is started by hand, you need a GitHub account to fetch them, and they are deleted after 3 days. Otherwise, [build them yourself](#build).

## Check a file you downloaded

There are three checks. They prove different things:

| Check | Accepted means | It does not mean |
|---|---|---|
| [Checksums](#1-checksums-did-it-arrive-whole) | the files are the ones `SHA256SUMS` was written for | that the project made them |
| [GitHub's record](#2-githubs-record-where-did-it-come-from) | the project's workflow, run on `main`, handled a file with exactly these bytes | that the source is good, or that anyone approved the file |
| [Your own build](#3-your-own-build-does-it-come-from-the-source) | the files are what this source builds | that the source is safe |

Put the files (the archive, `MANIFEST.txt`, `packages.txt` and `SHA256SUMS`) in one directory, here `~/agc-download`.

### 1. Checksums: did it arrive whole?

<!-- verify:checksums -->
```sh
cd ~/agc-download
sha256sum --strict -c SHA256SUMS
```

Accepted: three lines that end in `OK`. A changed file is named with `FAILED`, and the command ends with status 1: do not use it. A line of the list that cannot be read also ends it with status 1 (`--strict`).

**This alone does not protect you from anyone.** `SHA256SUMS` comes from the same place as the files, so whoever can change a file can write a new checksum for it. It finds a broken or cut-off download. It helps against a changed file only if you got `SHA256SUMS`, or its lines, from somewhere that the person who changed the file could not reach.

The `SHA256SUMS` inside the archive lists the files of the archive. It is no stronger, and it does not notice a file that was *added*.

### 2. GitHub's record: where did it come from?

When the `release build` workflow runs on `main` and its comparison and clean-system jobs pass, it asks GitHub for a [build provenance attestation](https://docs.github.com/en/actions/security-for-github-actions/using-artifact-attestations) of the four files. The signature is made with a short-lived certificate in the workflow's name, not with a key that the project keeps, and it is written to Sigstore's public log. **Files from a run before this step was added have none.**

You need GitHub's `gh`, version 2.68.0 or later (Ubuntu 24.04's own package is older: see [cli.github.com](https://cli.github.com)), logged in with `gh auth login`. Put the whole commit from `MANIFEST.txt` in place of `COMMIT`:

<!-- verify:record -->
```sh
cd ~/agc-download
for f in agc-*.tar.gz SHA256SUMS; do
  gh attestation verify "$f" \
    --repo Aggora-Labs/Fvndamentvm-Aggora \
    --signer-workflow Aggora-Labs/Fvndamentvm-Aggora/.github/workflows/release-build.yml \
    --source-ref refs/heads/main \
    --source-digest COMMIT && echo "ACCEPTED: $f" || echo "REFUSED: $f"
done
sha256sum --strict -c SHA256SUMS
```

You must see two `ACCEPTED` lines, then three `OK` lines, which tie `MANIFEST.txt` and `packages.txt` to the accepted `SHA256SUMS`. After any `REFUSED` line, those `OK` lines mean nothing. A file with one changed byte is refused, because GitHub holds no record for it. Keep all the options: without `--source-ref`, a record from a branch that never reached `main` would pass.

`MANIFEST.txt` is one of the files under test, so it cannot tell you which commit you *should* have. Check that the commit is one you meant to get, on `main` in the repository.

**What it does not prove.** It rests on GitHub and on Sigstore. Anyone who can put a change on `main` can change the source or the workflow and get a valid record for the result. It does not say that the founder or anyone else chose this file as a release, or that it is the newest one.

### 3. Your own build: does it come from the source?

This is the check that does not take GitHub's word for what is in the files.

You need a x86-64 Linux machine with `git` and Docker, a network connection, and (estimates, not yet measured) about 15 GB of free disk, 8 GB of memory and half an hour to an hour and a half. Rust and Go are not needed: the build installs its own, inside a container.

#### Build

Take the commit that the download names (its file name holds the first 12 characters, and `MANIFEST.txt` the whole of it):

<!-- verify:build -->
```sh
git clone https://github.com/Aggora-Labs/Fvndamentvm-Aggora.git agc
cd agc
git checkout COMMIT
bash toolchain/release_build.sh ~/agc-build
```

The script refuses a working tree with changes in it. It ends by printing the SHA-256 of the archive and of every file in it.

#### Compare

Still in the `agc` folder:

<!-- verify:compare -->
```sh
python3 -I toolchain/release_compare.py ~/agc-build ~/agc-download
```

It ends with status 0 when every byte is the same. Otherwise it ends with status 1 and lists the files, the positions of the bytes that differ and, for a program, the sections they are in (of an archive too damaged to open, only the positions). Please report a difference: it is either a fault in the recipe or a sign that the download was not built from this source.

To try your own build on a clean system (this needs `python3` too):

<!-- verify:smoke -->
```sh
bash toolchain/release_smoke.sh ~/agc-build
```

## Tested how

`toolchain/test_verify_a_build.py` runs the blocks of checks 1, 2 and 3 (compare only), as written here, on small stand-in files: unchanged files are accepted, and one changed byte in any of the four files is refused. In check 2, a stand-in takes the place of `gh`, so **GitHub's answer is not tested**. The two builds are not run.

## What the archive holds

| Path | What it is |
|---|---|
| `bin/agc_node` | the node, for TestNet and LocalNet; it refuses MainNet |
| `bin/agc_miner` | the miner |
| `bin/agc-wallet` | the wallet |
| `plonk/agc_prover` | the program that proves a payment; the wallet starts it |
| `plonk/*.pk`, `plonk/*.vk` | the proving and verification keys |
| `agc-report.sh` | writes a [problem report](report-a-problem.md) to read and send |
| `seeds.toml` | the [first contacts](seed-operator.md#first-contacts) of a node; it names none |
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
- **Who published a file.** The project signs no file and no checksum. A matching build shows that a file comes from a commit, and GitHub's record shows which workflow handled it; neither shows that the project released it.
- The services the recipe fetches from (Docker Hub, snapshot.ubuntu.com, static.rust-lang.org, go.dev, crs.aztec.network, crates.io and GitHub) must still serve the same files. When one does not, the build stops; it does not take something else.
