#!/usr/bin/env bash
# Build the Story 19.12 merge-mining driver against the PINNED P2Pool source (testnet/scripts/fetch_p2pool.sh checks the pin). Output:
# $P2POOL_DRIVER_OUT (default ~/.cache/agc-testnet/p2pool_mm_driver). Compiles P2Pool's own src/merkle.cpp, src/keccak.cpp, src/keccak_bmi.cpp and RandomX's cpu.cpp with the driver.
# SHA-256 (P2Pool takes it from BoringSSL) is the system libcrypto's, through a one-line header shim (shim/openssl/sha2.h): a standard function, not P2Pool's rule.
# Needs g++ and libssl-dev. Touches nothing in the repository.   Usage: testnet/tools/p2pool_mm_driver/build.sh
set -euo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
src="$("$here/../../scripts/fetch_p2pool.sh")"
out="${P2POOL_DRIVER_OUT:-${AGC_TESTNET_CACHE:-$HOME/.cache/agc-testnet}/p2pool_mm_driver}"
obj="$(mktemp -d)"; trap 'rm -rf "$obj"' EXIT
inc=(-I"$here/shim" -I"$src/src" -I"$src/external/src" -I"$src/external/src/robin-hood-hashing/src/include")
g++ -std=c++17 -O2 -mbmi -c "$src/src/keccak_bmi.cpp" "${inc[@]}" -o "$obj/keccak_bmi.o"   # x86-64 only, as P2Pool's CMake does
g++ -std=c++17 -O2 "${inc[@]}" "$here/p2pool_mm_driver.cpp" "$src/src/merkle.cpp" "$src/src/keccak.cpp" "$src/external/src/RandomX/src/cpu.cpp" "$obj/keccak_bmi.o" -lcrypto -o "$out"
echo "$out"
