"""Story 26.8: the ONE place where the private-network drivers learn which network is up, and what differs between the two.

`up.sh --network localnet|testnet` records the name in `testnet.json` ("network"; a record without it is LocalNet). Every Python driver reads it
through `agcnet.Net`, every shell one through `lib.sh`'s `require_localnet`. A driver that only works on LocalNet REFUSES another network by name;
it never goes on with LocalNet's settings. Standard library only.

TestNet's block time and difficulty floor are READ from the node's own source (`consensus_constants.rs`; `--print-constants` does not print them), and
only when the network is TestNet. The miner mines the target its node's template names; the floor only picks the solver's path.
"""
from __future__ import annotations

import re
from functools import lru_cache
from pathlib import Path

CONSENSUS_CONSTANTS = Path(__file__).resolve().parents[2] / "node/base_layer/transaction_components/src/consensus/consensus_constants.rs"
NETWORKS = ("localnet", "testnet")


def _from_source(pattern: str) -> int:
    found = re.search(pattern, CONSENSUS_CONSTANTS.read_text(), re.S)
    if not found:
        raise SystemExit(f"{CONSENSUS_CONSTANTS}: no match for {pattern!r}; the TestNet settings cannot be read")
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


def block_limit_s(network: str) -> float:
    """The most one block may take to mine. A block's solve time is spread widely (exponential): at 800 to 1,000 hashes a second, 13 block times is
    exceeded about once in 30,000 blocks."""
    return 13 * block_time_s() if network == "testnet" else 120


def wait_s(network: str, localnet_s: float) -> float:
    """A wait for nodes to agree, restart or catch up: the caller's own figure on LocalNet, at least three block times on TestNet."""
    return max(localnet_s, 3 * block_time_s()) if network == "testnet" else localnet_s
