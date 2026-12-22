#!/usr/bin/env python3
"""Story 20.22b (D-834): unit tests of the connection legs' pure parts, on fabricated readings (no network, no docker).
python3 -m unittest testnet/scripts/test_story_20_22b.py"""
import ipaddress
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import agc_attack as AT  # noqa: E402
import attack_matrix as M  # noqa: E402
import connection_legs as C  # noqa: E402

NEW = ("listener-slow-one-address", "listener-slow-fleet", "listener-32", "listener-500", "identity-churn", "serve-drain")
OK = {"verdict": "pass", "reasons": []}
LATE = {"verdict": "fail", "reasons": ["late"]}


def came(first=5.0, up=2.0, synced=8.0, inbound=True):
    return {"http_up_s": up, "first_block_s": first, "synced_s": synced, "inbound_at_victim": inbound}


def listener(**change):
    base = {"expected_guards": ["inbound_cap_per_ip"], "refusals": {"inbound_cap_per_ip": 8}, "peak_per_address": 32, "peak_total": 33,
            "cap_per_address": 32, "cap_total": 500, "red_probe_served": False, "newcomer": came(), "control": came(), "block": OK, "block_control": OK,
            "attack_still_running": True, "probes_served": 3}
    return C.listener_leg_verdict({**base, **change})["verdict"]


class Table(unittest.TestCase):
    def test_story_20_22b_the_table_has_every_new_leg_and_is_still_complete(self):
        self.assertEqual(M.table_problems(), [])
        for leg in NEW:
            row = M.row(leg)
            self.assertIn(leg, AT.ATTACK_MATRIX_TIER)
            self.assertEqual((row["network"], row["story"]), ("addr", "20.22b"))
            self.assertIn(row["runner"], C.RUNNERS)
        lines = M.summary_lines({})
        self.assertTrue(all("NOT RUN" in ln for ln in lines[2:]))

    def test_story_20_22b_one_address_needs_a_stated_reason(self):
        silent = [dict(r, one_address_because="") if r["name"] == "listener-32" else r for r in M.TABLE]
        self.assertTrue(any("listener-32" in p for p in M.table_problems(silent)))

    def test_story_20_22b_a_real_red_control_is_not_summarised_as_a_judge_check(self):
        measured = {"verdict": "pass", "red_control": {"read_red": True}}
        lines = M.summary_lines({"listener-32": measured, "stream-pin": measured})
        by = {ln.split("|")[1].strip(): ln for ln in lines[2:]}
        self.assertIn("read red", by["listener-32"])
        self.assertIn("judge check only", by["stream-pin"])


class Pure(unittest.TestCase):
    def test_story_20_22b_the_spread_addresses_are_in_their_own_ranges_of_the_hostile_16(self):
        hosts = C.spread_addresses(16, 2)
        self.assertEqual(len({h["v4"] for h in hosts}), 16)
        self.assertEqual(len({ipaddress.ip_network(h["v4"] + "/24", strict=False) for h in hosts}), 8)
        self.assertEqual({h["v4_range"] for h in hosts}, {"10.245.0.0/16"})
        self.assertTrue(all(h["name"].startswith(C.AN.PREFIX) for h in hosts))

    def test_story_20_22b_the_nodes_refusal_lines_are_counted_by_guard_source_and_time(self):
        def line(at, ip, why):
            return (f"{at}.123 [comms::connection_manager::listener] [Thread:1] DEBUG Refusing inbound connection from '/ip4/{ip}/tcp/5000' before the "
                    f"handshake ({why}) // listener.rs:1")

        text = "\n".join([line("2026-12-07 10:00:00", "10.245.0.10", "per_ip"), line("2026-12-07 10:00:05", "10.245.0.10", "per_ip"),
                          line("2026-12-07 10:00:05", "10.241.0.11", "slots_full"), line("2026-12-07 09:00:00", "10.245.0.10", "inbound_cap")])
        self.assertEqual(C.refusals(text, "2026-12-07 10:00:00", {"10.245.0.10"}), {"per_ip": 2})
        self.assertEqual(C.refusals(text, "2026-12-07 10:00:00"), {"per_ip": 2, "slots_full": 1})

    def test_story_20_22b_only_inbound_connections_of_the_named_sources_are_counted(self):
        conns = [("10.244.0.19", 28110, "10.245.0.10", 1), ("10.244.0.19", 28110, "10.245.0.10", 2), ("10.244.0.19", 40000, "10.245.0.10", 28110),
                 ("10.244.0.19", 28110, "10.240.0.10", 3)]
        self.assertEqual(dict(C.inbound_from(conns, 28110, {"10.245.0.10"})), {"10.245.0.10": 2})

    def test_story_20_22b_the_nodes_limits_are_read_from_its_source(self):
        n = C.listener_numbers()
        self.assertLess(n["handshakes_per_ip"], n["per_ip"])
        self.assertLess(n["per_ip"] * n["range_addresses"], n["max_inbound"])


class ListenerControls(unittest.TestCase):
    def test_story_20_22b_a_listener_leg_passes_only_with_guard_control_and_red_probe(self):
        self.assertEqual(listener(), "pass")
        self.assertEqual(listener(red_probe_served=True), "invalid")      # the red control did not read red
        self.assertEqual(listener(refusals={}), "invalid")                # the attack never met the guard
        self.assertEqual(listener(control=came(synced=None)), "invalid")  # the honest control failed
        self.assertEqual(listener(block_control=LATE), "invalid")
        self.assertEqual(listener(newcomer=came(inbound=False)), "invalid")
        self.assertEqual(listener(attack_still_running=False), "invalid")  # the newcomer got in after the attack had ended

    def test_story_20_22b_a_listener_leg_reads_red_on_a_broken_cap_or_a_shut_out_honest_peer(self):
        self.assertEqual(listener(peak_per_address=33), "fail")
        self.assertEqual(listener(peak_total=501), "fail")
        self.assertEqual(listener(newcomer=came(first=None, synced=None, inbound=None)), "fail")
        self.assertEqual(listener(block=LATE), "fail")
        self.assertEqual(listener(probes_served=0), "fail")
        # a shut-out honest peer is not blamed on the node when the attack is not shown to be the cause
        shut = came(first=None, synced=None, inbound=None)
        self.assertEqual(listener(newcomer=shut, refusals={}), "invalid")
        self.assertEqual(listener(newcomer=shut, red_probe_served=True), "invalid")
        self.assertEqual(listener(newcomer=came(up=None, first=None, synced=None)), "invalid")      # never started
        # raw sockets: the socket count is not what the node admitted, so no cap is judged from it
        self.assertEqual(listener(cap_per_address=None, cap_total=None, peak_per_address=900, peak_total=900), "pass")


class DrainControls(unittest.TestCase):
    FULL = [{"why": "streams full", "refusals": 1, "bytes_left": 1 << 30, "streams_open": 12}]
    CONTROL = [came(first=5.0), came(first=6.0), came(first=7.0)]          # 3, 4, 5 s after start-up: median 4, threshold 13
    PROBES = [(2.0, False), (75.0, True), (2.0, False), (75.0, True)]

    def judge(self, chosen=None, stranger=None, lines=None, probes=None, control=None, block=OK, lines_chosen=None, stranger_probes=None):
        return C.drain_leg_verdict(control or self.CONTROL, chosen or came(first=6.0), stranger or came(first=62.0, synced=70.0),
                                   self.FULL if lines_chosen is None else lines_chosen, self.FULL if lines is None else lines, 12,
                                   probes or self.PROBES, block, OK, stranger_probes=stranger_probes)

    def test_story_20_22b_the_drain_is_void_or_red_on_each_missing_reading(self):
        self.assertEqual(self.judge(probes=[(2.0, False), (75.0, False)])["verdict"], "fail")          # never freed
        self.assertEqual(self.judge(lines_chosen=[])["verdict"], "invalid")
        self.assertEqual(self.judge(lines=[dict(self.FULL[0], bytes_left=0)])["verdict"], "invalid")   # bytes spent, not places
        self.assertEqual(self.judge(lines=[dict(self.FULL[0], streams_open=11)])["verdict"], "invalid")
        self.assertEqual(self.judge(chosen=came(first=6.0, synced=None))["verdict"], "fail")
        # served at 100 s: late for a drain the chosen round saw free at 75 s, not for its own drain, free only at 130 s
        late = came(first=102.0, synced=110.0)
        self.assertEqual(self.judge(stranger=late, stranger_probes=[(2.0, False), (336.0, True)])["verdict"], "pass")

    def test_story_20_22b_the_threshold_is_the_control_median(self):
        self.assertEqual(C.chosen_threshold(self.CONTROL), 13.0)
        self.assertIsNone(C.chosen_threshold(self.CONTROL + [came(first=None)]))

    def test_story_20_22b_the_drain_passes_when_the_chosen_is_served_and_the_stranger_waits(self):
        self.assertEqual(self.judge()["verdict"], "pass")

    def test_story_20_22b_the_drain_controls_read_red_and_an_unread_red_voids_the_pass(self):
        self.assertEqual(self.judge(chosen=came(first=60.0))["verdict"], "fail")                       # the reserve switched off
        self.assertEqual(self.judge(stranger=came(first=6.0))["verdict"], "invalid")                   # the stranger was not held back
        self.assertEqual(self.judge(stranger=came(first=None, synced=None))["verdict"], "fail")        # never served: not only while spent
        self.assertEqual(self.judge(stranger=came(first=250.0, synced=300.0))["verdict"], "fail")      # served long after the places were free
        self.assertEqual(self.judge(stranger=came(first=102.0, synced=110.0))["verdict"], "fail")      # places seen free at 75 s
        self.assertEqual(self.judge(stranger=came(up=None, first=None, synced=None))["verdict"], "invalid")
        self.assertEqual(self.judge(probes=[(2.0, True), (75.0, True)])["verdict"], "invalid")
        self.assertEqual(self.judge(lines=[])["verdict"], "invalid")
        self.assertEqual(self.judge(block=LATE)["verdict"], "fail")
        self.assertEqual(self.judge(control=[came(first=None)])["verdict"], "invalid")


class ChurnControls(unittest.TestCase):
    def test_story_20_22b_the_churn_leg_needs_its_paused_control_to_read_red(self):
        run = {"verdict": "pass", "reasons": []}
        self.assertEqual(C.churn_leg_verdict(run, {"verdict": "pass"}, OK, OK, 40)["verdict"], "pass")
        self.assertEqual(C.churn_leg_verdict(run, {"verdict": "invalid", "reasons": ["green"]}, OK, OK, 40)["verdict"], "invalid")
        self.assertEqual(C.churn_leg_verdict(run, {"verdict": "pass"}, OK, OK, 3)["verdict"], "invalid")
        self.assertEqual(C.churn_leg_verdict({"verdict": "fail", "reasons": ["refused"]}, {"verdict": "pass"}, OK, OK, 40)["verdict"], "fail")
        self.assertEqual(C.churn_leg_verdict(run, {"verdict": "pass"}, LATE, OK, 40)["verdict"], "fail")
        self.assertEqual(C.churn_leg_verdict(run, {"verdict": "pass"}, OK, LATE, 40)["verdict"], "invalid")


class Leftovers(unittest.TestCase):
    def test_story_20_22b_the_leftover_check_sees_a_newcomer_and_a_hostile_and_not_a_foreign_container(self):
        left = M.leftovers(["agc-addr-node1", "agc-addr-hostile3", "lead-desk-offload-node-1"], [], [])
        self.assertEqual(len(left), 2, left)


class Guards(unittest.TestCase):
    def test_story_20_22b_each_rows_counts_are_what_its_runner_starts(self):
        want = {"listener-slow-one-address": (C.CFG["sockets"], 1), "listener-slow-fleet": (C.CFG["sockets"] * C.CFG["fleet"], C.CFG["fleet"]),
                "listener-32": (C.CFG["established_ids"], 1),
                "listener-500": (C.CFG["total_ids_per_address"] * C.CFG["total_addresses"], C.CFG["total_addresses"])}
        for leg, counts in want.items():
            self.assertEqual((M.row(leg)["hostile_ids"], M.row(leg)["hostile_addresses"]), counts, leg)
        self.assertEqual(M.row("identity-churn")["hostile_addresses"], C.CFG["churn_addresses"])

    def test_story_20_22b_the_matrix_sends_a_connection_row_to_its_runner(self):
        with tempfile.TemporaryDirectory() as d, mock.patch.object(M, "RESULTS", Path(d)), mock.patch.object(C, "run") as run, \
                mock.patch.object(Path, "exists", return_value=True), \
                mock.patch.object(M, "run_stream_leg") as stream, mock.patch.object(M, "node_numbers", return_value={}), \
                mock.patch.object(M.LV, "node_constants", return_value={}), mock.patch.object(M.HS, "sha256", return_value="x"):
            run.return_value = {"verdict": "pass", "reasons": []}
            M.run_leg("listener-32")
            written = (Path(d) / "listener-32.json").read_text()
        self.assertEqual((run.call_count, stream.call_count), (1, 0), written)
        self.assertIn('"20.22b"', written)

    def test_story_20_22b_an_existing_network_is_never_torn_down(self):
        with mock.patch.object(C.AN, "all_prefixed", return_value=(["agc-addr-node1"], [])), mock.patch.object(C.M, "teardown") as down:
            with self.assertRaises(C.AN.Fail):
                C.run(M.row("listener-32"), {}, {})
        down.assert_not_called()

    def test_story_20_22b_a_directory_outside_the_run_folder_is_never_deleted(self):
        with tempfile.TemporaryDirectory() as d, mock.patch.object(C.AN, "rm_container"), mock.patch.object(C.AN, "safe_run_dir"), \
                mock.patch.object(C.shutil, "rmtree") as rmtree:
            with self.assertRaises(C.AN.Fail):
                C.fresh_identity({"name": "agc-addr-node1", "dir": d})
        rmtree.assert_not_called()


if __name__ == "__main__":
    unittest.main()
