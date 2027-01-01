#!/usr/bin/env python3
"""`serving_attacks.py` and `serving_builds.py` without docker: every judge can read `held`, `broken` and `unread`, and a leg cannot pass without its red controls.

  python3 testnet/scripts/test_serving_attacks.py
"""
from __future__ import annotations

import copy
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import addr_net as AN  # noqa: E402
import serving_attacks as S  # noqa: E402
import serving_builds as B  # noqa: E402

N = S.node_numbers()
ALONE = {"block-dialled": 8.0, "block-stranger": 9.0, "newcomer": 4.0}
WANT_OF_PLACE = {"served": False, "error": "General error: this node's serving budget is spent; retry later"}


def variant(key: str) -> dict:
    return next(v for v in S.VARIANTS if f"{v['leg']}/{v['variant']}" == key)


def good(key: str) -> dict:
    """What a run in which the defence holds leaves behind."""
    v = variant(key)
    tool = {"armed": True, "pressed_s": 1000.0, "connected_at_the_end": 3}
    command = v["tool"][0]
    if command == "addr-gate":
        nets = list(dict.fromkeys(ip for ip in {S.network_of(x): x for x in v["sources"]}.values()))
        tool.update(turns=[{"ip": ip, "id": k, "at_s": i * 15.0 + k * 75.0} for i, ip in enumerate(nets) for k in range(3)], junk_pieces=40,
                    junk_holds=[{"held_s": 39.0, "open": False}, {"held_s": 5.0, "open": True}])
    elif command == "addr-push":
        tool.update(from_first_push_s=130.0, pushers=[{"ip": ip, "judged": 10, "network_spent": 50, "no_slot": 3, "other": 0} for ip in v["sources"]])
    elif command == "addr-standing":
        no = {"session": False, "limit": True}
        tool.update(stranger_before_the_fill={"session": True}, stranger=dict(no), stranger_at_the_end=dict(no), silent=dict(no), filler_sessions=70,
                    replayers=[{**no, "ip": ip, "turns": 1, "headers_served": 20} for ip in v["sources"]])
    else:
        places = N["open_places"] if v["variant"] == "one-network" else N["stranger_places"]
        tool["streams"] = [{"ip": ip, "served": True} if i < places else {"ip": ip, **WANT_OF_PLACE} for i, ip in enumerate(v["sources"])]
    probes = [] if v["donor"] else [{"at_s": 1.0, "served": True}] if v["variant"] == "one-network" else [{"at_s": 1.0, **WANT_OF_PLACE}, {"at_s": 80.0, "served": True}]
    honest = {"connected_after_s": 1.0, "directions": [v["honest"]], "up_share": 1.0, "delivered_s": 9.0, "watched_s": 9.0, "standing": {}, "connected_at_s": 6.0, "refusals": 0}
    return {"pinned": True, "tool": tool, "hostile_seen": sorted(set(v["sources"])), "dialled_hostile": [], "probes": probes, "honest": honest if v["honest"] else None}


def undefended(key: str, check: str) -> dict:
    """What the same run leaves when the defence behind `check` is gone."""
    o = good(key)
    t = o["tool"]
    if check == "spacing":
        for i, x in enumerate(t["turns"]):
            x["at_s"] = i * 15.0
    elif check == "hold":
        t["junk_holds"].append({"held_s": 120.0, "open": True})
    elif check == "pushes":
        for p in t["pushers"]:
            p.update(judged=4000, network_spent=0)
    elif check == "standing":
        t["replayers"][0].update(session=True, limit=None)
    elif check == "share":
        t["streams"] = [{"ip": s["ip"], "served": True} for s in t["streams"]]
        o["probes"] = [{"at_s": 1.0, **WANT_OF_PLACE}]
    elif check == "idle":
        o["probes"][1] = {"at_s": 80.0, **WANT_OF_PLACE}
    else:      # delivery, chosen
        o["honest"].update(delivered_s=None, watched_s=200.0, refusals=2)
    return o


DRAIN = "serve-drain/seven-networks"


def not_pinned(**honest) -> dict:
    """The second reading as the node should give it: dialled, not pinned, refused, and served only when the idle limit freed a place."""
    o = good(DRAIN)
    o["pinned"] = False
    o["honest"].update({"delivered_s": 63.5, "watched_s": 63.5, "refusals": 2, **honest})
    return o


def read(obs: dict, key: str, check: str, alone: dict = ALONE, press: int = 130) -> str:
    return S.judge_run(obs, variant(key), [check], press, N, alone)[check]["reading"]


EVERY = [(f"{v['leg']}/{v['variant']}", c) for v in S.VARIANTS for c in v["checks"]]


class Judges(unittest.TestCase):
    def test_every_check_holds_on_a_good_run_and_breaks_without_its_defence(self):
        for key, check in EVERY:
            with self.subTest(key, check=check):
                self.assertEqual(read(good(key), key, check), S.HELD)
                self.assertEqual(read(undefended(key, check), key, check), S.BROKEN)

    def test_an_attack_that_was_not_the_one_described_is_never_held_or_broken(self):
        def not_armed(o):
            o["tool"] = {"armed": False, "why": "no turn"}

        def no_report(o):
            o["tool"] = None

        def short(o):
            o["tool"]["pressed_s"] = 20

        def unseen(o):
            o["hostile_seen"] = o["hostile_seen"][1:]

        def dialled(o):
            o["dialled_hostile"] = ["10.245.9.10"]

        def gone(o):
            o["tool"]["connected_at_the_end"] = 0

        for key, check in EVERY:
            for spoil in (not_armed, no_report, short, unseen, dialled, gone):
                for start in (good(key), undefended(key, check)):
                    with self.subTest(key, check=check, spoil=spoil.__name__):
                        spoil(start)
                        self.assertEqual(read(start, key, check), S.UNREAD)

    def test_a_limit_that_was_never_reached_is_not_held(self):
        o = good("tip-flood/one-network")
        o["tool"]["turns"] = o["tool"]["turns"][:1]
        self.assertEqual(read(o, "tip-flood/one-network", "spacing"), S.UNREAD)
        o = good("push-squat/many-networks")
        for p in o["tool"]["pushers"]:
            p["network_spent"] = 0 if p["ip"].startswith("10.246.") else 9
        self.assertEqual(read(o, "push-squat/many-networks", "pushes"), S.UNREAD)
        o = good("serve-drain/one-network")
        o["tool"]["streams"] = o["tool"]["streams"][:6]
        o["hostile_seen"] = sorted({s["ip"] for s in o["tool"]["streams"]})
        self.assertEqual(read(o, "serve-drain/one-network", "share"), S.UNREAD)
        for who in ("stranger", "stranger_at_the_end", "silent"):
            o = good("header-replay/standing")
            o["tool"][who] = {"session": True}
            self.assertEqual(read(o, "header-replay/standing", "standing"), S.UNREAD)
        # a replayer without a turn: no evidence that all are refused, but one that is served is evidence enough
        o = good("header-replay/standing")
        o["tool"]["replayers"][1].update(turns=0, headers_served=0)
        self.assertEqual(read(o, "header-replay/standing", "standing"), S.UNREAD)
        o["tool"]["replayers"][0].update(session=True, limit=None)
        self.assertEqual(read(o, "header-replay/standing", "standing"), S.BROKEN)
        o["tool"]["replayers"][0].update(turns=0, headers_served=0)
        self.assertEqual(read(o, "header-replay/standing", "standing"), S.UNREAD)
        o = good("junk-pieces/one-network")
        o["tool"]["junk_holds"] = [{"held_s": 5.0, "open": True}]
        self.assertEqual(read(o, "junk-pieces/one-network", "hold"), S.UNREAD)
        for check in ("chosen", "idle"):
            o = good("serve-drain/seven-networks")
            o["probes"][0] = {"at_s": 1.0, "served": True}
            self.assertEqual(read(o, "serve-drain/seven-networks", check), S.UNREAD)

    def test_a_refusal_for_another_cause_is_no_evidence(self):
        o = good("serve-drain/one-network")
        o["probes"] = [{"at_s": 1.0, "served": False, "error": "connection refused"}]
        self.assertEqual(read(o, "serve-drain/one-network", "share"), S.UNREAD)
        o = good("serve-drain/seven-networks")
        o["probes"][1] = {"at_s": 80.0, "served": False, "error": "timed out"}
        self.assertEqual(read(o, "serve-drain/seven-networks", "idle"), S.UNREAD)
        o = good("header-replay/standing")
        o["tool"]["replayers"][0] = {**o["tool"]["replayers"][0], "limit": False}
        self.assertEqual(read(o, "header-replay/standing", "standing"), S.UNREAD)

    def test_the_honest_control_and_the_honest_link_must_stand(self):
        key = "gate-chain/many-networks"
        self.assertEqual(read(good(key), key, "delivery", {**ALONE, "block-dialled": None}), S.UNREAD)
        self.assertEqual(read(good(key), key, "delivery", {**ALONE, "block-dialled": 80.0}), S.UNREAD)
        for spoil in ({"connected_after_s": None}, {"connected_after_s": 40.0}, {"directions": ["Inbound"]}, {"directions": ["Inbound", "Outbound"]}, {"up_share": 0.5}):
            o = undefended(key, "delivery")
            o["honest"].update(spoil)
            self.assertEqual(read(o, key, "delivery"), S.UNREAD, spoil)
        o = undefended(key, "delivery")
        o["honest"]["watched_s"] = 30.0
        self.assertEqual(read(o, key, "delivery"), S.UNREAD, "it was not watched up to the bound")
        late = good(key)
        late["honest"]["delivered_s"] = S.delivery_bound("gate-chain", N) + 1
        self.assertEqual(read(late, key, "delivery"), S.BROKEN)
        self.assertEqual(read(good("serve-drain/seven-networks"), "serve-drain/seven-networks", "chosen", {"newcomer": 30.0}), S.UNREAD)

    def test_the_bounds_are_the_nodes_numbers_and_the_press_outlasts_them(self):
        self.assertEqual([S.hold_bound(x, N) for x in ("tip-flood", "junk-pieces", "gate-chain")], [15, 41, 41])
        moved = {**N, "ZERO_WORK_LIMIT": 50}
        self.assertEqual(S.delivery_bound("tip-flood", moved) - S.delivery_bound("tip-flood", N), 35)
        for v in S.VARIANTS:
            if "delivery" in v["checks"]:
                self.assertGreater(S.press_seconds(v, N), S.delivery_bound(v["leg"], N) + S.CFG["setup_max_s"])
            if "spacing" in v["checks"]:
                self.assertGreaterEqual(S.press_seconds(v, N), 2 * N["STRANGER_RANGE_INTERVAL"] + N["POLL_INTERVAL"])
            if "idle" in v["checks"]:
                self.assertGreater(S.press_seconds(v, N), N["STREAM_IDLE_LIMIT"] + S.CFG["late_probe_after_s"] + 30)


class TheChosenNewcomer(unittest.TestCase):
    def test_a_pinned_newcomer_served_late_or_never_breaks_the_reserve(self):
        self.assertEqual(read(good(DRAIN), DRAIN, "chosen"), S.HELD)
        for late in (63.5, None):
            o = good(DRAIN)
            o["honest"].update(delivered_s=late, watched_s=100.0)
            self.assertEqual(read(o, DRAIN, "chosen"), S.BROKEN)

    def test_a_newcomer_only_dialled_must_be_refused_for_want_of_a_place(self):
        self.assertEqual(read(not_pinned(), DRAIN, "not_chosen"), S.HELD)
        self.assertEqual(read(not_pinned(delivered_s=None), DRAIN, "not_chosen"), S.HELD)
        self.assertEqual(read(not_pinned(delivered_s=5.0), DRAIN, "not_chosen"), S.BROKEN, "it was served at once: the reserve made no difference")
        self.assertEqual(read(not_pinned(refusals=0), DRAIN, "not_chosen"), S.UNREAD, "late, but never refused")

    def test_each_reading_needs_its_own_kind_of_newcomer_while_the_places_are_full(self):
        self.assertEqual(read(not_pinned(), DRAIN, "chosen"), S.UNREAD)
        self.assertEqual(read(undefended(DRAIN, "chosen"), DRAIN, "not_chosen"), S.UNREAD)
        for check, o in (("chosen", undefended(DRAIN, "chosen")), ("not_chosen", not_pinned())):
            o["honest"]["connected_at_s"] = 50.0
            self.assertEqual(read(o, DRAIN, check), S.UNREAD, "the idle limit frees the places before the bound")
            o["honest"].update(connected_at_s=6.0)
            o["probes"][0] = {"at_s": 1.0, "served": True}
            self.assertEqual(read(o, DRAIN, check), S.UNREAD)

    def test_the_case_passes_only_with_the_second_reading(self):
        v = variant(DRAIN)
        main, reds = ({c: {"reading": w, "why": "x"} for c in v["checks"]} for w in (S.HELD, S.BROKEN))
        reds = {p: {c: reds[c] for c in cs} for p, cs in v["reds"].items()}
        for word, want in ((S.HELD, S.PASS), (S.BROKEN, S.INVALID), (S.UNREAD, S.INVALID)):
            self.assertEqual(S.judge_variant(v, main, [], reds, {"not_chosen": {"reading": word, "why": "x"}})["verdict"], want)
        self.assertEqual(S.judge_variant(v, main, [], reds, None)["verdict"], S.NOT_RUN)

    def test_the_newcomer_starts_after_the_attack_is_armed_and_only_a_pinned_one_is_named_at_the_target(self):
        for v, pinned in ((variant(DRAIN), True), (variant(DRAIN), False), (None, True)):
            events = []

            def launch(node, console, extra=(), look=None):
                events.append((node["name"], list(extra)))
                return mock.Mock()

            def command(*_a):
                events.append(("attack", []))
                raise S.AN.Fail("far enough")

            def new_node(index, chain, binary=None):
                return {"name": {S.CFG["honest"]: "newcomer", S.CFG["target"]: "target"}[index], "pk": f"key{index}", "v4": f"10.0.0.{index}"}

            with tempfile.TemporaryDirectory() as d, mock.patch.multiple(
                    S, launch=launch, new_node=new_node, log_refusals=mock.Mock(), teardown=mock.Mock(), running=mock.Mock(return_value=True),
                    tool_command=command, height=mock.Mock(return_value=0)), \
                    mock.patch.object(S.AN, "ensure_network"), mock.patch.object(S.AN, "container_labels", return_value="1"), \
                    mock.patch.object(S.M, "log_since", return_value=""), mock.patch.object(S.AN, "ss_of", side_effect=S.AN.Fail("far enough")):
                S.one_run("x", v, "Outbound", True, Path(d), Path(d), N, Path(d), pinned)
            names = [e[0] for e in events]
            self.assertEqual(names, ["target", "attack"] if v else ["target", "newcomer"])
            want = ["-p", f'base_node.pinned_peers=["key2::/ip4/10.0.0.2/tcp/{AN.PORTS["p2p"]}"]'] if pinned else []
            self.assertEqual(events[0][1], want)

    def test_the_newcomers_log_is_opened_to_refusals(self):
        with tempfile.TemporaryDirectory() as d:
            cfg = Path(d) / "localnet" / "config" / "base_node" / "log4rs.yml"
            cfg.parent.mkdir(parents=True)
            cfg.write_text((B.REPO / "node" / "applications" / "agc_node" / "log4rs_sample.yml").read_text())
            S.log_refusals({"dir": d})
            self.assertIn("\n  agc:\n    level: debug\n", cfg.read_text())
            with self.assertRaises(S.AN.Fail):
                S.log_refusals({"dir": d})


class Verdicts(unittest.TestCase):
    V = variant("junk-pieces/one-network")

    def readings(self, word: str, checks=None) -> dict:
        return {c: {"reading": word, "why": "x"} for c in checks or self.V["checks"]}

    def reds(self, word: str = S.BROKEN) -> dict:
        return {p: self.readings(word, cs) for p, cs in self.V["reds"].items()}

    def word(self, main, harm, reds) -> str:
        return S.judge_variant(self.V, main, harm, reds)["verdict"]

    def test_a_pass_needs_every_red_control_to_read_broken(self):
        held = self.readings(S.HELD)
        self.assertEqual(self.word(held, [], self.reds()), S.PASS)
        for word in (S.HELD, S.UNREAD):
            for patch in self.V["reds"]:
                reds = self.reds()
                reds[patch] = self.readings(word, self.V["reds"][patch])
                self.assertEqual(self.word(held, [], reds), S.INVALID)
        self.assertEqual(self.word(held, [], {}), S.NOT_RUN)
        self.assertEqual(self.word({}, [], self.reds()), S.INVALID)

    def test_a_fail_stays_a_fail_and_an_unread_check_is_invalid(self):
        one = self.readings(S.HELD)
        one["hold"] = {"reading": S.BROKEN, "why": "x"}
        self.assertEqual(self.word(one, [], {}), S.FAIL)
        one["spacing"] = {"reading": S.UNREAD, "why": "x"}
        self.assertEqual(self.word(one, [], {}), S.FAIL)
        one["hold"] = {"reading": S.HELD, "why": "x"}
        self.assertEqual(self.word(one, [], self.reds()), S.INVALID)
        self.assertEqual(self.word(self.readings(S.HELD), ["the target banned the honest peer"], self.reds()), S.FAIL)

    def test_harm_to_the_honest_peer_or_the_target_is_read(self):
        self.assertEqual(S.honest_harm(good("gate-chain/one-network")), [])
        self.assertEqual(len(S.honest_harm({"target_stopped": True, "honest": {"standing": {"ban_lines": ["x"], "box_lines": ["y"]}}})), 3)

    def test_a_leg_is_its_worst_variant_and_a_variant_without_a_verdict_was_not_run(self):
        ok = {"verdict": S.PASS, "reasons": ["x"]}
        done = {"push-squat/one-network": ok}
        self.assertEqual(S.leg_verdicts(["push-squat"], done)["push-squat"]["verdict"], S.NOT_RUN)
        done["push-squat/many-networks"] = ok
        self.assertEqual(S.leg_verdicts(["push-squat"], done)["push-squat"]["verdict"], S.PASS)
        self.assertEqual([S.worst(x) for x in ([], ["pass", "invalid"], ["not run", "invalid"], ["invalid", "fail"])], ["not run", "invalid", "invalid", "fail"])


class Table(unittest.TestCase):
    def test_every_check_has_a_red_control_whose_patch_exists(self):
        for v in S.VARIANTS:
            self.assertEqual({c for cs in v["reds"].values() for c in cs}, set(v["checks"]), v["leg"])
            self.assertLessEqual(set(v["reds"]), set(B.REDS))
        self.assertEqual({p for v in S.VARIANTS for p in v["reds"]}, set(B.REDS), "a patch no leg uses")
        self.assertEqual(set(S.LEGS), {"push-squat", "tip-flood", "junk-pieces", "header-replay", "gate-chain", "serve-drain"})

    def test_attackers_are_real_addresses_apart_from_the_honest_network_and_the_nodes(self):
        nodes = {AN.node_addresses(S.CFG[k])["v4"] for k in ("donor", "honest", "target")} | {AN.hostile_addresses(1)[0]["v4"]}
        honest = S.network_of(AN.node_addresses(S.CFG["honest"])["v4"])
        self.assertEqual(S.network_of(S.PROBE["v4"]), honest)
        for v in S.VARIANTS:
            ips = v["sources"] + v.get("fill", [])
            self.assertFalse(set(ips) & nodes)
            self.assertNotIn(honest, {S.network_of(x) for x in ips})
            self.assertEqual(len({S.network_of(x) for x in v["sources"]}) == 1, v["variant"] == "one-network")
        drain = variant("serve-drain/seven-networks")["sources"]
        self.assertEqual(len(drain), N["stranger_places"])
        self.assertEqual(sum(S.network_of(x) == S.network_of(drain[0]) for x in drain), N["open_places"])

    def test_the_patches_apply_to_this_tree_and_say_what_they_are(self):
        for name in B.REDS:
            subprocess.run(["git", "-C", str(B.REPO), "apply", "--check", str(B.patch_file(name))], check=True)
            self.assertIn("RED CONTROL" if name != "gate-no-range-turn" else "Duration::ZERO", B.patch_file(name).read_text())
        self.assertEqual({p.name for p in B.PATCHES.glob("serving-*")}, {B.patch_file(n).name for n in B.REDS})

    def test_the_tools_command_line_names_every_address_and_drops_its_rights(self):
        target, donor = {"pk": "aa", "v4": "10.244.0.19"}, {"pk": "bb", "v4": "10.241.0.11"}
        for v in S.VARIANTS:
            argv = S.tool_command(v, target, donor if v["donor"] else None, 130)
            self.assertEqual([argv[i + 1] for i, x in enumerate(argv) if x == "--source"], v["sources"])
            script = argv[argv.index("-c") + 1]
            for ip in set(v["sources"]) | set(v.get("fill", [])):
                self.assertIn(f"ip addr add {ip}/13 ", script)
            self.assertIn("--bounding-set=-all", script)
            self.assertEqual("--donor-pubkey" in argv, v["donor"])

    def test_directions_are_read_from_the_targets_side(self):
        p = AN.PORTS["p2p"]
        conns = [("t", p, "10.242.0.12", 40000), ("t", 50000, "10.245.9.10", p), ("t", 50001, "10.245.9.11", 41234)]
        self.assertEqual(S.directions(conns, "10.242.0.12"), {"Inbound"})
        self.assertEqual(S.directions(conns, "10.245.9.10"), {"Outbound"})
        self.assertEqual(S.dialled_hostile(conns, {"10.245.9.10", "10.245.9.11", "10.242.0.12"}), ["10.245.9.10", "10.245.9.11"])


def stand_in(blind: str = "", broken: str = "", unpinned: dict | None = None):
    """A runner that answers as the node would: `broken` is a check the plain node fails, `blind` a patch that changes nothing, `unpinned` the second reading."""
    calls = []

    def runner(name, v, way, newcomer, chains, node, numbers, logs, pinned=True):
        calls.append(name)
        if v is None:
            return {"honest": {"connected_after_s": 1.0, "directions": [way], "up_share": 1.0, "delivered_s": 4.0, "watched_s": 4.0}}
        key, program = f"{v['leg']}/{v['variant']}", node.parent.name
        if not pinned:
            return unpinned or not_pinned()
        if program == "plain":
            return undefended(key, broken) if broken in v["checks"] else good(key)
        if program == blind:
            return good(key)
        out = good(key)
        for c in v["reds"][program]:
            bad = undefended(key, c)
            out["tool"].update({k: x for k, x in bad["tool"].items() if x != good(key)["tool"].get(k)})
            for k in ("probes", "honest"):
                out[k] = bad[k] if bad[k] != good(key)[k] else out[k]
        return out
    return runner, calls


class WholeRun(unittest.TestCase):
    def go(self, legs: list[str], **kw) -> tuple[dict, list[str]]:
        runner, calls = stand_in(**kw)
        record = {"no_attack": {}, "runs": {}, "done": {}}
        with tempfile.TemporaryDirectory() as d, mock.patch.object(S.AN, "say"):
            S.run_legs(legs, Path(d) / "builds", Path(d), record, lambda: json.dumps(record), runner)
        return S.leg_verdicts(legs, record["done"]), calls

    def test_all_legs_pass_only_with_all_reds(self):
        legs, calls = self.go(S.LEGS)
        self.assertEqual({x["verdict"] for x in legs.values()}, {S.PASS}, legs)
        self.assertEqual(len(calls), len(S.CONTROLS) + sum(S.runs_of(v) for v in S.VARIANTS))

    def test_one_case_can_be_run_alone_with_its_controls(self):
        legs, calls = self.go([DRAIN])
        self.assertEqual({k: list(x["variants"]) for k, x in legs.items()}, {"serve-drain": ["seven-networks"]})
        self.assertEqual(legs["serve-drain"]["verdict"], S.PASS)
        self.assertEqual(calls, ["newcomer"] + [f"serve-drain-seven-networks-{x}" for x in ("plain", "plain-not-pinned", "serve-no-chosen-share", "serve-no-idle-limit")])

    def test_a_dialled_newcomer_served_at_once_makes_the_case_invalid(self):
        legs, _ = self.go([DRAIN], unpinned=not_pinned(delivered_s=5.0, refusals=0))
        self.assertEqual(legs["serve-drain"]["verdict"], S.INVALID)

    def test_a_patch_that_changes_nothing_makes_its_legs_invalid(self):
        for patch in B.REDS:
            legs, _ = self.go(S.LEGS, blind=patch)
            self.assertEqual({k for k, x in legs.items() if x["verdict"] == S.INVALID}, {v["leg"] for v in S.VARIANTS if patch in v["reds"]}, patch)

    def test_a_node_that_fails_a_check_fails_the_leg_and_its_reds_are_not_run(self):
        for key, check in EVERY:
            leg = key.split("/")[0]
            legs, calls = self.go([leg], broken=check)
            self.assertEqual(legs[leg]["verdict"], S.FAIL, key)
            self.assertFalse([c for c in calls if c.startswith(key.replace("/", "-")) and not c.endswith("plain")])


class Machine(unittest.TestCase):
    FREE = {"cores": 12, "load1": 0.2, "mem_total_gb": 16.4, "mem_available_mb": 12000, "disk_free_gb": 25.0, "busy": [], "sessions": [], "missing": []}
    ASK = {"asked_from": ["a", "b"], "between_containers": ["a", "b"], "host_to_container": True, "node_starts": True, "signals_inside_a_container": False}

    def test_a_busy_or_small_machine_is_refused(self):
        self.assertEqual(S.not_ready(self.FREE, True), [])
        for k, x in (("cores", 4), ("load1", 11.0), ("mem_total_gb", 8.0), ("mem_available_mb", 2000), ("disk_free_gb", 12.0), ("busy", ["xmrig (pid 9)"]),
                     ("sessions", ["agc-testnet"]), ("missing", ["tmux"])):
            self.assertEqual(len(S.not_ready({**self.FREE, k: x}, True)), 1, k)
        self.assertEqual(S.not_ready({**self.FREE, "disk_free_gb": 12.0}, False), [])

    def test_what_docker_cannot_do_here_stops_the_run_and_a_barred_signal_does_not(self):
        self.assertEqual(S.network_questions(self.ASK), [])
        for k, x in (("between_containers", ["a"]), ("between_containers", []), ("between_containers", ["a", "a"]), ("host_to_container", False), ("node_starts", False)):
            self.assertEqual(len(S.network_questions({**self.ASK, k: x})), 1, k)

    def test_nothing_is_started_on_a_machine_that_is_not_ready(self):
        with tempfile.TemporaryDirectory() as d:
            out = Path(d) / "r.json"
            with mock.patch.object(S, "probe_machine", return_value={**self.FREE, "busy": ["cargo (pid 1)"]}), \
                    mock.patch.object(S.B, "build_all", side_effect=AssertionError), mock.patch.object(S, "one_run", side_effect=AssertionError), \
                    mock.patch.object(S.AN, "docker", side_effect=AssertionError):
                self.assertEqual(S.main(["--record", str(out), "--work", f"{d}/agc-addr/w"]), 2)
            rec = json.loads(out.read_text())
        self.assertEqual({x["verdict"] for x in rec["legs"].values()}, {S.NOT_RUN})
        self.assertIn("busy", rec["why"][0])

    def started(self, d: str, **patches) -> tuple[int, dict, mock.Mock]:
        """`main` on a free machine where everything that would touch docker is a stand-in."""
        out, down = Path(d) / "r.json", mock.Mock()
        (Path(d) / "agc-addr" / "w" / "builds").mkdir(parents=True)
        (Path(d) / "agc-addr" / "w" / "builds" / "builds.json").write_text("{}")
        stand = {"probe_machine": mock.Mock(return_value=self.FREE), "docker_not_ready": mock.Mock(return_value=[]), "ask_docker": mock.Mock(return_value=self.ASK),
                 "make_chains": mock.Mock(), "teardown": down, "run_legs": mock.Mock(), **patches}
        saved = S.AN.BIN, S.AN.EX
        handlers = {s: S.signal.getsignal(s) for s in (S.signal.SIGINT, S.signal.SIGTERM, S.signal.SIGHUP)}
        try:
            with mock.patch.multiple(S, **stand), mock.patch.object(S.B, "problems", return_value=[]), mock.patch.object(S.AN, "RUN", Path(d) / "agc-addr" / "run"), \
                    mock.patch.object(S.AN, "all_prefixed", return_value=([], [])), mock.patch.object(S.TH, "tmux_sessions", return_value=[]):
                code = S.main(["--no-build", "--record", str(out), "--work", f"{d}/agc-addr/w"])
        finally:
            S.AN.BIN, S.AN.EX = saved
            for s, h in handlers.items():
                S.signal.signal(s, h)
        return code, json.loads(out.read_text()), down

    def test_a_machine_that_bars_the_network_reads_not_run_with_the_reason(self):
        with tempfile.TemporaryDirectory() as d:
            code, rec, down = self.started(d, ask_docker=mock.Mock(return_value={**self.ASK, "between_containers": []}), make_chains=mock.Mock(side_effect=AssertionError))
        self.assertEqual((code, rec["verdict"]), (1, S.NOT_RUN))
        self.assertIn("does not reach another", rec["legs"]["tip-flood"]["variants"]["one-network"]["reasons"][0])
        down.assert_called()

    def test_a_stop_or_a_crash_still_cleans_up_and_writes_the_record(self):
        for stop in (KeyboardInterrupt(), RuntimeError("no such thing")):
            with tempfile.TemporaryDirectory() as d:
                code, rec, down = self.started(d, run_legs=mock.Mock(side_effect=stop))
            self.assertEqual((code, rec["verdict"]), (1, S.NOT_RUN))
            self.assertTrue(rec["why"])
            down.assert_called()

    def test_a_record_holds_no_home_path_and_no_user_name(self):
        text = S.publishable('"/home/ann/x/repo/node" "/home/ann/y" "ann said" "annals"', "/home/ann", "ann", "/home/ann/x/repo")
        self.assertEqual(text, '"./node" "~/y" "<user> said" "annals"')


class Builds(unittest.TestCase):
    def test_builds_of_another_commit_or_an_unchanged_node_are_refused(self):
        with tempfile.TemporaryDirectory() as d:
            out, name = Path(d), "gate-no-pace"
            self.assertTrue(B.problems(out, [name]))
            sums = {}
            for rel in [f"plain/{p}" for p in B.PLAIN] + [f"{name}/agc_node"]:
                (out / rel).parent.mkdir(exist_ok=True)
                (out / rel).write_text(rel)
                sums[rel] = B.digest(out / rel)
            head = B.run(["git", "rev-parse", "HEAD"], B.REPO)

            def saved(**kw):
                (out / "builds.json").write_text(json.dumps({"commit": head, "sha256": sums, **kw}))
                return B.problems(out, [name])

            self.assertEqual(saved(), [])
            self.assertEqual(len(saved(commit="0")), 1)
            self.assertEqual(len(saved(sha256={**sums, f"{name}/agc_node": "0"})), 1)
            same = copy.copy(sums)
            (out / name / "agc_node").write_text("plain/agc_node")
            same[f"{name}/agc_node"] = sums["plain/agc_node"]
            self.assertIn("is the plain one", saved(sha256=same)[0])


if __name__ == "__main__":
    unittest.main()
