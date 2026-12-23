#!/usr/bin/env python3
"""Story 20.9 (D-834), script 1 of the remaining attack list: the PUSH-SLOT SQUAT (E9).

Reuses Story 20.8's three-process LocalNet network (`hostile_serve.py`'s TARGET / HONEST / DONOR, loopback, one operator): the DONOR gives
a real block one above the shared prefix that the TARGET has never synced; `agc_hostile_peer push-squat` (Story 20.9) replays that block from
two fresh identities, over and over, into the GENERAL push slots (`MAX_CONCURRENT_PUSH_CALLS`); the HONEST node mines its own blocks and its
own relay pushes them to the TARGET.

The RED CONTROL is dial direction, not a code change: Story 20.12a's defence (a share of the push slots reserved for a peer the target
CHOSE: it dialled the peer, or `force_sync_peers` names it) only helps a peer the target dialled. So:

  python3 testnet/scripts/push_squat.py --variant defended   the TARGET dials the HONEST node first (armed by the tool's own `armed` line):
                                                               HONEST is CHOSEN, so its block must still land on the reserved slot
  python3 testnet/scripts/push_squat.py --variant control    the HONEST node dials the TARGET instead: HONEST is a stranger like the
                                                               squatters, competing for the SAME two general slots the squat holds — the
                                                               finding (E9) as it would read without Story 20.12a's reserved share, so a
                                                               green `defended` run beside a red (or at least slower) `control` run is what
                                                               shows the defence does something, not that the delivery bound was generous
  python3 testnet/scripts/push_squat.py --variant defended --then-restart
                                                               the defended run, then the TARGET is restarted (SIGINT via the tmux pane,
                                                               `hostile_serve.stop_node`/`start_node`: this network has no agcnet.py
                                                               console, so `restart_node.sh`'s console command does not apply here; this is
                                                               this network's own restart, as Story 20.8's build already uses) and the same
                                                               squat-plus-honest-delivery judgement is repeated once more, to see whether a
                                                               restart handed the squatters anything (Stories 20.14/20.15a's promise).

LocalNet, loopback: one operator, no addresses to speak of here (the squat's defence is keyed by CHOSEN vs STRANGER, not by address range,
so this script needs no address mode — unlike script 2's stream drip). `[CANDIDATE]`; nothing clears I-9.
"""
from __future__ import annotations

import argparse
import json
import sys
import time
from pathlib import Path

SCRIPTS = Path(__file__).resolve().parent
sys.path.insert(0, str(SCRIPTS))
import agcnet as A  # noqa: E402
import hold_network as HN  # noqa: E402
import hostile_remaining as HR  # noqa: E402
import hostile_serve as HS  # noqa: E402

DONOR_EXTRA = 1       # one block above the shared prefix: the squat's own replay material
SCOPE = "LocalNet, loopback, three processes of one operator: dial direction (chosen vs stranger), not an address range, is what this script turns on."


class DirectionalHonestLink(HS.HonestLink):
    """[`hostile_serve.HonestLink`], but the DIALLER is a parameter: `reverse=False` has the TARGET dial HONEST (the defended run, HONEST
    is chosen); `reverse=True` has HONEST dial the TARGET instead (the control, HONEST is a stranger like the squatters)."""

    def __init__(self, net: HS.Net, reverse: bool) -> None:
        super().__init__(net)
        self.reverse = reverse

    def start(self) -> None:
        import threading
        self.since = time.time()
        pk_target, pk_honest = self.net.nodes[HS.TARGET]["pk"], self.net.nodes[HS.HONEST]["pk"]
        if self.reverse:
            A.node_cmds(self.net, HS.HONEST, [f"add-peer {pk_target} {HS.addr(HS.TARGET)}", f"dial-peer {pk_target}"])
        else:
            A.node_cmds(self.net, HS.TARGET, [f"add-peer {pk_honest} {HS.addr(HS.HONEST)}", f"dial-peer {pk_honest}"])
        self.dials = 1
        self.thread = threading.Thread(target=self._run, daemon=True)
        self.thread.start()

    def _run(self) -> None:
        pk_target, pk_honest = self.net.nodes[HS.TARGET]["pk"], self.net.nodes[HS.HONEST]["pk"]
        dialler, pk = (HS.HONEST, pk_target) if self.reverse else (HS.TARGET, pk_honest)
        while not self.stop_flag.wait(self.EVERY_S):
            try:
                A.node_cmds(self.net, dialler, [f"dial-peer {pk}"], timeout=15)
                self.dials += 1
            except (A.Fail, Exception) as e:  # noqa: BLE001
                self.errors.append(str(e)[:200])


def run_squat(net: HS.Net, node_bin: Path, chains: dict, reverse: bool, ids: int = 2) -> dict:
    tool_leg_name = "push-squat-control" if reverse else "push-squat"
    link = DirectionalHonestLink(net, reverse=reverse)
    argv = [str(HS.TOOL), "--target-pubkey", net.nodes[HS.TARGET]["pk"], "--target-addr", HS.addr(HS.TARGET), "push-squat",
            "--donor-pubkey", net.nodes[HS.DONOR]["pk"], "--donor-addr", HS.addr(HS.DONOR), "--fork-height", str(HS.PREFIX_BLOCKS),
            "--honest-tip", chains["honest_tip"]["hash"], "--honest-blocks", str(HS.HONEST_BLOCKS), "--ids", str(ids)]
    lines, dialled_in = HS.run_tool(net, argv, timeout=300, link=link)
    report = lines[-1]
    if link.since is not None:
        link_ev = HS.honest_link_evidence(link)
        report["honest_link"] = link_ev
        wanted_direction = ["Inbound"] if reverse else ["Outbound"]
        share, directions = link_ev["connected_share"], link_ev["directions"]
        if not directions:
            report["verdict_withdrawn"], report["verdict"] = report.get("verdict"), "invalid"
            report["leg_error"] = "no connection between the target and the honest node was seen in the target's log: the control's direction is unproven"
        elif share < 0.8 or directions != wanted_direction:
            # whatever the tool said, this leg's own control did not hold: the measurement shows nothing either way
            report["verdict_withdrawn"], report["verdict"] = report.get("verdict"), "invalid"
            report["leg_error"] = f"the honest link does not hold as {('a stranger' if reverse else 'a chosen peer')}: up {share:.0%}, directions {directions}"
    report.update({"script": tool_leg_name, "reverse": reverse, "dial_command_took_s": dialled_in, "scope": SCOPE})
    return report


def compare_control(defended: dict, control: dict, factor: float = 2.0) -> dict:
    """PURE (Story 20.9 continuation 2, Jean's note): the control SHOWS THE EFFECT when the stranger honest peer (control) took at least `factor` times as long as
    the chosen one (defended) or was not delivered at all. Both runs must be valid and the control must have held as a stranger (honest link inbound)."""
    d, c = (defended.get("delivery") or {}), (control.get("delivery") or {})
    if defended.get("verdict") != "pass":
        return {"effect": "invalid", "reasons": [f"the defended run did not read pass ({defended.get('verdict')}): nothing to compare against"]}
    if control.get("verdict") == "invalid":
        return {"effect": "invalid", "reasons": ["the control run was invalid"]}
    dd, cd = d.get("delivered_s"), c.get("delivered_s")
    if dd is None:
        return {"effect": "invalid", "reasons": ["the defended run recorded no delivery time"]}
    if cd is None or control.get("verdict") == "fail":
        return {"effect": "shown", "reasons": ["the stranger's block was not delivered within the bound: the squat blocks a stranger"]}
    ratio = cd / max(dd, 1e-3)
    if ratio >= factor:
        return {"effect": "shown", "ratio": round(ratio, 2), "reasons": [f"the stranger took {cd:.1f} s against {dd:.1f} s for the chosen peer ({ratio:.1f}x, factor {factor}): the squat delays a stranger and the reserved share does not"]}
    return {"effect": "not_shown", "ratio": round(ratio, 2), "reasons": [f"the stranger took {cd:.1f} s against {dd:.1f} s ({ratio:.1f}x, under {factor}x): the squat shows no effect to defend against"]}


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--variant", choices=["defended", "control"], default="defended")
    ap.add_argument("--then-restart", action="store_true", help="restart the TARGET after the main run and repeat the judgement once more")
    ap.add_argument("--ids", type=int, default=2, help="Story 20.22a: squatting identities (at least 2)")
    ap.add_argument("--node-bin", type=Path, default=HS.BIN / "agc_node")
    ap.add_argument("--out")
    ap.add_argument("--compare", nargs=2, metavar=("DEFENDED.json", "CONTROL.json"), help="no network: judge whether the control run showed the squat's effect, from two result files")
    a = ap.parse_args()
    if a.compare:
        try:
            runs = [json.loads(Path(f).read_text()).get("run", {}) for f in a.compare]
        except (OSError, ValueError) as e:
            print(f"cannot read the result files: {e}", file=sys.stderr)
            return 2
        res = compare_control(*runs)
        print(json.dumps(res, indent=1))
        return {"shown": 0, "not_shown": 1, "invalid": 2}[res["effect"]]
    if a.ids < 2:
        ap.error("--ids needs at least 2")
    if a.ids != 2 and not a.out:
        ap.error("--ids needs --out: the default path is Story 20.9's record")
    reverse = a.variant == "control"
    for needed in (a.node_bin, HS.TOOL, HS.BIN / "agc_miner"):
        if not needed.exists():
            print(f"{needed} is missing: build it (cd node && cargo build --release --no-default-features -p agc_node --bins --example agc_hostile_peer)",
                  file=sys.stderr)
            return 2
    if HS.free_gb() < HS.MIN_FREE_GB:
        print(f"only {HS.free_gb():.1f} GB of RAM available, a leg needs {HS.MIN_FREE_GB} GB", file=sys.stderr)
        return 2
    out_name = f"push-squat-{a.variant}" + ("-then-restart" if a.then_restart else "")
    out = Path(a.out) if a.out else HS.REPO / "testnet" / "results" / "story-20-9" / f"{out_name}.json"
    result = {"leg": out_name, "variant": a.variant, "then_restart": a.then_restart, "scope": SCOPE, "started": time.strftime("%Y-%m-%d %H:%M:%S %z"),
              "repo_head": HS.git("rev-parse", "HEAD"), "agc_node": str(a.node_bin), "agc_node_sha256": HS.sha256(a.node_bin), "tool_sha256": HS.sha256(HS.TOOL)}
    code = 2
    down = [str(SCRIPTS / "down.sh"), "--quiet"]
    try:
        import subprocess
        import shutil
        subprocess.run(down, check=False)
        shutil.rmtree(HS.RUN, ignore_errors=True)
        HS.RUN.mkdir(parents=True)
        result["chains"] = chains = HS.build_network(a.node_bin, DONOR_EXTRA)
        net = HS.Net()
        main_report = run_squat(net, a.node_bin, chains, reverse, a.ids)
        result["run"] = main_report
        word = main_report.get("verdict")
        if a.then_restart:
            restart = {"stop": HS.stop_node(HS.TARGET)}
            HS.start_node(HS.TARGET)      # waits for the node's HTTP tip to answer
            tip = HS.tip(HS.TARGET)
            restart["target_tip_after_restart"] = tip
            if not tip or not tip.get("has_tip"):
                again = {"verdict": "invalid", "leg_error": "the target did not come back with a tip after the restart"}
            elif tip["hash"] == chains["honest_tip"]["hash"]:
                # the first run left the target ON the honest tip: nothing is left to deliver, so a second squat run measures nothing
                again = {"verdict": "invalid", "leg_error": "the target is already on the honest tip after the restart (the first run delivered it): the precondition of a second run does not hold"}
            elif tip["height"] != HS.PREFIX_BLOCKS:
                again = {"verdict": "invalid", "leg_error": f"the target is at height {tip['height']}, not at the fork {HS.PREFIX_BLOCKS}: the precondition of a second run does not hold"}
            else:
                again = run_squat(net, a.node_bin, dict(chains), reverse, a.ids)
            restart["after_restart"] = again
            result["restart_detail"] = restart
            result["restart"] = rec = HR.restart_record(word, again.get("verdict"))
            if not rec["survived_restart"]:
                result["restart_regression"] = rec["note"]
            word2 = again.get("verdict")
            if word2 == "invalid" and word == "pass":
                word = "invalid"          # a pass that could not be re-judged after the restart is not a pass of the whole variant
            elif word2 == "fail" and word != "fail":
                word = "fail"
        code = {"pass": 0, "fail": 1, "invalid": 2}.get(word, 2)
        A.say(f"{out_name}: {word}")
    except Exception as e:      # noqa: BLE001
        result["leg_error"] = f"{type(e).__name__}: {e}"
        A.say(f"{out_name}: the leg broke: {result['leg_error']}")
    finally:
        import subprocess
        HN.hold_network()
        subprocess.run(down, check=False)
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(json.dumps(result, indent=2, default=str) + "\n")
    A.say(f"wrote {out}")
    return code


if __name__ == "__main__":
    sys.exit(main())
