#!/usr/bin/env python3
"""Run the commands of docs/operations/mine-a-block.md, taken from the page, in an empty Ubuntu container against a private TestNet:
one block mined at TestNet's lowest difficulty with the downloaded programs alone. Private-network test tooling, `[CANDIDATE]`.

    python3 testnet/scripts/mine_block.py --archive OUT/agc-<commit>-linux-x86_64.tar.gz

The programs are the archive's and nothing else (`toolchain/release_build.sh OUT` writes it). The blocks marked `<!-- mine:NAME -->` are pasted into
one shell, as written. What differs from a reader's use, and only that: the first contact (a seed node of this run's own, from the same archive), the
height, and the passphrase on standard input. The network is TestNet, with real RandomX work at TestNet's lowest difficulty. One JSON file
(default testnet/results/story-28-5/mine_block.json) holds the checks; one that did not run is "not run", never "passed". Exit status: 0 PASS, 1 FAIL,
2 NOT RUN. Needs docker (and python3). The reward is not waited for: it matures 6 blocks later, and pay.py spends a mined coin on LocalNet.
"""
from __future__ import annotations

import re
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import from_download as d  # noqa: E402
import netcfg  # noqa: E402

REPO = Path(__file__).resolve().parents[2]
PAGE = REPO / "docs" / "operations" / "mine-a-block.md"
RESULT = REPO / "testnet" / "results" / "story-28-5" / "mine_block.json"
STEPS = ("unpack", "network", "node", "rate", "wallet", "probe", "keys", "mine", "check", "stop")

CHECKS = {
    "download_unpacked": "the page unpacks the archive and every file matches its SHA256SUMS",
    "private_network": "the node set up with the page's commands prints the seed node's genesis id and answers its miner",
    "lowest_difficulty": "the next block's target is TestNet's lowest difficulty, the figure the page names",
    "block_accepted": "one block, with proof of work at or above that difficulty, accepted by the node",
    "on_both_nodes": "that block is the tip of the newcomer's node and of the seed node",
    "page_stops_node": "the page's stop commands leave no node running",
    "everything_stopped": "every container and network this run made is gone",
}


def page_difficulty(text: str) -> int:
    m = re.search(r"lowest difficulty is \*\*([\d,]+)\*\*", text)
    if not m:
        raise d.Fail("the page does not name the test network's lowest difficulty")
    return int(m.group(1).replace(",", ""))


def judge_network(genesis: str, printed: str, probe: dict, seed: dict | None) -> d.t.Verdict:
    why = []
    if genesis not in printed.split():
        why.append("the node block did not print the seed node's genesis id")
    if not seed or probe.get("tip_hash") != seed.get("hash"):
        why.append(f"the newcomer's tip is {probe.get('tip_hash')}, the seed node's {seed and seed.get('hash')}")
    return d.t.verdict_of(why, "one genesis, one tip")


def judge_difficulty(probe: dict, floor: int, page: int) -> d.t.Verdict:
    why = []
    if probe.get("height") != 1:
        why.append(f"the next block is height {probe.get('height')}, not 1: not a chain that starts here")
    if probe.get("target_difficulty") != floor:
        why.append(f"the node's target is {probe.get('target_difficulty')}, TestNet's floor in the source is {floor}")
    if page != floor:
        why.append(f"the page names {page}, the source {floor}")
    return d.t.verdict_of(why, f"target {floor}")


def judge_accepted(lines: list[dict], height: int, floor: int) -> d.t.Verdict:
    if len(lines) != 1:
        return False, f"{len(lines)} blocks printed, not 1"
    [block], why = lines, []
    if block.get("height") != height:
        why.append(f"height {block.get('height')}, not {height}")
    if not str(block.get("pow_path", "")).startswith("randomx"):
        why.append(f"no proof of work was searched for (pow_path {block.get('pow_path')})")
    if not (block.get("achieved") or 0) >= floor:
        why.append(f"the hash reached difficulty {block.get('achieved')}, under {floor}")
    return d.t.verdict_of(why, f"height {height}, difficulty {block.get('achieved')}, {block.get('pow_path')}")


def judge_on_both(block: dict, probe: dict, seed: dict | None) -> d.t.Verdict:
    why = []
    if probe.get("tip_hash") != block["hash"] or probe.get("height") != block["height"] + 1:
        why.append(f"the newcomer's tip is {probe.get('tip_hash')} with next height {probe.get('height')}")
    if not seed or seed.get("hash") != block["hash"]:
        why.append(f"the seed node's tip is {seed and seed.get('hash')}")
    return d.t.verdict_of(why, f"both nodes' tip is {block['hash'][:16]}…")


def play(box, record, texts: dict[str, str], measured: dict) -> None:
    steps = d.page_steps(texts["mine"], "mine", STEPS)
    named, floor = page_difficulty(texts["mine"]), netcfg.testnet_min_difficulty()
    reader = d.Reader(box, record, local=False)

    genesis, printed = reader.start_node("testnet", steps)
    [probe_command] = steps["probe"]
    reader.wait(lambda: reader.probe(probe_command), "the node answers the miner")
    measured["hashes_per_second"] = d.one_line(reader.block("rate", steps))["hashes_per_second"]
    reader.block("wallet", steps)

    probe = d.one_line(reader.block("probe", steps))
    if not record.judge("private_network", judge_network(genesis, printed, probe, box.seed_tip())):
        return
    record.now = "lowest_difficulty"
    if not record.judge("lowest_difficulty", judge_difficulty(probe, floor, named)):
        return

    record.now = "block_accepted"
    reader.values["HEIGHT"] = str(probe["height"])
    reader.block("keys", steps)
    average = floor / measured["hashes_per_second"]
    measured["average_seconds_expected"] = round(average)
    d.t.say(f"mining one block at difficulty {floor}: about {average:.0f} s on average here, and sometimes several times that")
    out = reader.block("mine", steps, timeout=max(3600, 20 * average))
    measured["mine_seconds"] = record.commands[-1]["seconds"]
    lines = d.json_lines(out)
    if not record.judge("block_accepted", judge_accepted(lines, probe["height"], floor)):
        return

    record.now = "on_both_nodes"
    [block] = lines
    reader.wait(lambda: (box.seed_tip() or {}).get("hash") == block["hash"], "the seed node has the block", timeout=600)
    record.judge("on_both_nodes", judge_on_both(block, d.one_line(reader.block("check", steps)), box.seed_tip()))

    reader.stop_node(steps)


def main(argv: list[str], box=d.Box) -> int:
    return d.main(argv, doc=__doc__, story="28.5",
                  scope="A private TestNet on one machine, one operator, from the release archive. Nothing about a public network, other hardware, or a difficulty above the floor.",
                  checks=CHECKS, pages={"mine": PAGE}, out=RESULT, play=play, box=box)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
