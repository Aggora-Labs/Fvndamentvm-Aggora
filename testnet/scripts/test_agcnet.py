#!/usr/bin/env python3
"""Unit tests for the pure logic in agcnet.py (no network needed):  python3 -m unittest testnet/scripts/test_agcnet.py

These guard what the private-network results rest on: reference/phase1-math's emission schedule, which the coinbase audit
compares the nodes against (checked here against docs/economy.md's own table, which is FINAL, D-13), the stale-block accounting behind the
orphan baseline, **the verdict logic of the assertions** (tip agreement, the coinbase audit, the heal outcome: each
with a case that must FAIL, on a fake network, so an edit that turns a check into a no-op is caught), and the sha256
refusal that enforces the monerod pin. The behaviour of the real network is what assert_single_tip.sh,
partition_heal.sh and restart_node.sh show, and they need one.
"""
import hashlib
import io
import json
import os
import platform
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
import time
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import agcnet  # noqa: E402

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]

BLOCKS_A_YEAR = 525_600  # docs/economy.md section 2 (60 s since Story 1.25; 262,800 at 120 s)


class EmissionSchedule(unittest.TestCase):
    """The coinbase audit's reference: reference/phase1-math's block_reward, through its emission_schedule binary (NFR4)."""
    def test_block_one_pays_4398_agc_to_the_unit(self):
        self.assertEqual(agcnet.emission_schedule(1), [4_398_046_511_103])  # Story 1.25: 60 s (8,796 at 120 s)

    def test_block_five_is_the_value_a_running_node_paid(self):
        # Read off a running agc_node's coinbase output at height 5 (Story 4.1's first bring-up: 8,796,076,245,003 at 120 s); Story 1.25's 60 s rule
        # gives 4,398,042,316,801 (an independent replay; a running node at 60 s must pay it).
        self.assertEqual(agcnet.emission_schedule(5)[4], 4_398_042_316_801)

    def test_matches_the_economy_table(self):
        # docs/economy.md section 3: reward at the start of a year, and the miners' running total at its end (rounded to 0.01B).
        rewards = agcnet.emission_schedule(BLOCKS_A_YEAR * 10)
        total = lambda years: sum(rewards[: BLOCKS_A_YEAR * years]) / agcnet.COIN / 1e9  # noqa: E731
        start = lambda year: rewards[BLOCKS_A_YEAR * (year - 1)] / agcnet.COIN  # noqa: E731
        for year, table_total in ((1, 2.17), (2, 4.09), (5, 8.59), (10, 13.18)):
            self.assertAlmostEqual(total(year), table_total, delta=0.011, msg=f"year {year}")
        for year, table_reward in ((1, 4398), (2, 3880), (5, 2664), (10, 1424)):
            self.assertAlmostEqual(start(year), table_reward, delta=1.0, msg=f"year {year}")

    def test_the_tail_is_300_agc(self):
        # docs/economy.md section 4: the main curve ends in year 23, then 300 AGC a block forever at 60 s (600 at 120 s).
        self.assertEqual(agcnet.emission_schedule(BLOCKS_A_YEAR * 24)[-1], 300 * 10**9)

    def test_the_harness_keeps_no_copy_of_the_rule(self):
        # NFR4: reference/phase1-math is the one copy of the consensus arithmetic. A `>> 21` or the supply constant in the
        # harness would be a second one, free to drift from what the node calls.
        src = (HERE / "agcnet.py").read_text()
        for copy in (">> 21", "1 << 64", "MONEY_SUPPLY", "TAIL_REWARD"):
            self.assertNotIn(copy, src)


class StaleAccounting(unittest.TestCase):
    canon = [{"hash": "g"}, {"hash": "a"}, {"hash": "b"}, {"hash": "c"}]

    def rec(self, height, h, ok=True):
        return {"agc_height": height, "agc_hash": h if ok else None, "ok": ok}

    def test_canonical_and_stale_and_rejected(self):
        recs = [self.rec(1, "a"), self.rec(2, "b"), self.rec(2, "b2"), self.rec(3, "c"), self.rec(3, None, ok=False)]
        acct = agcnet.stale_accounting(None, recs, self.canon)
        self.assertEqual((acct["submitted"], acct["accepted_by_a_node"], acct["rejected"]), (5, 4, 1))
        self.assertEqual((acct["canonical"], acct["stale"], acct["stale_hashes"]), (3, 1, ["b2"]))

    def test_a_block_above_the_final_tip_is_stale(self):
        acct = agcnet.stale_accounting(None, [self.rec(9, "x")], self.canon)
        self.assertEqual(acct["stale"], 1)

    def test_wilson_interval_brackets_the_rate(self):
        lo, hi = agcnet.wilson(6, 60)
        self.assertAlmostEqual(lo, 0.0466, places=3)
        self.assertAlmostEqual(hi, 0.2015, places=3)
        self.assertEqual(agcnet.wilson(0, 0), (0.0, 1.0))
        self.assertEqual(agcnet.wilson(0, 30)[0], 0.0)


class Shell(unittest.TestCase):
    def test_status_view_is_not_the_shell_and_a_prompt_after_it_is(self):
        status = "02:17 v6.0.0 localnet State: Listening Tip: 1\n" * 3
        self.assertFalse(agcnet.in_shell(status))
        self.assertTrue(agcnet.in_shell(status + ">> list-connections\nNo active node connections.\n>> "))
        self.assertTrue(agcnet.in_shell(status + ">> version\n02:18 WARN something logged after the prompt\n"))
        self.assertFalse(agcnet.in_shell(">> version\n" + status))   # a status line after the last prompt: back in watch mode

    def test_a_pane_with_neither_marker_is_unknown_and_never_gets_a_blind_ctrl_c(self):
        self.assertEqual(agcnet.shell_state("some log line\nanother log line\n"), "unknown")
        self.assertFalse(agcnet.in_shell("some log line\n"))
        self.assertEqual(agcnet.shell_state("02:17 v6.0.0 localnet State: Listening Tip: 1\n"), "status")
        self.assertEqual(agcnet.shell_state("02:17 v6.0.0 localnet State: Listening\n>> "), "shell")

    def test_percentile(self):
        self.assertEqual(agcnet.pct([3, 1, 2], 0.5), 2)
        self.assertEqual(agcnet.pct([], 0.5) != agcnet.pct([], 0.5), True)   # nan


class FakeNet:
    """What the checks read of a Net: the node count."""
    def __init__(self, n):
        self.n = n


class Gone(unittest.TestCase):
    @unittest.skipUnless(platform.system() == "Linux", "reads /proc")
    def test_a_zombie_first_thread_is_not_gone_while_another_thread_runs(self):
        # A second thread sleeps while the first one ends: the state a killed node passes through
        code = "import ctypes, threading, time\nthreading.Thread(target=time.sleep, args=(2,)).start()\nctypes.CDLL(None).pthread_exit(None)\n"
        p = subprocess.Popen([sys.executable, "-c", code])
        try:
            end = time.monotonic() + 10
            while "State:\tZ" not in Path(f"/proc/{p.pid}/status").read_text():
                self.assertLess(time.monotonic(), end, "the first thread never ended")
                time.sleep(0.02)
            self.assertFalse(agcnet._gone(p.pid))
            while not agcnet._gone(p.pid):
                self.assertLess(time.monotonic(), end, "never counted as gone")
                time.sleep(0.05)
        finally:
            p.kill()
            p.wait()


class Agreement(unittest.TestCase):
    """The PASS of assert_single_tip.sh, partition_heal.sh and restart_node.sh: agreement on one tip and at every height."""

    def setUp(self):
        self._saved = (agcnet.tips, agcnet.header, agcnet.coinbase_of)

    def tearDown(self):
        agcnet.tips, agcnet.header, agcnet.coinbase_of = self._saved

    def install(self, chains, prev_override=None):
        """`chains[i]` is node i's hashes at heights 0..H, or None for a node that does not answer."""
        def tips(net, nodes=None):
            nodes = list(range(net.n)) if nodes is None else nodes
            return {i: None if chains[i] is None else
                    {"height": len(chains[i]) - 1, "hash": chains[i][-1], "acc": len(chains[i]), "synced": True} for i in nodes}

        def header(net, i, h):
            prev = (prev_override or {}).get(h, chains[i][h - 1] if h else "00")
            return {"hash": chains[i][h], "prev": prev, "height": h, "timestamp": 0, "outputs": h, "kernels": h,
                    "algo": "RandomXM", "pow_data": ""}
        agcnet.tips, agcnet.header = tips, header

    GOOD = ["g", "a", "b", "c"]

    def test_agreeing_nodes_pass(self):
        self.install({0: self.GOOD, 1: self.GOOD, 2: self.GOOD})
        r = agcnet.chain_agreement(FakeNet(3))
        self.assertEqual((r["tip_height"], r["tip_hash"], r["headers_compared"]), (3, "c", 12))

    def test_headers_with_no_prev_skip_the_link_check_and_still_agree(self):
        """What the real /get_agc_hash_at gives: `prev` None everywhere. Hash agreement is checked; the link check is skipped, not failed."""
        self.install({0: self.GOOD, 1: self.GOOD})
        base = agcnet.header
        agcnet.header = lambda net, i, h: {**base(net, i, h), "prev": None}
        r = agcnet.chain_agreement(FakeNet(2))
        self.assertEqual(r["tip_height"], 3)

    def test_a_node_that_differs_at_an_interior_height_fails(self):
        self.install({0: self.GOOD, 1: ["g", "a", "X", "c"], 2: self.GOOD})      # same tip, different history
        with self.assertRaisesRegex(agcnet.Fail, "disagree"):
            agcnet.chain_agreement(FakeNet(3))

    def test_different_tips_or_heights_or_a_silent_node_fail(self):
        self.install({0: self.GOOD, 1: ["g", "a", "b", "d"], 2: self.GOOD})
        with self.assertRaisesRegex(agcnet.Fail, "different tip hashes"):
            agcnet.chain_agreement(FakeNet(3))
        self.install({0: self.GOOD, 1: self.GOOD[:3], 2: self.GOOD})
        with self.assertRaisesRegex(agcnet.Fail, "different heights"):
            agcnet.chain_agreement(FakeNet(3))
        self.install({0: self.GOOD, 1: None, 2: self.GOOD})
        with self.assertRaisesRegex(agcnet.Fail, "does not answer"):
            agcnet.chain_agreement(FakeNet(3))

    def test_a_prev_hash_that_does_not_link_to_the_block_below_fails(self):
        self.install({0: self.GOOD, 1: self.GOOD}, prev_override={2: "zzz"})
        with self.assertRaisesRegex(agcnet.Fail, "prev_hash"):
            agcnet.chain_agreement(FakeNet(2))

    def test_wait_single_tip_needs_every_node_on_one_hash(self):
        self.install({0: self.GOOD, 1: self.GOOD})
        self.assertTrue(agcnet.wait_single_tip(FakeNet(2), timeout=2, stable=0.0)[0])
        self.install({0: self.GOOD, 1: ["g", "a", "b", "d"]})
        self.assertFalse(agcnet.wait_single_tip(FakeNet(2), timeout=0.3, stable=0.0)[0])
        self.install({0: self.GOOD, 1: None})
        self.assertFalse(agcnet.wait_single_tip(FakeNet(2), timeout=0.3, stable=0.0)[0])

    def coinbases(self, value_at=None, commitment_of=None):
        want = agcnet.emission_schedule(3)
        agcnet.coinbase_of = lambda net, i, block_hash, height: {
            "value": (value_at or {}).get(height, want[height - 1]),
            "commitment": (commitment_of or (lambda i, h: f"c{h}"))(i, height)}

    CANON = [{"hash": "g"}, {"hash": "a"}, {"hash": "b"}, {"hash": "c"}]

    def test_the_coinbase_audit_passes_on_the_emission_curve(self):
        self.coinbases()
        r = agcnet.supply_audit(FakeNet(3), self.CANON)
        self.assertEqual((r["height"], r["minted_atomic"]), (3, sum(agcnet.emission_schedule(3))))

    def test_the_coinbase_audit_fails_on_a_wrong_reward_or_disagreeing_nodes(self):
        self.coinbases(value_at={2: 1})
        with self.assertRaisesRegex(agcnet.Fail, "height 2: the coinbase pays 1"):
            agcnet.supply_audit(FakeNet(3), self.CANON)
        self.coinbases(commitment_of=lambda i, h: f"c{h}" if i < 2 else "other")
        with self.assertRaisesRegex(agcnet.Fail, "disagree on the coinbase"):
            agcnet.supply_audit(FakeNet(3), self.CANON)


class CoinbaseOf(unittest.TestCase):
    """coinbase_of is FENCED (D-114): it names the removed legacy read surface and reads nothing."""

    def test_the_fence_raises_a_named_error_and_makes_no_request(self):
        saved = agcnet.http_get
        agcnet.http_get = lambda *a, **k: self.fail("the fenced audit must not read the node")
        try:
            net = FakeNet(1)
            net.nodes = [{"http": "http://x"}]
            with self.assertRaisesRegex(agcnet.Fail, "Tari-typed audit, removed with the legacy read surface"):
                agcnet.coinbase_of(net, 0, "ab" * 32, 3)
        finally:
            agcnet.http_get = saved


class AgcProbes(unittest.TestCase):
    """tip() and header() against a fake node that answers ONLY the AGC routes."""

    def serve(self, tip_body):
        import http.server, threading
        asked = []

        class H(http.server.BaseHTTPRequestHandler):
            def do_GET(self):
                asked.append(self.path)
                if self.path == "/get_agc_tip":
                    body = json.dumps(tip_body).encode()
                elif self.path.startswith("/get_agc_hash_at?height="):
                    body = json.dumps({"height": int(self.path.split("=")[1]), "hash": "ab" * 32}).encode()
                else:
                    self.send_response(404)
                    self.end_headers()
                    return
                self.send_response(200)
                self.end_headers()
                self.wfile.write(body)

            def log_message(self, *a):
                pass
        srv = http.server.HTTPServer(("127.0.0.1", 0), H)
        threading.Thread(target=srv.serve_forever, daemon=True).start()
        self.addCleanup(srv.server_close)
        self.addCleanup(srv.shutdown)
        net = FakeNet(1)
        net.nodes = [{"http": f"http://127.0.0.1:{srv.server_port}"}]
        return net, asked

    def test_tip_reads_get_agc_tip_only(self):
        net, asked = self.serve({"agc": True, "has_tip": True, "height": 4, "hash": "cd" * 32, "health": "healthy"})
        self.assertEqual(agcnet.tip(net, 0), {"height": 4, "hash": "cd" * 32, "acc": 5, "synced": True})
        self.assertEqual(asked, ["/get_agc_tip"])

    def test_no_tip_yet_a_legacy_node_and_an_unhealthy_node(self):
        net, _ = self.serve({"agc": True, "has_tip": False, "height": 0, "hash": "", "health": "healthy"})
        self.assertIsNone(agcnet.tip(net, 0))
        net, _ = self.serve({"agc": False, "has_tip": False, "height": 0, "hash": "", "health": "no chain model"})
        self.assertIsNone(agcnet.tip(net, 0))
        net, _ = self.serve({"agc": True, "has_tip": True, "height": 1, "hash": "ee", "health": "stuck: x"})
        self.assertFalse(agcnet.tip(net, 0)["synced"])

    def test_a_truncated_tip_body_is_no_answer_not_a_traceback(self):
        net, _ = self.serve({"agc": True, "has_tip": True, "health": "healthy"})
        self.assertIsNone(agcnet.tip(net, 0))

    def test_header_retries_the_nodes_429_and_fails_by_name_on_a_missing_or_wrong_height(self):
        # the node bounds its AGC reads at 4 at once and answers 429 past it; chain_agreement asks with 16 workers.
        import http.server, threading
        hits = []

        class H(http.server.BaseHTTPRequestHandler):
            def do_GET(self):
                hits.append(self.path)
                h = int(self.path.split("=")[1])
                if h == 1 and len(hits) < 3:
                    self.send_response(429)
                    self.end_headers()
                    return
                if h == 9:
                    self.send_response(404)
                    self.end_headers()
                    return
                body = json.dumps({"height": 6 if h == 7 else h, "hash": "" if h == 8 else "ab" * 32}).encode()
                self.send_response(200)
                self.end_headers()
                self.wfile.write(body)

            def log_message(self, *a):
                pass
        srv = http.server.HTTPServer(("127.0.0.1", 0), H)
        threading.Thread(target=srv.serve_forever, daemon=True).start()
        self.addCleanup(srv.server_close)
        self.addCleanup(srv.shutdown)
        net = FakeNet(1)
        net.nodes = [{"http": f"http://127.0.0.1:{srv.server_port}"}]
        self.assertEqual(agcnet.header(net, 0, 1)["hash"], "ab" * 32)
        self.assertEqual(len(hits), 3)
        with self.assertRaisesRegex(agcnet.Fail, "no AGC hash at height 9"):
            agcnet.header(net, 0, 9)
        with self.assertRaisesRegex(agcnet.Fail, "no AGC hash at height 7"):
            agcnet.header(net, 0, 7)
        with self.assertRaisesRegex(agcnet.Fail, "no AGC hash at height 8"):          # an empty hash would make every node "agree"
            agcnet.header(net, 0, 8)

    def test_up_sh_http_up_is_satisfied_by_get_agc_tip_alone(self):
        """The shipped probe line from up.sh, run by bash against a node that answers ONLY /get_agc_tip, before and after genesis."""
        line = next(ln.strip() for ln in (Path(__file__).resolve().parent / "up.sh").read_text().splitlines()
                    if ln.strip().startswith("http_up()"))
        for body in ({"agc": True, "has_tip": False, "height": 0, "hash": "", "health": "healthy"},
                     {"agc": True, "has_tip": True, "height": 3, "hash": "cd" * 32, "health": "healthy"}):
            net, asked = self.serve(body)
            port = net.nodes[0]["http"].rsplit(":", 1)[1]
            r = subprocess.run(["bash", "-c", f"set -euo pipefail; http() {{ echo {port}; }}; {line}; http_up 0"], capture_output=True)
            self.assertEqual(r.returncode, 0, r.stderr)
            self.assertEqual(asked, ["/get_agc_tip"])
        r = subprocess.run(["bash", "-c", f"set -euo pipefail; http() {{ echo 1; }}; {line}; http_up 0"], capture_output=True)
        self.assertNotEqual(r.returncode, 0)                                   # nothing listening: not up

    def test_header_reads_the_hash_and_fences_tari_fields(self):
        net, asked = self.serve({})
        hd = agcnet.header(net, 0, 7)
        self.assertEqual((hd["hash"], hd["height"], hd["prev"]), ("ab" * 32, 7, None))
        self.assertEqual(asked, ["/get_agc_hash_at?height=7"])
        with self.assertRaisesRegex(agcnet.Fail, "Tari-typed audit, removed with the legacy read surface"):
            hd["pow_data"]


class HealOutcome(unittest.TestCase):
    """The partition test's verdict after the heal (agcnet.check_heal_outcome)."""

    def canon(self, hashes):
        return [{"hash": h, "height": k, "outputs": k, "kernels": k} for k, h in enumerate(hashes)]

    # fork point at height 1 (hash "f"); A mined "a1", B mined "b1", "b2"

    def test_the_winning_side_is_the_chain_and_no_loser_survives(self):
        agcnet.check_heal_outcome(self.canon(["g", "f", "b1", "b2"]), 1, ["a1"], ["b1", "b2"])

    def test_a_loser_that_survived_fails(self):
        # the "losing" side's block is on the final chain (the halves were never apart): the winner check alone would pass
        with self.assertRaisesRegex(agcnet.Fail, "survived the heal"):
            agcnet.check_heal_outcome(self.canon(["g", "f", "b1", "b2"]), 1, ["b1"], ["b1", "b2"])

    def test_a_missing_or_wrong_winner_fails(self):
        with self.assertRaisesRegex(agcnet.Fail, "not the winning side"):
            agcnet.check_heal_outcome(self.canon(["g", "f", "zz", "b2"]), 1, ["a1"], ["b1", "b2"])
        with self.assertRaisesRegex(agcnet.Fail, "not the winning side"):
            agcnet.check_heal_outcome(self.canon(["g", "f", "b1"]), 1, ["a1"], ["b1", "b2"])      # chain too short

    def test_a_block_with_more_than_its_coinbase_fails(self):
        c = self.canon(["g", "f", "b1", "b2"])
        c[3]["outputs"] = 5
        with self.assertRaisesRegex(agcnet.Fail, "exactly one coinbase"):
            agcnet.check_heal_outcome(c, 1, ["a1"], ["b1", "b2"])

    def test_a_block_with_more_than_its_kernel_fails(self):
        c = self.canon(["g", "f", "b1", "b2"])
        c[3]["kernels"] = 5      # the right number of outputs, a duplicated kernel
        with self.assertRaisesRegex(agcnet.Fail, "exactly one coinbase"):
            agcnet.check_heal_outcome(c, 1, ["a1"], ["b1", "b2"])

    def test_only_a_deep_row_new_since_the_partition_counts_as_the_rewind(self):
        table = "1 | #57 (aa) | #49 (bb) | 9 added, 8 removed | 2026-09-28 10:00:01\n2 | #60 (cc) | #59 (dd) | 2 added, 1 removed | 2026-09-28 10:05:00\n"
        earlier = agcnet.reorg_rows(table.splitlines()[0])      # an earlier partition on the same network left the deep row
        self.assertIsNone(agcnet.new_deep_reorg_row(table, earlier, 8))
        self.assertEqual(agcnet.new_deep_reorg_row(table, [], 8), table.splitlines()[0])
        self.assertIsNone(agcnet.new_deep_reorg_row(table, [], 9))
        self.assertIsNone(agcnet.new_deep_reorg_row(table, None, 8))      # no snapshot: nothing can be shown new

    def test_an_orphaned_coinbase_in_the_final_chain_fails(self):
        agcnet.check_orphaned_coinbases_gone({"a1", "a2"}, ["b1", "b2"])
        with self.assertRaisesRegex(agcnet.Fail, "1 coinbase output"):
            agcnet.check_orphaned_coinbases_gone({"a1", "a2"}, ["b1", "a2"])

    def test_only_a_deep_enough_tip_switch_counts_as_the_rewind(self):
        table = "0 | t | 2 added, 1 removed\n1 | t | 9 added, 8 removed\nnoise 3 added, 20 removed\n"
        self.assertEqual(agcnet.deep_reorg_rows(table, 8), ["1 | t | 9 added, 8 removed"])
        self.assertEqual(agcnet.deep_reorg_rows(table, 9), [])


class Estimate(unittest.TestCase):
    def test_approx_bytes_counts_bytes_hex_and_integers(self):
        self.assertEqual(agcnet.approx_bytes({"a": [1, 2, 3], "b": "abcd", "c": 5, "d": "hello"}), 3 + 2 + 8 + 5)

    def test_a_network_with_no_block_yet_has_no_size_estimate_instead_of_a_traceback(self):
        saved = agcnet.tip
        try:
            agcnet.tip = lambda net, i: {"height": 0, "hash": "g", "acc": 1, "synced": False}
            self.assertIsNone(agcnet.empty_block_estimate(FakeNet(1))["block_bytes_estimate"])
            agcnet.tip = lambda net, i: None
            self.assertIsNone(agcnet.empty_block_estimate(FakeNet(1))["block_bytes_estimate"])
        finally:
            agcnet.tip = saved


class Mining(unittest.TestCase):
    def test_a_submit_that_raises_still_leaves_a_record_so_the_block_count_adds_up(self):
        class BrokenMiner:
            def __init__(self, net, node):
                self.node = node

            def template(self):
                return {"blob": "", "monero_height": 5, "agc_height": 7, "agc_reward": 1, "agc_difficulty": 1}

            def submit(self, tpl, rng):
                raise OSError("connection reset")
        saved = (agcnet.Miner, agcnet.tip)
        try:
            agcnet.Miner = BrokenMiner
            agcnet.tip = lambda net, i: {"height": 6, "hash": "t", "acc": 1, "synced": True}
            errors = []
            recs = agcnet.run_mining(FakeNet(1), [0], 3, 0.02, seed=1, errors_out=errors)
        finally:
            agcnet.Miner, agcnet.tip = saved
        self.assertEqual(len(recs), 3)
        self.assertTrue(all(not r["ok"] and "connection reset" in r["raw"] for r in recs))
        self.assertEqual(len(errors), 3)
        acct = agcnet.stale_accounting(None, recs, [{"hash": "g"}])
        self.assertEqual((acct["submitted"], acct["rejected"], acct["accepted_by_a_node"]), (3, 3, 0))

    def test_a_zero_interval_or_no_miner_is_refused(self):
        with self.assertRaises(agcnet.Fail):
            agcnet.run_mining(FakeNet(1), [0], 3, 0)
        with self.assertRaises(agcnet.Fail):
            agcnet.run_mining(FakeNet(1), [], 3, 1.0)


class FetchMonerod(unittest.TestCase):
    """fetch_monerod.sh installs a tarball whose sha256 is the pinned one and refuses any other, and uses a monerod binary only
    if its sha256 is the pinned one: from the tarball, from the cache, or given as MONEROD= (H-4)."""

    def setUp(self):
        if platform.system() != "Linux" or platform.machine() != "x86_64":
            self.skipTest("the pinned tarball is Linux x86_64")
        self.tmp = Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, self.tmp, ignore_errors=True)
        pins = (ROOT / "toolchain" / "pins.env").read_text()
        self.version = re.search(r"^MONEROD_VERSION=(\S+)", pins, re.M).group(1)
        self.pins = pins

    def test_the_real_pins_name_a_binary(self):
        self.assertRegex(self.pins, r"(?m)^MONEROD_SHA256=[0-9a-f]{64}$")

    def run_fetch(self, tarball_bytes, pinned_sha, pinned_bin_sha, monerod=None):
        repo = self.tmp / "repo"
        (repo / "testnet" / "scripts").mkdir(parents=True, exist_ok=True)
        (repo / "toolchain").mkdir(exist_ok=True)
        for f in ("fetch_monerod.sh", "lib.sh"):
            shutil.copy(HERE / f, repo / "testnet" / "scripts" / f)
        (self.tmp / "monero.tar.bz2").write_bytes(tarball_bytes)
        pins = re.sub(r"^MONEROD_URL=.*$", f"MONEROD_URL=file://{self.tmp}/monero.tar.bz2", self.pins, flags=re.M)
        pins = re.sub(r"^MONEROD_TARBALL_SHA256=.*$", f"MONEROD_TARBALL_SHA256={pinned_sha}", pins, flags=re.M)
        pins = re.sub(r"^MONEROD_SHA256=.*$", f"MONEROD_SHA256={pinned_bin_sha}", pins, flags=re.M)
        (repo / "toolchain" / "pins.env").write_text(pins)
        env = {k: v for k, v in os.environ.items() if k != "MONEROD"}
        if monerod is not None:
            env["MONEROD"] = str(monerod)
        env["AGC_TESTNET_CACHE"] = str(self.tmp / "cache")
        return subprocess.run(["bash", str(repo / "testnet" / "scripts" / "fetch_monerod.sh")], capture_output=True, text=True, env=env)

    def monerod_bytes(self, version_line):
        return f"#!/bin/sh\necho \"{version_line}\"\n".encode()

    def fake_tarball(self, version_line):
        buf = io.BytesIO()
        with tarfile.open(fileobj=buf, mode="w:bz2") as tf:
            data = self.monerod_bytes(version_line)
            ti = tarfile.TarInfo(f"monero-x86_64-linux-gnu-{self.version}/monerod")
            ti.size, ti.mode = len(data), 0o755
            tf.addfile(ti, io.BytesIO(data))
        return buf.getvalue()

    def good(self):
        """A tarball, its sha256 and the sha256 of the monerod in it, reporting the pinned version."""
        line = f"Monero 'Fake' ({self.version}-release)"
        tb = self.fake_tarball(line)
        return tb, hashlib.sha256(tb).hexdigest(), hashlib.sha256(self.monerod_bytes(line)).hexdigest()

    def installed(self):
        return list((self.tmp / "cache").glob("monero-*/monerod"))

    def test_a_tarball_with_the_pinned_hash_is_installed(self):
        tb, sha, bin_sha = self.good()
        r = self.run_fetch(tb, sha, bin_sha)
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(len(self.installed()), 1)
        self.assertTrue(r.stdout.strip().endswith("/monerod"))

    def test_a_tarball_with_any_other_hash_is_refused_and_nothing_is_installed(self):
        tb, _, bin_sha = self.good()
        r = self.run_fetch(tb, "0" * 64, bin_sha)
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("sha256 mismatch", r.stderr)
        self.assertEqual(self.installed(), [])

    def test_a_binary_other_than_the_pinned_one_in_the_tarball_is_refused_and_removed(self):
        tb, sha, _ = self.good()
        r = self.run_fetch(tb, sha, "0" * 64)
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("MONEROD_SHA256", r.stderr)
        self.assertEqual(self.installed(), [])

    def test_a_cached_binary_that_changed_is_not_used(self):
        tb, sha, bin_sha = self.good()
        self.assertEqual(self.run_fetch(tb, sha, bin_sha).returncode, 0)
        cached = self.installed()[0]
        cached.write_text("#!/bin/sh\necho tampered\n")
        r = self.run_fetch(tb, sha, bin_sha)      # re-installed from the pinned tarball, not trusted from the marker file
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(hashlib.sha256(cached.read_bytes()).hexdigest(), bin_sha)
        self.assertIn("downloading", r.stderr)

    def fake_monerod(self, version_line):
        f = self.tmp / "my-monerod"
        f.write_bytes(self.monerod_bytes(version_line))
        f.chmod(0o755)
        return f

    def test_a_monerod_you_supply_is_accepted_only_if_it_is_the_pinned_binary(self):
        tb, _, bin_sha = self.good()
        ok = self.run_fetch(tb, "0" * 64, bin_sha, monerod=self.fake_monerod(f"Monero 'Fake' ({self.version}-release)"))
        self.assertEqual(ok.returncode, 0, ok.stderr)
        # another version; one the pinned string is only the start of; and the pinned version string from a different binary
        for line in ("Monero 'Fake' (v0.18.4.0-release)", f"Monero 'Fake' ({self.version}0-release)", f"Monero 'Other' ({self.version}-release)"):
            r = self.run_fetch(tb, "0" * 64, bin_sha, monerod=self.fake_monerod(line))
            self.assertNotEqual(r.returncode, 0, line)
            self.assertIn("is not the pinned monerod", r.stderr)
        self.assertEqual(self.installed(), [])      # the override never touches the cache


class Verdicts(unittest.TestCase):
    """The PASS/FAIL clauses of assert_single_tip.sh, partition_heal.sh and restart_node.sh that are not about agreement:
    each has a case that must fail, so an edit that turns a clause into a no-op is caught."""

    REC = {"ok": True, "miner": 3, "raw": None, "agc_height": 8, "agc_hash": "h8", "monero_height": 20}
    MO0 = {"height": 20, "top_block_hash": "aa" * 32}
    MO1 = {"height": 21, "top_block_hash": "bb" * 32}
    HD = {"algo": "RandomXM", "pow_data": "00" + "aa" * 32 + "ff"}
    TIPS = {0: {"height": 8, "hash": "h8"}, 1: {"height": 8, "hash": "h8"}}

    def block(self, **over):
        a = dict(k=1, agc_h0=7, agc_hash="h8", mo0=self.MO0, mo1=self.MO1, hd=self.HD, t1=self.TIPS)
        a.update(over)
        agcnet.check_sequential_block(**a)

    def test_a_good_sequential_block_passes(self):
        agcnet.check_accepted_at(1, self.REC, 8)
        self.block()

    def test_a_refused_or_misplaced_submission_fails(self):
        with self.assertRaisesRegex(agcnet.Fail, "not accepted"):
            agcnet.check_accepted_at(1, {**self.REC, "ok": False, "raw": "boom"}, 8)
        with self.assertRaisesRegex(agcnet.Fail, "expected 9"):
            agcnet.check_accepted_at(1, self.REC, 9)

    def test_monero_must_advance_by_exactly_one(self):
        for h in (20, 22):
            with self.assertRaisesRegex(agcnet.Fail, "expected \\+1"):
                self.block(mo1={**self.MO1, "height": h})

    def test_the_block_must_be_merge_mining_that_names_the_monero_block_it_extends(self):
        with self.assertRaisesRegex(agcnet.Fail, "not RandomXM"):
            self.block(hd={**self.HD, "algo": "Sha3x"})
        with self.assertRaisesRegex(agcnet.Fail, "does not name the Monero block"):
            self.block(hd={**self.HD, "pow_data": "00" * 40})

    def test_every_node_must_answer_and_hold_this_block_at_this_height(self):
        with self.assertRaisesRegex(agcnet.Fail, "do not answer"):
            self.block(t1={0: self.TIPS[0], 1: None})
        with self.assertRaisesRegex(agcnet.Fail, "tips differ"):
            self.block(t1={0: self.TIPS[0], 1: {"height": 8, "hash": "other"}})
        with self.assertRaisesRegex(agcnet.Fail, "tips differ"):
            self.block(t1={0: {"height": 9, "hash": "h8"}, 1: {"height": 9, "hash": "h8"}})

    def recs(self, n, heights=None, **over):
        return [{**self.REC, "monero_height": (heights or list(range(20, 20 + n)))[k], **over} for k in range(n)]

    def test_the_concurrent_phase_passes_and_counts_distinct_monero_heights(self):
        self.assertEqual(agcnet.check_concurrent_phase(self.recs(3), 3, 3), 3)
        self.assertEqual(agcnet.check_concurrent_phase(self.recs(3, heights=[20, 20, 21]), 3, 2), 2)     # two miners on one Monero tip

    def test_the_concurrent_phase_fails_on_a_short_run_a_refused_block_or_a_wrong_monero_advance(self):
        with self.assertRaisesRegex(agcnet.Fail, "2 concurrent submissions were made, 3 were asked for"):
            agcnet.check_concurrent_phase(self.recs(2), 3, 2)
        bad = self.recs(3)
        bad[1] = {**bad[1], "ok": False, "raw": "refused"}
        with self.assertRaisesRegex(agcnet.Fail, "1 of 3 .* not accepted"):
            agcnet.check_concurrent_phase(bad, 3, 3)
        with self.assertRaisesRegex(agcnet.Fail, "Monero advanced 2 for 3 submissions on 3 distinct"):
            agcnet.check_concurrent_phase(self.recs(3), 3, 2)
        with self.assertRaisesRegex(agcnet.Fail, "Monero advanced 3"):
            agcnet.check_concurrent_phase(self.recs(3, heights=[20, 20, 21]), 3, 3)

    SA = {"hash": "a", "height": 57, "acc": 58}
    SB = {"hash": "b", "height": 63, "acc": 64}

    def test_the_diverged_halves_pass_only_if_different_at_the_right_heights_with_b_heavier(self):
        agcnet.check_diverged(self.SA, self.SB, 49, 8, 14)
        with self.assertRaisesRegex(agcnet.Fail, "did not partition"):
            agcnet.check_diverged(self.SA, {**self.SB, "hash": "a"}, 49, 8, 14)
        with self.assertRaisesRegex(agcnet.Fail, "expected heights 57 / 63"):
            agcnet.check_diverged(self.SA, {**self.SB, "height": 62}, 49, 8, 14)
        with self.assertRaisesRegex(agcnet.Fail, "B is not the heavier"):
            agcnet.check_diverged(self.SA, {**self.SB, "acc": 58}, 49, 8, 14)      # equal weight: a tie is not "heavier"
        with self.assertRaisesRegex(agcnet.Fail, "B is not the heavier"):
            agcnet.check_diverged(self.SA, {**self.SB, "acc": 10}, 49, 8, 14)

    def test_the_heal_must_end_on_the_heavier_tip(self):
        agcnet.check_converged_on({"hash": "b", "height": 63}, self.SB)
        with self.assertRaisesRegex(agcnet.Fail, "not on the heavier chain"):
            agcnet.check_converged_on({"hash": "a", "height": 57}, self.SB)
        with self.assertRaisesRegex(agcnet.Fail, "not on the heavier chain"):
            agcnet.check_converged_on({"hash": "b", "height": 64}, self.SB)
        with self.assertRaisesRegex(agcnet.Fail, "not on the heavier chain"):
            agcnet.check_converged_on({"hash": "other", "height": 63}, self.SB)      # the right height, another block

    def test_every_side_a_node_must_show_it_rewound(self):
        agcnet.check_rewind_evidence({0: "log line", 1: "list-reorgs: row"}, 8)
        with self.assertRaisesRegex(agcnet.Fail, r"side-A node\(s\) \[1\] left no trace"):
            agcnet.check_rewind_evidence({0: "log line", 1: None}, 8)

    BEFORE = {"height": 73, "hash": "h73"}

    def test_a_restarted_node_keeps_its_height_and_its_block(self):
        agcnet.check_came_back_at_height(9, self.BEFORE, {"height": 73})
        agcnet.check_came_back_at_height(9, self.BEFORE, {"height": 80})     # it may already be ahead
        with self.assertRaisesRegex(agcnet.Fail, "lost blocks"):
            agcnet.check_came_back_at_height(9, self.BEFORE, {"height": 72})
        self.assertFalse(agcnet.check_restart_from_disk(9, self.BEFORE, "h73", "h73"))
        with self.assertRaisesRegex(agcnet.Fail, "changed across the restart"):
            agcnet.check_restart_from_disk(9, self.BEFORE, "other", "h73")      # the network kept h73: the node lost it

    def test_a_killed_tip_that_went_stale_may_be_synced_away_from_but_only_onto_the_final_chain(self):
        # Under continuous mining ~7% of blocks go stale (5.4): the block a node is killed on can be one of them.
        self.assertTrue(agcnet.check_restart_from_disk(9, self.BEFORE, "canon73", "canon73"))
        with self.assertRaisesRegex(agcnet.Fail, "changed across the restart"):
            agcnet.check_restart_from_disk(9, self.BEFORE, "third", "canon73")   # neither its own block nor the final chain's

    def test_the_network_must_have_mined_past_the_killed_node(self):
        agcnet.check_missed_blocks(9, self.BEFORE, {"height": 74})
        for h in (73, 70):
            with self.assertRaisesRegex(agcnet.Fail, "did not advance while node 9 was down"):
                agcnet.check_missed_blocks(9, self.BEFORE, {"height": h})

    def test_a_refused_background_block_fails_the_run(self):
        agcnet.check_no_rejections("x", {"rejected": 0, "submitted": 20})
        with self.assertRaisesRegex(agcnet.Fail, "1 of 20 submissions were not accepted"):
            agcnet.check_no_rejections("x", {"rejected": 1, "submitted": 20})


class Baseline(unittest.TestCase):
    def test_the_conflict_window_of_the_recorded_run(self):
        # docs/operations/private-testnet.md 5.4: 22 stale of 300 at a 1.983 s mean interval is a 151 ms window
        p, w = agcnet.conflict_window(22, 300, 1.983)
        self.assertAlmostEqual(p, 22 / 300)
        self.assertAlmostEqual(w, 0.1510, places=3)
        self.assertAlmostEqual(1 - agcnet.math.exp(-w / 1.983), p)      # the rate the window gives back

    def test_no_stale_block_and_all_stale_are_not_a_zero_window(self):
        self.assertIsNone(agcnet.conflict_window(0, 300, 2.0)[1])
        self.assertIsNone(agcnet.conflict_window(300, 300, 2.0)[1])

    TABLE = ("# | New Tip | Prev Tip | Depth | Timestamp\n"
             "1 | #10 (aa) | #9 (bb) | 2 added, 1 removed | 2026-09-28 10:00:01\n"
             "2 | #20 (cc) | #19 (dd) | 3 added, 2 removed | 2026-09-28 10:00:02\n"
             "some log line | with a bar\n")

    def test_reorg_rows_drop_the_running_number_so_two_snapshots_can_be_differenced(self):
        rows = agcnet.reorg_rows(self.TABLE)
        self.assertEqual(rows, ["#10 (aa) | #9 (bb) | 2 added, 1 removed | 2026-09-28 10:00:01",
                                "#20 (cc) | #19 (dd) | 3 added, 2 removed | 2026-09-28 10:00:02"])
        later = agcnet.reorg_rows(self.TABLE + "3 | #30 (ee) | #29 (ff) | 2 added, 1 removed | 2026-09-28 10:00:03\n")
        self.assertEqual(agcnet.new_reorg_rows(rows, later), ["#30 (ee) | #29 (ff) | 2 added, 1 removed | 2026-09-28 10:00:03"])
        self.assertEqual(agcnet.new_reorg_rows(rows, rows), [])          # a table that only held older rows: nothing new
        self.assertEqual(agcnet.new_reorg_rows([], rows), rows)
        self.assertIsNone(agcnet.new_reorg_rows(None, later))           # a node whose shell did not answer is unknown, not zero
        self.assertIsNone(agcnet.new_reorg_rows(rows, None))

    def test_a_shell_without_list_reorgs_is_unavailable_not_zero(self):
        # Story 2.13 deleted the command: the shell's "Unknown command" reply must not parse as an empty table.
        with self.assertRaises(agcnet.Fail):
            agcnet.reorg_rows("Unknown command 'list-reorgs'. Type 'help' for a list of commands.")

    def test_a_miner_error_or_a_short_run_is_not_a_baseline(self):
        ok = {"rejected": 0, "submitted": 300}
        self.assertEqual(agcnet.baseline_problems(ok, 0.0, [], 300), [])
        self.assertEqual(len(agcnet.baseline_problems(ok, 0.0, ["miner 3: get_block_template failed"], 300)), 1)
        self.assertEqual(len(agcnet.baseline_problems(ok, 0.0, [], 30)), 1)
        self.assertEqual(len(agcnet.baseline_problems(ok, 0.0, ["x"], 30)), 2)

    def test_a_refused_block_or_a_suspended_machine_is_not_a_baseline(self):
        ok = {"rejected": 0, "submitted": 300}
        self.assertEqual(agcnet.baseline_problems(ok, 0.4), [])
        self.assertEqual(len(agcnet.baseline_problems({"rejected": 2, "submitted": 300}, 0.0)), 1)
        self.assertEqual(len(agcnet.baseline_problems(ok, 18000.0)), 1)
        self.assertEqual(len(agcnet.baseline_problems(ok, -5.0)), 1)
        self.assertEqual(len(agcnet.baseline_problems({"rejected": 1, "submitted": 300}, 9.0)), 2)

    def test_the_latest_baseline_is_the_newest_file_written_since_the_network_came_up(self):
        saved = agcnet.RUN
        try:
            with tempfile.TemporaryDirectory() as d:
                agcnet.RUN = Path(d)
                (Path(d) / "results").mkdir()
                old = Path(d) / "results" / "orphan_baseline-20200101T000000.json"
                old.write_text("{}")
                os.utime(old, (1, 1))                       # older than testnet.json: another network's
                (Path(d) / "testnet.json").write_text("{}")
                net = FakeNet(10)
                net.results = Path(d) / "results"
                self.assertIsNone(agcnet.latest_baseline(net))
                new = net.results / "orphan_baseline-20260928T110954.json"
                new.write_text(json.dumps({"blocks_requested": 300, "seed": 44, "stale_rate": 0.0733, "stale_rate_95ci": [0.05, 0.11],
                                           "effective_interval_s": 1.98, "conflict_window_s": 0.151,
                                           "stale_accounting": {"accepted_by_a_node": 300, "stale": 22}}))
                got = agcnet.latest_baseline(net)
                self.assertEqual((got["file"], got["stale"], got["accepted"]), (new.name, 22, 300))
                bad = net.results / "orphan_baseline-20260928T120000.json"      # newer, but marked by the run itself
                bad.write_text(json.dumps({"not_a_baseline": ["the machine suspended"]}))
                self.assertEqual(agcnet.latest_baseline(net)["file"], new.name)
                renamed = net.results / "orphan_baseline-seed44-older.json"     # sorts last by name, but was written before `new`
                renamed.write_text(new.read_text())
                up = (Path(d) / "testnet.json").stat().st_mtime
                for f, dt in ((renamed, 1), (new, 2), (bad, 3)):
                    os.utime(f, (up + dt, up + dt))
                self.assertEqual(agcnet.latest_baseline(net)["file"], new.name)
                for i, junk in enumerate(("{\"stale_rate\": 0.07", "[]", json.dumps({"stale_rate": 0.1}))):     # truncated, foreign, keyless
                    f = net.results / f"orphan_baseline-junk{i}.json"
                    f.write_text(junk)
                    os.utime(f, (up + 10 + i, up + 10 + i))
                self.assertEqual(agcnet.latest_baseline(net)["file"], new.name)      # skipped, and no traceback
        finally:
            agcnet.RUN = saved


class Plumbing(unittest.TestCase):
    """Small things a run depends on: how the pane is read, how a result is written, when a run gives up."""

    # what a node's `list-connections` prints (columns: NodeId | PublicKey | Address | Direction | Age | Role | User Agent | Info)
    PK0 = "66abf53eb4e40589cb694993be00188f5c7132c97dee0457d4c4ea08d50fe204"
    PK1 = "2a5acf395f450edbfaf32805bcffc3806cbfeea842be2d1c01b95563667bb02b"
    SAMPLE = ("NodeId | Public Key | Address | Direction | Age | Role | User Agent | Info\n"
              f"cb8d710d270b09151dbd79a33b | {PK0} | /ip4/127.0.0.1/tcp/59060 | Inbound   | 3m 15s | tari/basenode/6.0.0 |      | height: 49, hnd: 3, ss: 2, rpc: 0\n"
              f"eddeeb9cf1dfcd70e3a80318e1 | {PK1} | /ip4/127.0.0.1/tcp/28240 | Outbound  | 3m 17s | tari/basenode/6.0.0 |      | height: 49, hnd: 3, ss: 2, rpc: 0\n"
              "abc0 | not-a-key | /ip4/127.0.0.1/tcp/1 | Outbound | 1s | x | | y\n"
              f"a line that only mentions a key | {PK1} | and is no connection row\n"
              "Total: 2\n")

    def test_connections_reads_the_peer_key_and_direction_of_every_row_of_a_real_table(self):
        net = FakeNet(2)
        net.index_of_pk = lambda pk: {self.PK0: 5, self.PK1: 0}.get(pk)
        saved = agcnet.node_cmds
        try:
            agcnet.node_cmds = lambda net_, i, cmds, timeout=30.0: self.SAMPLE
            rows = agcnet.connections(net, 0)
        finally:
            agcnet.node_cmds = saved
        self.assertEqual([(r["pk"], r["dir"], r["peer"]) for r in rows], [(self.PK0, "in", 5), (self.PK1, "out", 0)])

    def test_tmux_targets_are_exact_matches(self):
        net = FakeNet(12)
        net.session = "agc-testnet"
        self.assertEqual(agcnet.wtarget(net, "node1"), "=agc-testnet:=node1")      # `node1` must never mean `node10`

    def test_a_result_records_its_build_command_line_and_whether_it_met_the_floor_of_ten_nodes(self):
        for n, floor in ((10, True), (4, False)):
            with tempfile.TemporaryDirectory() as d:
                net = FakeNet(n)
                net.results = Path(d)
                net.cfg = {"build": {"agc_node_sha256": "ab"}}
                path = agcnet.save(net, "single_tip", {"tip_height": 5})
                got = json.loads(path.read_text())
                self.assertEqual((got["build"], got["tip_height"], got["acceptance_floor_met"]), ({"agc_node_sha256": "ab"}, 5, floor))
                self.assertIsInstance(got["argv"], list)
                self.assertEqual(got["harness_sha256"]["agcnet.py"], hashlib.sha256((HERE / "agcnet.py").read_bytes()).hexdigest())
                own = json.loads(agcnet.save(net, "report", {"build": "the command's own"}).read_text())
                self.assertEqual(own["build"], "the command's own")      # a key the command sets itself wins
            self.assertEqual(agcnet.floor_note(net) == "", floor)

    def test_two_results_in_one_second_do_not_overwrite_each_other(self):
        with tempfile.TemporaryDirectory() as d:
            net = FakeNet(10)
            net.results = Path(d)
            net.cfg = {}
            saved = agcnet.time.strftime
            try:
                agcnet.time.strftime = lambda fmt, *a: "20260928T120000"
                p1 = agcnet.save(net, "single_tip", {"n": 1})
                p2 = agcnet.save(net, "single_tip", {"n": 2})
            finally:
                agcnet.time.strftime = saved
            self.assertNotEqual(p1, p2)
            self.assertEqual((json.loads(p1.read_text())["n"], json.loads(p2.read_text())["n"]), (1, 2))

    def test_a_node_that_dies_mid_answer_is_down_not_a_crash(self):
        import http.client
        saved = agcnet.http_get
        try:
            for exc in (http.client.IncompleteRead(b""), http.client.BadStatusLine(""), ConnectionResetError()):
                def boom(url, timeout=5.0, exc=exc):
                    raise exc
                agcnet.http_get = boom
                net = FakeNet(1)
                net.nodes = [{"http": "http://127.0.0.1:1"}]
                self.assertIsNone(agcnet.tip(net, 0), repr(exc))
        finally:
            agcnet.http_get = saved

    def test_a_guarded_call_that_raises_with_no_message_still_reports_a_failure(self):
        def boom():
            raise RuntimeError()
        self.assertTrue(agcnet._guard(boom))
        self.assertIsNone(agcnet._guard(lambda: None))

    def test_mining_gives_up_at_the_deadline_when_a_miners_node_never_answers(self):
        class DeadMiner:
            def __init__(self, net, node):
                self.node = node
        saved = (agcnet.Miner, agcnet.tip)
        try:
            agcnet.Miner = DeadMiner
            agcnet.tip = lambda net, i: None
            errors = []
            t0 = agcnet.time.monotonic()
            recs = agcnet.run_mining(FakeNet(1), [0], 3, 1.0, seed=1, errors_out=errors, max_wall=0.5)
            took = agcnet.time.monotonic() - t0
        finally:
            agcnet.Miner, agcnet.tip = saved
        self.assertEqual(recs, [])
        self.assertLess(took, 5)
        self.assertTrue(any("gave up" in e for e in errors))


class CleanUp(unittest.TestCase):
    """A partition or restart run that ends early (a Fail, an error, a signal) undoes what it did: the bans are lifted, the killed
    node is restarted, and a second signal during that clean-up cannot cut it short."""

    def setUp(self):
        self.saved = {k: getattr(agcnet, k) for k in ("Net", "preflight", "_partition_heal", "_restart_node", "lift_bans",
                                                      "start_node", "tip", "shield_cleanup")}
        self.addCleanup(lambda: [setattr(agcnet, k, v) for k, v in self.saved.items()])
        self.calls = []
        net = FakeNet(10)
        net.miners = [0, 3, 5, 8]
        agcnet.Net = lambda: net
        agcnet.preflight = lambda n: None
        agcnet.lift_bans = lambda n: self.calls.append("lift_bans")
        agcnet.start_node = lambda n, i: self.calls.append(f"start_node {i}")
        agcnet.shield_cleanup = lambda: self.calls.append("shield")

    def partition(self, banned):
        def body(a, net, state):
            state["banned"] = banned
            raise KeyboardInterrupt
        agcnet._partition_heal = body
        with self.assertRaises(KeyboardInterrupt):
            agcnet.cmd_partition_heal(None)

    def test_a_partition_that_ends_while_cut_lifts_the_bans(self):
        self.partition(True)
        self.assertEqual(self.calls, ["shield", "lift_bans"])

    def test_a_partition_that_ends_after_the_heal_has_nothing_to_undo(self):
        self.partition(False)
        self.assertEqual(self.calls, [])

    def restart(self, down, answers):
        def body(a, net, victim, state):
            state["down"] = down
            raise agcnet.Fail("boom")
        agcnet._restart_node = body
        agcnet.tip = lambda net, i: {"height": 1} if answers else None
        with self.assertRaises(agcnet.Fail):
            agcnet.cmd_restart_node(argparse_ns(node=None))

    def test_a_restart_run_that_ends_while_the_node_is_down_restarts_it(self):
        self.restart(True, answers=False)
        self.assertEqual(self.calls, ["shield", "start_node 9"])

    def test_a_node_whose_kill_was_refused_is_not_restarted(self):
        self.restart(True, answers=True)
        self.assertEqual(self.calls, ["shield"])

    def test_a_restart_run_that_ends_with_the_node_up_has_nothing_to_undo(self):
        self.restart(False, answers=False)
        self.assertEqual(self.calls, [])

    def test_the_shield_ignores_a_second_signal(self):
        import signal
        sigs = (signal.SIGINT, signal.SIGTERM, signal.SIGHUP)
        before = {s: signal.getsignal(s) for s in sigs}
        try:
            self.saved["shield_cleanup"]()
            self.assertEqual({signal.getsignal(s) for s in sigs}, {signal.SIG_IGN})
        finally:
            for s, h in before.items():
                signal.signal(s, h)


def argparse_ns(**kw):
    import argparse
    return argparse.Namespace(**kw)


class UpGuard(unittest.TestCase):
    """up.sh deletes node*, proxy* and logs under its state directory: it must refuse one that is the repo (node/ is the Tari fork),
    a parent of it, the home directory or /, and a path with shell characters, before anything is touched. Run on a scratch copy of the
    scripts, with no binaries, so a guard that let a path through would stop at the binary check and still delete nothing."""

    def setUp(self):
        self.tmp = Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, self.tmp, ignore_errors=True)
        self.repo = self.tmp / "home" / "work" / "repo"
        (self.repo / "testnet" / "scripts").mkdir(parents=True)
        (self.repo / "toolchain").mkdir()
        for f in ("up.sh", "lib.sh"):
            shutil.copy(HERE / f, self.repo / "testnet" / "scripts" / f)
        shutil.copy(ROOT / "toolchain" / "pins.env", self.repo / "toolchain" / "pins.env")
        (self.repo / "node").mkdir()
        (self.repo / "node" / "sentinel").write_text("the Tari fork")

    def up(self, run):
        env = {**os.environ, "HOME": str(self.tmp / "home"), "AGC_TESTNET_RUN": str(run), "AGC_SLEEP_INHIBITED": "1",
               "AGC_NODE_BIN_DIR": str(self.tmp / "no-binaries"), "AGC_TESTNET_SESSION": "agc-testnet-unittest"}
        return subprocess.run(["bash", str(self.repo / "testnet" / "scripts" / "up.sh"), "--nodes", "10"], capture_output=True, text=True, env=env)

    def test_the_repo_its_parents_home_and_root_are_refused(self):
        for run in (self.repo, self.repo / ".", self.repo.parent, self.tmp / "home", self.tmp / "home" / "", Path("/"), self.repo / "testnet" / ".." / ".."):
            r = self.up(run)
            self.assertNotEqual(r.returncode, 0, run)
            self.assertIn("refusing to use", r.stderr, run)
            self.assertTrue((self.repo / "node" / "sentinel").exists(), run)

    def test_a_path_with_a_space_is_refused(self):
        r = self.up(self.tmp / "state dir")
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("shell character", r.stderr)

    def test_an_ordinary_state_directory_gets_past_the_guard(self):
        r = self.up(self.tmp / "state")
        self.assertNotEqual(r.returncode, 0)        # it stops at the missing binaries, after the guard
        self.assertNotIn("refusing to use", r.stderr)
        self.assertIn("missing", r.stderr)


# ---- Story 4.8 T2: the two-host plan, the tunnels, the clock offset ----------------------------------------------------------------------------
import hostplan  # noqa: E402
import link_shaper  # noqa: E402


def good_plan(**over):
    plan = {"profile": "HOME", "monerod_host": "main", "hosts": [
        {"name": "main", "lan": "192.0.2.24", "local": True, "base_port": 28100, "nodes": [0, 1, 2, 3, 4]},
        {"name": "server", "lan": "192.0.2.32", "ssh": "server", "repo": ".", "base_port": 28100, "nodes": [5, 6, 7, 8, 9]}]}
    plan.update(over)
    return plan


class HostPlan(unittest.TestCase):
    def test_a_good_plan_expands_to_the_port_plan(self):
        d = hostplan.derive(good_plan())
        self.assertEqual((d["nodes"], d["profile"], d["local_host"], d["monerod_host"]), (10, "HOME", "main", "main"))
        n5 = d["node"][5]
        self.assertEqual((n5["host"], n5["p2p"], n5["grpc"], n5["http_port"], n5["real_p2p"]), ("server", 28100 + 100 + 50, 28251, 28252, 28253))
        self.assertEqual(n5["public"], "/ip4/192.0.2.32/tcp/28250")           # the shaper's LAN address
        self.assertEqual(n5["listen"], "/ip4/127.0.0.1/tcp/28253")                # the real listener, loopback only
        self.assertEqual(d["hosts"][1]["run"], "./testnet/run")

    def test_the_profiles_of_the_plan_are_the_shapers(self):
        self.assertEqual(set(hostplan.PROFILE_NAMES), set(link_shaper.PROFILES))

    def test_faulty_plans_fail_by_name(self):
        def bad(mutate, text):
            p = good_plan()
            mutate(p)
            with self.assertRaisesRegex(hostplan.PlanError, text):
                hostplan.derive(p)
        bad(lambda p: p.update(profile="MOON"), "profile")
        bad(lambda p: p["hosts"][1]["nodes"].append(0), "node 0 is on two hosts")
        bad(lambda p: p["hosts"][1].update(nodes=[5, 6, 7, 9]), "no gap")                  # node 8 missing
        bad(lambda p: p["hosts"][1].pop("ssh"), "needs `ssh`")
        bad(lambda p: p["hosts"][1].update(local=True), "exactly one host must be `local`")
        bad(lambda p: p.update(monerod_host="server"), "not the local host")
        bad(lambda p: p.update(monerod_host="nowhere"), "not a host of the plan")
        bad(lambda p: p["hosts"][1].update(lan="192.0.2.999"), "IPv4")
        bad(lambda p: p["hosts"][1].update(repo="/home/a b/c"), "plain path")
        # two nodes on one port of one machine: with server on main's address and base 28050, its node 5 (28050+100+50) takes main's node 0 (28100+100)
        def clash(p):
            p["hosts"][1].update(lan="192.0.2.24", base_port=28050)
        bad(clash, "used twice")

    def test_cli_prints_json_and_names_a_fault(self):
        import io, contextlib
        with tempfile.TemporaryDirectory() as d:
            ok = Path(d) / "ok.json"; ok.write_text(json.dumps(good_plan()))
            bad = Path(d) / "bad.json"; bad.write_text(json.dumps(good_plan(profile="MOON")))
            out = io.StringIO()
            with contextlib.redirect_stdout(out):
                self.assertEqual(hostplan.main(["derive", str(ok)]), 0)
            self.assertEqual(json.loads(out.getvalue())["nodes"], 10)
            err = io.StringIO()
            with contextlib.redirect_stderr(err):
                self.assertEqual(hostplan.main(["derive", str(bad)]), 1)
            self.assertIn("profile", err.getvalue())


class Tunnels(unittest.TestCase):
    def test_tunnel_naming_and_ports_follow_the_node_number(self):
        d = hostplan.derive(good_plan())
        specs = hostplan.tunnel_specs(d, base=30100)
        self.assertEqual(len(specs), 10)                                           # five remote nodes, gRPC and HTTP each
        by = {s["name"]: s for s in specs}
        self.assertEqual((by["node5.grpc"]["local_port"], by["node5.http"]["local_port"]), (30110, 30111))
        self.assertEqual((by["node5.grpc"]["remote_port"], by["node5.http"]["remote_port"]), (28251, 28252))
        self.assertEqual(len({s["local_port"] for s in specs}), 10)               # never two tunnels on one local port
        self.assertNotIn("node0.grpc", by)                                          # a local node needs none
        argv = hostplan.tunnel_argv(d["hosts"][1], specs)
        self.assertEqual(argv[:2], ["ssh", "-N"])
        self.assertIn("ExitOnForwardFailure=yes", argv)
        self.assertIn("127.0.0.1:30110:127.0.0.1:28251", argv)
        self.assertEqual(argv[-1], "server")

    def make_net(self, d, ready=lambda port: True, procs=None):
        derived = hostplan.derive(good_plan())
        cfg = {"session": "s", "run_dir": d, "network": "localnet", "nodes": 10, "miners": [0], "monerod": {"rpc": "http://127.0.0.1:1"}, "xmr_addr": "x",
               "plan": derived, "node": [{"i": n["i"], "pk": f"{n['i']:064x}", "http": f"http://127.0.0.1:{n['http_port']}", "grpc": n["grpc"], "dir": "x"} for n in derived["node"]]}
        run = Path(d) / "run"
        (run).mkdir()
        (run / "testnet.json").write_text(json.dumps(cfg))
        procs = procs if procs is not None else []

        class P:
            returncode = None
            def poll(self):
                return self.returncode
            def terminate(self):
                self.returncode = -15
            def wait(self, timeout=None):
                return self.returncode
            def kill(self):
                self.returncode = -9

        def spawn(argv):
            p = P()
            p.argv = argv
            procs.append(p)
            return p
        with mock.patch.object(agcnet, "RUN", run), mock.patch.dict(os.environ, {"AGC_NO_TUNNELS": "1"}):
            net = agcnet.Net()
        net.open_tunnels(spawn=spawn, ready=ready, timeout=1.0)
        return net, procs

    def test_a_remote_node_is_read_through_its_tunnel_ports(self):
        with tempfile.TemporaryDirectory() as d:
            net, procs = self.make_net(d)
            self.assertEqual(len(procs), 1)                                          # one ssh for the one remote host
            self.assertEqual(net.nodes[5]["http"], f"http://127.0.0.1:{hostplan.tunnel_port(5, 'http')}")
            self.assertEqual(net.nodes[5]["grpc"], hostplan.tunnel_port(5, "grpc"))
            self.assertEqual(net.nodes[0]["grpc"], 28201)                            # a local node is untouched
            self.assertEqual((net.host_of(5), net.is_remote(5), net.is_remote(0)), ("server", True, False))
            net.require_tunnel(5)                                                    # PASS: the tunnel is up
            net.require_tunnel(0)
            net.close_tunnels()

    def test_a_dropped_tunnel_fails_the_read_by_name(self):
        with tempfile.TemporaryDirectory() as d:
            net, procs = self.make_net(d)
            procs[0].returncode = 255                                                # ssh died
            with self.assertRaisesRegex(agcnet.Fail, "tunnel to host server dropped"):
                net.require_tunnel(5)
            with self.assertRaisesRegex(agcnet.Fail, "tunnel to host server dropped"):
                agcnet.tip(net, 7)                                                   # the real reader fails, it does not answer "node down"
            net.require_tunnel(2)                                                    # a LOCAL node's read is not affected by it

    def test_a_tunnel_that_never_opens_fails_by_name(self):
        with tempfile.TemporaryDirectory() as d:
            with self.assertRaisesRegex(agcnet.Fail, "did not open within"):
                self.make_net(d, ready=lambda port: False)


class ClockOffset(unittest.TestCase):
    def test_cristian_arithmetic(self):
        # remote clock 5.000 s ahead; symmetric 10 ms round trips: offset 5.000, bound 5 ms
        samples = [(100.0 + k, 100.0 + k + 0.005 + 5.0, 100.0 + k + 0.010) for k in range(20)]
        r = hostplan.cristian(samples)
        self.assertAlmostEqual(r["offset_s"], 5.0, places=6)
        self.assertAlmostEqual(r["bound_s"], 0.005, places=6)
        self.assertEqual((r["samples"], r["kept"]), (20, 5))

    def test_the_tightest_round_trips_win_and_the_bound_covers_their_spread(self):
        good = [(10.0 + k, 10.0 + k + 0.001 + 2.0, 10.0 + k + 0.002) for k in range(5)]        # 2 ms round trips, offset 2.000
        junk = [(50.0, 50.0 + 0.200 + 9.0, 50.4)] * 15                                           # 400 ms round trips, offset 9.0: must be ignored
        r = hostplan.cristian(good + junk)
        self.assertAlmostEqual(r["offset_s"], 2.0, places=6)
        self.assertLess(r["bound_s"], 0.002)

    def test_a_sample_that_ends_before_it_starts_is_refused(self):
        with self.assertRaises(ValueError):
            hostplan.cristian([(5.0, 5.0, 4.0)])
        with self.assertRaises(ValueError):
            hostplan.cristian([])

    def test_a_figure_below_twice_the_bound_is_printed_as_at_most_the_bound(self):
        self.assertEqual(hostplan.cross_host_figure(0.004, 0.003), {"text": "<= 6.00 ms", "reportable": False})      # FAIL case: 4 ms < 2 x 3 ms
        self.assertEqual(hostplan.cross_host_figure(0.020, 0.003), {"text": "20.00 ms", "reportable": True})          # PASS case

    def test_the_probe_runs_ssh_n_times_and_names_a_failure(self):
        clock = iter([k * 0.01 for k in range(100)])
        calls = []

        def run(argv, **kw):
            calls.append(argv)
            return subprocess.CompletedProcess(argv, 0, stdout="1000.5\n", stderr="")
        r = agcnet.clock_offset("server", 4, run=run, now=lambda: next(clock), sock=Path("/x/co.sock"))
        # DW-1033: one warm-up that opens the master, 4 samples on it, one `-O exit` that closes it; every ssh names the SAME socket
        self.assertEqual(len(calls), 6)
        self.assertEqual(calls[0][-2:], ["server", "true"])
        self.assertEqual(calls[1][-2:], ["server", "date +%s.%N"])
        for c in calls[:5]:
            for opt in ("ControlMaster=auto", "ControlPath=/x/co.sock", "ControlPersist=60", "BatchMode=yes"):
                self.assertIn(opt, c)
        self.assertEqual(calls[5][-3:], ["-O", "exit", "server"])
        self.assertIn("ControlPath=/x/co.sock", calls[5])
        self.assertEqual(r["samples"], 4)
        self.assertEqual(agcnet.control_ssh_options(Path("/s"))[-4:], ["-o", "ControlPath=/s", "-o", "ControlPersist=60"])
        with self.assertRaisesRegex(agcnet.Fail, "clock offset: `ssh server (true|date)` failed"):
            agcnet.clock_offset("server", 2, sock=Path("/x/co.sock"), run=lambda argv, **kw: subprocess.CompletedProcess(argv, 255, stdout="", stderr="no route"))
        with self.assertRaisesRegex(agcnet.Fail, "answered"):
            agcnet.clock_offset("server", 2, sock=Path("/x/co.sock"), run=lambda argv, **kw: subprocess.CompletedProcess(argv, 0, stdout="garbage", stderr=""))


if __name__ == "__main__":
    unittest.main()
