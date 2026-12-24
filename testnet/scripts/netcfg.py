"""Story 26.8: the ONE place where the private-network drivers learn which network is up, and what differs between the two.

`up.sh --network localnet|testnet` records the name in `testnet.json` ("network"; a record without it is LocalNet). Every Python driver reads it
through `agcnet.Net`, every shell one through `lib.sh`'s `require_localnet`. A driver that only works on LocalNet REFUSES another network by name;
it never goes on with LocalNet's settings. Standard library only.

TestNet's block time and difficulty floor are READ from the node's own source (`consensus_constants.rs`; `--print-constants` does not print them), and
only when the network is TestNet. The miner mines the target its node's template names; the floor only picks the solver's path.
"""
from __future__ import annotations

import math
import os
import re
import sys
from functools import lru_cache
from pathlib import Path

CONSENSUS_CONSTANTS = Path(__file__).resolve().parents[2] / "node/base_layer/transaction_components/src/consensus/consensus_constants.rs"
MINER_SOLVE = Path(__file__).resolve().parents[2] / "node/applications/agc_node/src/miner_solve.rs"
NETWORKS = ("localnet", "testnet")


def _from_source(pattern: str, path: Path = CONSENSUS_CONSTANTS) -> int:
    found = re.search(pattern, path.read_text(), re.S)
    if not found:
        raise SystemExit(f"{path}: no match for {pattern!r}; the TestNet settings cannot be read")
    return int(found.group(1).replace("_", ""))


@lru_cache(maxsize=None)
def block_time_s() -> int:
    return _from_source(r"pub const AGC_TARGET_BLOCK_TIME: u64 = ([\d_]+);")


@lru_cache(maxsize=None)
def testnet_min_difficulty() -> int:
    return _from_source(r"pub fn testnet\(\) -> Vec<Self> \{.*?min_difficulty: Difficulty::from_u64\(([\d_]+)\)")


def recorded(cfg: dict) -> str:
    """The network of a `testnet.json`."""
    name = cfg.get("network") or "localnet"
    if name not in NETWORKS:
        raise SystemExit(f"testnet.json names the network {name!r}: these drivers know {', '.join(NETWORKS)} only")
    return name


def refusal(what: str) -> str:
    """Why `what` does not run on TestNet."""
    return (f"{what} is LocalNet only and this network was started with --network testnet. It is built on LocalNet's constants and, where it signs, on "
            "LocalNet's published, worthless keys, which never go on TestNet. No award, cancellation, Foundation payment, term decision, re-key or "
            "founder checkpoint can be signed on TestNet before Story 26.7 puts the real TestNet keys in (they are placeholders today). Nothing was run.")


def miner_args(network: str) -> list[str]:
    """What `agc_miner` needs beyond the node's address: the network, and on TestNet the solver (difficulty 1, the default, does no hashing)."""
    args = ["--network", network]
    if network == "testnet":
        args += ["--difficulty", str(testnet_min_difficulty())]
    return args


def fast_mib(threads: int) -> int:
    """What the miner's fast mode needs, by its own rule (`miner_solve.rs`, `fast_mode_bytes`): the dataset, its cache, a margin and the threads."""
    parts = {name: _from_source(rf"const {name}: u64 = ([\d_]+);", MINER_SOLVE) for name in ("DATASET_MIB", "CACHE_MIB", "MARGIN_MIB", "PER_THREAD_MIB")}
    return parts["DATASET_MIB"] + parts["CACHE_MIB"] + parts["MARGIN_MIB"] + parts["PER_THREAD_MIB"] * threads


def mem_available_mib(meminfo: str | None = None) -> int | None:
    if meminfo is None:
        try:
            meminfo = Path("/proc/meminfo").read_text()
        except OSError:
            return None
    found = re.search(r"^MemAvailable:\s+(\d+) kB", meminfo, re.M)
    return int(found.group(1)) // 1024 if found else None


def default_threads(cpuinfo: str | None = None, usable: int | None = None) -> int:
    """The miner's threads: one a physical core, so that the nodes on the machine keep the other logical CPUs."""
    if usable is None:
        usable = len(os.sched_getaffinity(0)) if hasattr(os, "sched_getaffinity") else (os.cpu_count() or 1)
    if cpuinfo is None:
        try:
            cpuinfo = Path("/proc/cpuinfo").read_text()
        except OSError:
            cpuinfo = ""
    cores = set()
    for block in cpuinfo.split("\n\n"):
        fields = dict(re.findall(r"^(physical id|core id)\s*:\s*(\d+)", block, re.M))
        if "core id" in fields:
            cores.add((fields.get("physical id"), fields["core id"]))
    return max(1, min(len(cores) or usable // 2, usable))


def block_limit_s(network: str, target: int = 0, rate: float = 0.0) -> float:
    """The most one block may take to mine. On TestNet it comes from the measured hash rate and the target in force: solve times are exponential with
    mean target / rate, so ln(30,000) means are exceeded about once in 30,000 blocks; one block time is added for the template and the submit."""
    if network != "testnet":
        return 120
    return math.log(30_000) * target / rate + block_time_s()


def wait_s(network: str, localnet_s: float) -> float:
    """A wait for nodes to agree, restart or catch up: the caller's own figure on LocalNet, at least three block times on TestNet."""
    return max(localnet_s, 3 * block_time_s()) if network == "testnet" else localnet_s


if __name__ == "__main__":      # up.sh's memory estimate asks: netcfg.py fast-mib
    if sys.argv[1:] != ["fast-mib"]:
        raise SystemExit("usage: netcfg.py fast-mib")
    print(fast_mib(default_threads()))
