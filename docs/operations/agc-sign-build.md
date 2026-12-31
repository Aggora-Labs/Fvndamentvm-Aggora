# Building `agc_sign` so that two machines can compare it

Story 26.4. The signing tool is only as good as its binary: it is built from a **reviewed commit** on two machines, and the two sha256 must be equal before it goes onto the stick `AGC-PUBLIC` ([`testnet-key-sittings.md`](testnet-key-sittings.md)). `[CANDIDATE]`.

## The command

On **each** of the two machines: x86_64 Linux with `git`, Docker and the network. Never the ceremony laptop's live system.

```
git clone https://github.com/Aggora-Labs/Fvndamentvm-Aggora.git agc-source && cd agc-source
toolchain/build_agc_sign.sh <the reviewed commit, all 40 characters> ~/agc-sign-out
```

The build does not use the machine's own compiler or libraries. It runs in the release image, pinned by digest, with Ubuntu 24.04's archive as it stood at the pinned moment (`toolchain/release.env`) and the compiler of `toolchain/pins.env`: it is the release build ([`verify-a-build.md`](verify-a-build.md)) stopped after the signing tool. Both files are taken from the commit being built.

It took 17 minutes on an 8-thread laptop with `CARGO_BUILD_JOBS=2` and Docker given 3.6 GB of memory (set that variable where memory is short; it changes the speed, not the bytes). With Docker Desktop, `~/agc-sign-out` must lie under the home directory.

It ends with the commit, the file and its `sha256`, and leaves in `~/agc-sign-out` (which must be empty or absent):

| File | What it is |
|---|---|
| `agc_sign` | the tool: copy it to `AGC-PUBLIC/tool/agc_sign` |
| `SHA256SUMS` | the hashes of the three other files |
| `MANIFEST.txt` | the commit, the image, the snapshot, the compiler, the libraries the tool needs |
| `packages.txt` | every system package of the build, with its version |

**Compare the two `SHA256SUMS` files line by line.** Equal: copy `agc_sign` to the stick, and its hash onto paper. **Different: stop**; do not pick one. `diff` of the two `MANIFEST.txt` and `packages.txt` says where to look.

## Where it runs

The tool links these system libraries at run time: `libssl.so.3`, `libcrypto.so.3`, `libstdc++.so.6`, `libgcc_s.so.1`, `libm.so.6`, `libc.so.6`. All are part of the Ubuntu 24.04 LTS **Desktop** install image (packages `libssl3t64`, `libstdc++6`, `libgcc-s1`, `libc6` in its manifest), so the live system has them; the sittings' START step 11 (`ldd`) shows a missing one. The hash of the tool says nothing about those libraries. It has not yet been tried on the live system itself.

## Not proven

**Two builds with one hash are a GATE before the first real key: no sitting 2, 3 or 4 is held until two machines have printed the same `sha256`.** Two builds on ONE machine (2026-12-25; 2 and 3 compile jobs) gave the same bytes. Nobody has yet built it on two machines and compared. The image fixes the system, the compilers, the crates (`--locked`), the build paths, the processor baseline and the one random number a dependency draws at compile time. Not excluded: a build script or a macro that writes its output in a varying order, and a C library build that looks at the processor it runs on. If the hashes differ, that is a defect to find, not to wave through.

The image and the snapshot are trusted as downloaded (Docker checks the image against its digest, apt checks Ubuntu's signatures). The Rust compiler is trusted as downloaded too: its installer is pinned by hash, the compiler itself only by version, so two machines would fetch the same bad one. Two machines agreeing does not show that the source is good.

## The practice run

`python3 toolchain/practice_sittings.py <path to agc_sign>` runs sittings 1 to 4 as the guide writes them, with throwaway keys in a temporary folder, and checks what each screen shows. It runs on a disconnected machine as it is; on a connected one add `--online-machine`. It takes about 20 minutes on an 8-thread laptop; the head of the script lists what differs from the guide and what it cannot run.
