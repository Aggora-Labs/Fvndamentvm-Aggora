#!/usr/bin/env python3
"""Story 16.31 (principle 1 of D-823): show a liveness check RED on the bug it exists for. Test tooling, localnet only, never run on a network anybody else uses.

    liveness_red.py l1 [--node 9]     a node with NO PEERS (its seed removed, every other node's ban on it): one block is mined at node 0 and the leg's end checks
                                      run; L1 must go red by name (the node never reaches the tip). The node's start.sh is restored and the bans lifted afterwards.

The other known-bad builds are run through the ordinary legs, with the scratch binary in `AGC_NODE_BIN_DIR` (a scratch worktree, never pushed):
    L2  payment (or relay-compact) on a build whose relay skips a peer with no retry         ->  `liveness L2 (payment, quiet window): payment ... node N`
    L3, L4  prune --only-fresh --sync-timeout 200, the wiped node started on the code before 523d27dd (DW-969)   ->  `liveness L3 ...; liveness L4 ...`
    L5  payment on a build where one node's GetAgcCityCounters answers the next city's counter  ->  `liveness L5 ...`
    L6  owed until Story 16.30's drop counters exist: the check says `not available: no drop counters` (a unit test shows it red on a planted drop).
Each run's result JSON is copied to testnet/results/story-16-31/.
"""
from __future__ import annotations

import argparse
import re
import shutil
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import agc_attack as T  # noqa: E402
import agc_live as L  # noqa: E402
import agcnet as A  # noqa: E402

Fail = A.Fail
SEED_LINE = re.compile(r"^\s*-p localnet\.p2p\.seeds\.peer_seeds=\S+ \\\n", re.M)


def l1(a: argparse.Namespace, net: A.Net, res: dict) -> None:
    v = a.node if a.node is not None else net.n - 1
    others = [i for i in range(net.n) if i != v]
    start_sh = Path(net.nodes[v]["dir"]) / "start.sh"
    original = start_sh.read_text()
    if not SEED_LINE.search(original):
        raise Fail(f"{start_sh} has no seed line to remove")
    L.require_single_tip(net, "start", timeout=60)
    L.mark_logs(net)
    try:
        start_sh.write_text(SEED_LINE.sub("", original))
        A.kill_node(net, v)
        A.start_node(net, v)
        T.wait_first_answer(net, v)
        T.ban_between(net, [v], others)
        res["no_peers"] = {"node": v, "seed_removed": True, "cross_connections_gone_after_s": T.wait_no_cross(net, [v], others)}
        rows = L.mine(net, 0, 1)
        res["mined"] = rows[-1]["height"]
        a.timeout = 30.0
        try:
            L.end_leg(a, net, "propagate")
        finally:
            res["liveness"] = L.RUN_LIVENESS
    finally:
        start_sh.write_text(original)
        T.unban_all(net, list(range(net.n)))


def l5(a: argparse.Namespace, net: A.Net, res: dict) -> None:
    """A network whose counters are NONZERO (run `payment` first), then one node restarted on the scratch binary (`--bad-bin`) with AGC_SCRATCH_COUNTER_SHIFT=1: its
    GetAgcCityCounters answers the next city's counter for every city of a page. One block is mined and the end checks run; L5 must go red by name."""
    v = a.node if a.node is not None else net.n - 1
    start_sh = Path(net.nodes[v]["dir"]) / "start.sh"
    original = start_sh.read_text()
    good = str(L.BIN / "agc_node")
    if good not in original or not a.bad_bin:
        raise Fail("--bad-bin is required, and the node's start.sh must name the good agc_node binary")
    L.require_single_tip(net, "start", timeout=60)
    L.mark_logs(net)
    try:
        lines = original.replace(good, a.bad_bin).splitlines(keepends=True)
        lines.insert(1, "export AGC_SCRATCH_COUNTER_SHIFT=1\n")
        start_sh.write_text("".join(lines))
        A.kill_node(net, v)
        A.start_node(net, v)
        T.wait_first_answer(net, v)
        res["planted"] = {"node": v, "binary": a.bad_bin, "env": "AGC_SCRATCH_COUNTER_SHIFT=1"}
        rows = L.mine(net, 0, 1)
        res["mined"] = rows[-1]["height"]
        a.timeout = 30.0
        try:
            L.end_leg(a, net, "propagate")
        finally:
            res["liveness"] = L.RUN_LIVENESS
    finally:
        start_sh.write_text(original)


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="cmd", required=True)
    for name in ("l1", "l5"):
        p = sub.add_parser(name)
        p.add_argument("--node", type=int, default=None)
        p.add_argument("--bad-bin", default=None, help="l5: the scratch agc_node binary")
    a = ap.parse_args()
    net = A.Net()
    res: dict = {"command": f"liveness_red {a.cmd}", "nodes": net.n}
    try:
        {"l1": l1, "l5": l5}[a.cmd](a, net, res)
    except Fail as e:
        res["verdict"] = f"RED: {e}"
        out = A.save(net, f"liveness_red_{a.cmd}", res)
        want = f"liveness {a.cmd.upper()}"
        print(f"RED (as intended if it names {a.cmd.upper()}): {e}\nresult: {out}")
        return 0 if want in str(e) else 1
    res["verdict"] = "GREEN: the check did not fire"
    out = A.save(net, f"liveness_red_{a.cmd}", res)
    print(f"the check did NOT go red: {out}", file=sys.stderr)
    return 1


if __name__ == "__main__":
    sys.exit(main())
