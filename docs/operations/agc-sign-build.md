# Building `agc_sign` so that two machines can compare it

Story 26.4. The signing tool is only as good as its binary: it is built from a **reviewed commit** on two machines, and the two sha256 must be equal before it goes onto the stick `AGC-PUBLIC` ([`testnet-key-sittings.md`](testnet-key-sittings.md)). `[CANDIDATE]`.

## The commands

On **each** of the two machines: x86_64, Ubuntu 24.04 LTS with the same updates installed (the release the ceremony's live system is made from), with the network, never the ceremony laptop's live system.

```
sudo apt-get update && sudo apt-get install -y git build-essential cmake clang libclang-dev pkg-config protobuf-compiler libsqlite3-dev libssl-dev libudev-dev
# rustup installed as rustup.rs says; then, with the version of RUST_VERSION in toolchain/pins.env:
rustup toolchain install 1.95.0 --profile minimal
git clone https://github.com/Aggora-Labs/Fvndamentvm-Aggora.git agc-source && cd agc-source
toolchain/build_agc_sign.sh <the reviewed commit, all 40 characters>
```

The script clones that commit into `/tmp/agc-build/src`, builds there with an empty cargo home and a cleared environment, and prints the commit, the system, the compilers and the `sha256` of `/tmp/agc-build/target/release/agc_sign`. Compare the printed blocks line by line. Equal hashes: copy the file to `AGC-PUBLIC/tool/agc_sign` and the hash onto paper. **Different hashes: stop**; do not pick one.

## What may make two builds differ

| Cause | What the script does |
|---|---|
| source, cargo registry and target paths written into the binary | the same directory on both machines, `/tmp/agc-build` |
| a person's own `RUSTFLAGS`, `CFLAGS`, cargo configuration | `env -i`, an empty cargo home, refusal of a stray `/tmp/.cargo` |
| the Rust compiler | the toolchain the commit pins |
| the crates | `--locked` |
| a build date in compiled C code | `SOURCE_DATE_EPOCH` set to the commit's time |
| the C and C++ compiler, linker and system libraries (`libsqlite3`, `libssl`, glibc) | **nothing: the same Ubuntu release and updates, and the printed versions are compared** |

## Not proven

**Two builds with one hash are a GATE before the first real key: no sitting 2, 3 or 4 is held until two machines have printed the same `sha256`.** Nobody has yet built it twice and compared. Not excluded: a build script or a macro that writes its output in a varying order, and a C library build that looks at the processor it runs on. If the hashes differ on two machines that agree on every printed line, the difference is a defect to find, not to wave through.

The binary links system libraries at run time, so the live system must be the same Ubuntu release; the sittings' START step 11 (`ldd`) shows a missing one. Its hash says nothing about those libraries.
