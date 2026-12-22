# Story 19.16, T0: the premise re-checked and the pins settled (server, 2026-12-11)

`[CANDIDATE]`. Every probe below was made from the server (server) on 2026-12-11 between 16:02 and 16:15 UTC; nothing was built.

## The machine

`nproc` 12; `free -g`: 14 GB total, 13 GB available (16:02). The ten-node network was down; the only other work on the machine was the loop's development session of Story 19.17b (reading, no build, no run) in its own worktree.

## The two new pins (`toolchain/pins.env`, `P2POOL_BIN_*` and `XMRIG_*`)

| what | URL answered | the hash the maintainer published | the hash of the file fetched | the signature |
|---|---|---|---|---|
| P2Pool v4.18.1 release binary, `p2pool-v4.18.1-linux-x64.tar.gz`, 4,869,207 bytes | `curl -I`: HTTP/2 302 (GitHub's release redirect) | `eeab5aca0edf4756cb295c5fda5b2d5344208aecbbdcb2ffd8471dfe14e6c2c5` (`sha256sums.txt.asc` of the release, its `Name:`/`Size:`/`SHA256:` block) | `eeab5aca...e6c2c5`: the same, and the same as the spec's | `gpg --verify sha256sums.txt.asc`: **Good signature from "SChernykh <sergey.v.chernykh@gmail.com>"**, RSA key `1FCAAB4D3DC3310D16CBD508C47F82B54DA87ADF`, made 2026-09-22 15:39:32 UTC. The key was fetched from `keys.openpgp.org` and `keyserver.ubuntu.com` into a throwaway `GNUPGHOME`; it is not certified by any key we trust ("There is no indication that the signature belongs to the owner"): the check ties the hashes to that key, not the key to the person |
| xmrig v6.27.0 static build, `xmrig-6.27.0-linux-static-x64.tar.gz`, 3,931,027 bytes | `curl -I`: HTTP/2 302 | `1357440946eff0ee02042473c2da96b0543f88ba4e45d9abde62ec7eb428ccdb` (the release's `SHA256SUMS`) | `13574409...428ccdb`: the same, and the same as the spec's | `gpg --verify SHA256SUMS.sig SHA256SUMS`: **Good signature from "XMRig <support@xmrig.com>"**, RSA key `9AC4CEA8E66E35A5C7CDDC1B446A53638BE94409`, made 2026-11-23 03:12:32 UTC. The key is `doc/gpg_keys/xmrig.asc` of xmrig's own repository (master), imported into the throwaway `GNUPGHOME`; not certified either |

The binaries inside the two tarballs, pinned as `P2POOL_BIN_SHA256` and `XMRIG_SHA256` and re-hashed by the fetchers on every call:

- `p2pool` `06f7c183cf8e5dc55965a4640fd4de5fa48a3abbd3f941726fb58da7e66a9f2d`; it prints `P2Pool v4.18.1 (built with clang/22.1.8_p2pool from abc8335 on 2026-09-22)`, i.e. it names the pinned source commit `abc83359...` (`P2POOL_COMMIT`). ⚠️ **That is the maintainer's word, not a rebuild**: a P2Pool build is not reproducible bit for bit (`pins.env`), and this story did not rebuild it from `p2pool_source-v4.18.1.tar.xz` (whose sha256 `28b77f7e...7a523` matches the signed list and which is cached on server). Its relation to the pinned source is trust in the maintainer.
- `xmrig` `d4eeeea12d4c0f2e9e5c1e5421c7993f2627af00521465c9ad942457e519888c`, the same line in the tarball's own `SHA256SUMS`; it prints `XMRig 6.27.0 built on Nov 23 2026 with GCC 15.2.0`.

`fetch_p2pool_bin.sh` and `fetch_xmrig.sh` were run twice on server: once with the tarballs given as `P2POOL_BIN_TARBALL=`/`XMRIG_TARBALL=` (downloaded to a scratch directory first), and once from an empty cache with no override (they downloaded from the pinned URLs). Both printed `~/.cache/agc-testnet/p2pool-bin-v4.18.1/p2pool` and `~/.cache/agc-testnet/xmrig-v6.27.0/xmrig`. The fetchers keep the binary alone: the xmrig tarball's `config.json` names the maintainer's donation pool, and xmrig reads a `config.json` beside its binary by default.

## xmrig's donation, which is a build constant

`src/donate.h` at the tag v6.27.0: `kDefaultDonateLevel = 1`, `kMinimumDonateLevel = 1`, and its comment: "Your miner will mine into your usual pool for a random time (in a range from 49.5 to 148.5 minutes), then switch to the developer's pool for 1 minute". `src/net/strategies/DonateStrategy.cpp`: `m_idleTime = (100 - level) * 60 * 1000` and the first wait is `idle(0.5, 1.5)` (lines 56, 278-280, 343). So **no xmrig process may live 49.5 minutes**: `p2pool_real.sh` runs xmrig under `timeout 2700` (45 minutes) in a loop, so the donation timer never fires, and every 30 s it lists the TCP connections of the run's processes and stops the run on any peer that is not loopback. The run's pool list is `-o 127.0.0.1:<stratum>` alone. Unprivileged network namespaces (`unshare -Urn`), which would have cut the network off outright, are refused on server (`apparmor_restrict_unprivileged_userns = 1`: "write failed /proc/self/uid_map: Operation not permitted").

## P2Pool's own network features

- No DNS seeds: `--no-dns` and a sidechain of its own name (`load_from_seed_nodes` runs only for the default, mini and nano sidechains and only with DNS: `src/p2p_server.cpp:806-815` at the pin). No peers are given.
- Its merge-mining donation (README: "the merge mining donation runs without a donation server ... through the P2Pool's network") needs P2Pool peers; this node has none.
- `--no-upnp`; every listener `127.0.0.1` (`--stratum`, `--p2p`; the Tari mode's own gRPC relay listens on `127.0.0.1:49152+`, `src/merge_mining_client_tari.cpp:625`).

## The Monero hard-fork table of `--testnet` from genesis (the claim in the spec's Boundaries, read)

A probe `monerod --testnet --offline` (fresh data directory, ten seconds, 16:04 UTC): `hard_fork_info` with `version` 12 (RandomX) answered `earliest_height: 1308737`, with `version` 11 `1155038`; at height 1 the chain is at version 1 (`get_info`: `testnet: true`, `nettype: testnet`, difficulty 1). The same figures are P2Pool's own copy of Monero's table (`external/src/hardforks/hardforks.cpp`, `testnet_hard_forks`, `{ 12, 1308737, ... }`). **So a private testnet from genesis hashes with CryptoNight for 1,308,736 blocks**: the spec's "about a million" was low; the reason holds.

A probe `monerod --regtest --offline` without `--fixed-difficulty`: `get_info` answered `mainnet: false, testnet: false, stagenet: false, nettype: "fakechain"`, `hard_fork_info` version 16 from height 1; `generateblocks` of 5 blocks took the height from 1 to 4 and the difficulty from 1 to 14,520 (natural difficulty moves, from block 1).
