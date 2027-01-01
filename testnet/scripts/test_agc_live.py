#!/usr/bin/env python3
"""Unit tests for the verdict logic in agc_live.py (no network needed):  python3 -m unittest testnet/scripts/test_agc_live.py

The live test (Story 2.6h) needs ten nodes. What can be checked without them is that its assertions are not no-ops: each check is
run on a fake network with a case that must pass and a case that must FAIL.
"""
import math
import re
import shutil
import sys
import threading
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import agc_live as L  # noqa: E402

# Story 16.31: a leg's `@ends_on_liveness` marks logs and runs the six checks against a live network. These tests run each leg's own logic on fakes, so the
# live half is replaced here; test_liveness.py tests the checks on fake readers, and its guard test shows every CLI leg carries the decorator.
L.mark_logs = lambda net: None
L.end_leg = lambda *a, **k: {}


class FakeNet:
    def __init__(self, n=4):
        self.n = n
        self.nodes = [{"http": f"http://127.0.0.1:{9000 + i}", "grpc": 9100 + i, "i": i, "pk": f"{i:064x}", "window": f"node{i}"} for i in range(n)]
        self.monerod = "http://127.0.0.1:9999"
        self.xmr_addr = "addr"
        self.session = "x"

    def half(self, which):
        h = self.n // 2
        return list(range(h)) if which == "a" else list(range(h, self.n))


def tip(h, hash_, health="healthy"):
    return {"height": h, "hash": hash_, "health": health}


class SingleTip(unittest.TestCase):
    def test_agreement_passes_and_a_split_fails(self):
        net = FakeNet()
        with mock.patch.object(L, "agc_tips", return_value={i: tip(5, "aa") for i in range(4)}):
            ok, _, _ = L.wait_single_tip(net, timeout=0.5, stable=0.0)
            self.assertTrue(ok)
        with mock.patch.object(L, "agc_tips", return_value={0: tip(5, "aa"), 1: tip(5, "bb"), 2: tip(5, "aa"), 3: tip(5, "aa")}):
            ok, _, _ = L.wait_single_tip(net, timeout=0.5, stable=0.0)
            self.assertFalse(ok, "one node on another tip is not agreement")

    def test_a_node_that_does_not_answer_is_not_agreement(self):
        net = FakeNet()
        with mock.patch.object(L, "agc_tips", return_value={0: tip(5, "aa"), 1: None, 2: tip(5, "aa"), 3: tip(5, "aa")}):
            self.assertFalse(L.wait_single_tip(net, timeout=0.5, stable=0.0)[0])

    def test_want_pins_the_hash(self):
        net = FakeNet()
        with mock.patch.object(L, "agc_tips", return_value={i: tip(5, "aa") for i in range(4)}):
            self.assertTrue(L.wait_single_tip(net, timeout=0.5, stable=0.0, want="aa")[0])
            self.assertFalse(L.wait_single_tip(net, timeout=0.5, stable=0.0, want="bb")[0], "agreement on the WRONG tip is a failure")

    def test_health_other_than_healthy_fails(self):
        net = FakeNet()
        with mock.patch.object(L, "agc_tips", return_value={i: tip(5, "aa") for i in range(4)}):
            L.require_healthy(net)
        with mock.patch.object(L, "agc_tips", return_value={0: tip(5, "aa"), 1: tip(5, "aa", "stuck: x"), 2: tip(5, "aa"), 3: tip(5, "aa")}):
            with self.assertRaises(L.Fail):
                L.require_healthy(net)


class SettledHealth(unittest.TestCase):
    """Story 2.15 (DW-305): only a queued Health refusal is re-polled."""

    QUEUED = "unavailable: a Health request is already queued behind a long command"

    def run_with(self, readings, timeout=5.0):
        seq = list(readings)
        calls = []

        def fake(net, i):
            calls.append(i)
            return seq.pop(0) if len(seq) > 1 else seq[0]

        with mock.patch.object(L, "agc_tip", side_effect=fake), mock.patch.object(L.time, "sleep", lambda s: None):
            return L.settled_health(FakeNet(), 0, timeout=timeout), calls

    def test_queued_then_healthy_re_polls(self):
        got, calls = self.run_with([tip(5, "a", self.QUEUED), tip(5, "a", "unavailable: no answer to Health within 5s"), tip(5, "a")])
        self.assertEqual(got["health"], "healthy")
        self.assertEqual(len(calls), 3)

    def test_stuck_and_poisoned_return_at_once(self):
        for h in ("stuck: report", "poisoned: why"):
            got, calls = self.run_with([tip(5, "a", h), tip(5, "a")])
            self.assertEqual(got["health"], h)
            self.assertEqual(len(calls), 1, h)

    def test_a_queued_reading_that_never_clears_returns_the_last_reading(self):
        got, calls = self.run_with([tip(5, "a", self.QUEUED)], timeout=0.05)
        self.assertEqual(got["health"], self.QUEUED)

    def test_a_down_node_returns_none_at_once(self):
        got, calls = self.run_with([None])
        self.assertIsNone(got)
        self.assertEqual(len(calls), 1)


class RequireHealthySettles(unittest.TestCase):
    """Story 2.15 (DW-305): `require_healthy` re-polls a queued Health refusal and still fails on every other non-healthy reading."""

    def test_a_queued_refusal_that_clears_passes(self):
        net = FakeNet()
        first = {i: tip(5, "aa") for i in range(4)} | {2: tip(5, "aa", SettledHealth.QUEUED)}
        with mock.patch.object(L, "agc_tips", return_value=first), mock.patch.object(L, "agc_tip", return_value=tip(5, "aa")), \
                mock.patch.object(L.time, "sleep", lambda s: None):
            L.require_healthy(net)

    def test_any_other_unavailable_reading_still_fails(self):
        net = FakeNet()
        first = {i: tip(5, "aa") for i in range(4)} | {2: tip(5, "aa", "unavailable: the chain-model thread is gone")}
        with mock.patch.object(L, "agc_tips", return_value=first), mock.patch.object(L, "agc_tip", return_value=first[2]), \
                mock.patch.object(L.time, "sleep", lambda s: None):
            with self.assertRaises(L.Fail):
                L.require_healthy(net)


class LegacyTipsNeverMove(unittest.TestCase):
    def test_genesis_only_passes_and_an_advanced_legacy_tip_fails(self):
        net = FakeNet(3)
        with mock.patch.object(L, "legacy_heights", return_value={0: 0, 1: 0, 2: 0}):
            self.assertEqual(L.require_legacy_unmoved(net), {0: 0, 1: 0, 2: 0})
            self.assertEqual(L.legacy_verdict({0: 0, 1: 0}), "legacy tips at the Tari genesis")
        with mock.patch.object(L, "legacy_heights", return_value={0: 0, 1: 3, 2: 0}):
            with self.assertRaises(L.Fail):
                L.require_legacy_unmoved(net)

    def test_an_absent_legacy_route_passes_and_says_so(self):
        net = FakeNet(3)
        with mock.patch.object(L, "legacy_heights", return_value={0: None, 1: None, 2: None}):
            self.assertEqual(L.require_legacy_unmoved(net), {0: None, 1: None, 2: None})
        self.assertEqual(L.legacy_verdict({0: None, 1: None}), "legacy surface absent")

    def test_the_real_reader_maps_both_worlds(self):
        # unmocked legacy_heights against a local server: one node answers the Tari genesis, one has no such route (404), one is refused.
        import http.server, json, threading

        class H(http.server.BaseHTTPRequestHandler):
            def do_GET(self):
                if self.path == "/get_tip_info":
                    b = json.dumps({"metadata": {"best_block_height": 0}}).encode()
                    self.send_response(200)
                    self.end_headers()
                    self.wfile.write(b)
                else:
                    self.send_response(404)
                    self.end_headers()

            def log_message(self, *a):
                pass
        srv = http.server.HTTPServer(("127.0.0.1", 0), H)
        threading.Thread(target=srv.serve_forever, daemon=True).start()
        try:
            net = FakeNet(3)
            net.nodes[0]["http"] = f"http://127.0.0.1:{srv.server_port}"
            net.nodes[1]["http"] = f"http://127.0.0.1:{srv.server_port}/nope"      # /nope/get_tip_info: 404
            net.nodes[2]["http"] = "http://127.0.0.1:1"                            # refused
            self.assertEqual(L.legacy_heights(net), {0: 0, 1: None, 2: None})
        finally:
            srv.shutdown()
            srv.server_close()

    def test_an_answer_that_is_neither_a_height_nor_absent_fails_by_name(self):
        # a 500, and a 200 without a height: an unreadable control is not a passing one (absent means 404 or refused, nothing else).
        import http.server, threading

        class H(http.server.BaseHTTPRequestHandler):
            def do_GET(self):
                if self.path.startswith("/err/"):
                    self.send_response(500)
                    self.end_headers()
                else:
                    self.send_response(200)
                    self.end_headers()
                    self.wfile.write(b'{"metadata": {}}')

            def log_message(self, *a):
                pass
        srv = http.server.HTTPServer(("127.0.0.1", 0), H)
        threading.Thread(target=srv.serve_forever, daemon=True).start()
        try:
            for path, why in (("/err", "HTTP 500"), ("/reshaped", "without a height")):
                net = FakeNet(1)
                net.nodes[0]["http"] = f"http://127.0.0.1:{srv.server_port}{path}"
                with self.assertRaisesRegex(L.Fail, why):
                    L.legacy_heights(net)
        finally:
            srv.shutdown()
            srv.server_close()

    def test_a_timeout_a_reset_or_a_dropped_answer_is_not_absent(self):
        # only a refused connection is absence on the socket branch: a node that accepts and then hangs, resets or drops is unreadable.
        import http.client, urllib.error
        for exc, why in ((TimeoutError("timed out"), "unreadable"),
                         (urllib.error.URLError(ConnectionResetError("reset")), "unreadable"),
                         (urllib.error.URLError(TimeoutError("timed out")), "unreadable"),
                         (http.client.RemoteDisconnected("closed"), "unreadable"),          # also a ConnectionResetError
                         (http.client.IncompleteRead(b"{"), "no readable answer"),
                         (ValueError("not JSON"), "no readable answer")):
            with mock.patch.object(L.A, "http_get", side_effect=exc):
                with self.assertRaisesRegex(L.Fail, why):
                    L.legacy_heights(FakeNet(1))
        with mock.patch.object(L.A, "http_get", side_effect=urllib.error.URLError(ConnectionRefusedError("refused"))):
            self.assertEqual(L.legacy_heights(FakeNet(1)), {0: None})

    def test_a_mixed_answer_names_the_nodes_on_each_side(self):
        self.assertEqual(L.legacy_verdict({0: 0, 1: None, 2: 0}),
                         "legacy tips at the Tari genesis on nodes [0, 2]; legacy surface absent on nodes [1]")


class Agreement(unittest.TestCase):
    def test_every_height_equal_passes_and_one_unequal_height_fails(self):
        net = FakeNet(3)
        tips = {i: tip(2, "cc") for i in range(3)}
        with mock.patch.object(L, "agc_tips", return_value=tips), mock.patch.object(L, "hash_at", side_effect=lambda n, i, h: f"h{h}"):
            self.assertEqual(L.agreement_at_every_height(net)["headers_compared"], 9)
        with mock.patch.object(L, "agc_tips", return_value=tips), \
                mock.patch.object(L, "hash_at", side_effect=lambda n, i, h: "zz" if (i, h) == (1, 1) else f"h{h}"):
            with self.assertRaises(L.Fail):
                L.agreement_at_every_height(net)

    def test_different_heights_fail(self):
        net = FakeNet(2)
        with mock.patch.object(L, "agc_tips", return_value={0: tip(2, "a"), 1: tip(3, "b")}):
            with self.assertRaises(L.Fail):
                L.agreement_at_every_height(net)


class MinerOutput(unittest.TestCase):
    def test_still_in_chain_finds_a_losing_block_only_at_its_own_height(self):
        rows = [{"height": 5, "hash": "a5"}, {"height": 6, "hash": "a6"}]
        self.assertEqual(L.still_in_chain(rows, {5: "b5", 6: "b6"}.get), [])     # must pass: every losing block is gone
        self.assertEqual(L.still_in_chain(rows, {5: "a5", 6: "b6"}.get), ["a5"])  # must FAIL the run: one survived
        self.assertEqual(L.still_in_chain(rows, {5: "a6", 6: "b6"}.get), [])     # a hash at ANOTHER height is not that block

    def test_monero_summary_counts_acceptances(self):
        rows = [{"monerod": "accepted"}, {"monerod": "refused: x"}, {"monerod": "accepted"}]
        self.assertEqual(L.monero_summary(rows), {"accepted": 2, "other": 1})

    def test_a_missing_miner_binary_is_a_named_failure(self):
        with mock.patch.object(L, "MINER", Path("/nonexistent/agc_miner")):
            with self.assertRaises(L.Fail):
                L.mine(FakeNet(), 0, 1)


class MineRaceRetry(unittest.TestCase):
    """Story 16.12 (DW-277 (1)): `mine()` retries a lost race, boundedly, and nothing else."""

    @staticmethod
    def run_result(code, rows=0, err=""):
        out = "".join('{"height": %d, "hash": "h%d", "monerod": "accepted"}\n' % (i + 1, i + 1) for i in range(rows))
        return mock.Mock(returncode=code, stdout=out, stderr=err)

    def mine_with(self, results, blocks=3, check=True):
        L.MINE_RETRIES.clear()
        asked = []

        def fake(cmd, **kw):
            asked.append(cmd[cmd.index("--blocks") + 1])
            return results.pop(0)

        with mock.patch.object(L, "MINER", Path(__file__)), mock.patch.object(L.subprocess, "run", side_effect=fake), \
             mock.patch.object(L.time, "sleep"):
            try:
                return L.mine(FakeNet(), 0, blocks, check=check), asked, None
            except L.Fail as e:
                return None, asked, e

    def test_one_race_then_success_returns_all_rows_and_records_one_retry(self):
        race = self.run_result(1, rows=1, err="error: a block at height 2 cannot follow the tip at 2")
        rows, asked, err = self.mine_with([race, self.run_result(0, rows=2)])
        self.assertIsNone(err)
        self.assertEqual(len(rows), 3)
        self.assertEqual(asked, ["3", "2"], "the retry asks only for the blocks still owed")
        self.assertEqual(len(L.MINE_RETRIES), 1)

    def test_four_races_fail_by_name(self):
        race = lambda: self.run_result(1, rows=0, err="a block at height 1 cannot follow the tip at 1")
        rows, asked, err = self.mine_with([race(), race(), race(), race()], blocks=1)
        self.assertIsNone(rows)
        self.assertIn("cannot follow the tip", str(err))
        self.assertEqual(len(asked), 4, "one run and three retries")
        self.assertEqual(len(L.MINE_RETRIES), 3)

    def test_another_error_is_not_retried(self):
        rows, asked, err = self.mine_with([self.run_result(1, rows=0, err="monerod refused the block")], blocks=1)
        self.assertIsNone(rows)
        self.assertEqual(len(asked), 1)
        self.assertEqual(len(L.MINE_RETRIES), 0)

    def test_check_false_is_never_retried(self):
        race = self.run_result(1, rows=1, err="a block at height 2 cannot follow the tip at 2")
        rows, asked, err = self.mine_with([race], blocks=3, check=False)
        self.assertIsNone(err)
        self.assertEqual((len(rows), len(asked)), (1, 1))


class MonerodAndMiner(unittest.TestCase):
    def test_every_sequential_block_must_be_accepted_by_monerod(self):
        L.require_monerod_accepted_all([{"height": 1, "monerod": "accepted"}, {"height": 2, "monerod": "accepted"}], "x")
        with self.assertRaises(L.Fail):
            L.require_monerod_accepted_all([{"height": 1, "monerod": "accepted"}, {"height": 2, "monerod": "error: orphan"}], "x")

    def test_a_hung_miner_fails_by_name(self):
        net = FakeNet()
        with mock.patch.object(L, "MINER", Path(__file__)), \
             mock.patch.object(L.subprocess, "run", side_effect=L.subprocess.TimeoutExpired("agc_miner", 1)):
            with self.assertRaises(L.Fail) as cm:
                L.mine(net, 0, 1)
            self.assertIn("did not finish", str(cm.exception))

class FoundationAgreement(unittest.TestCase):
    def read(self, digest="d" * 64, h=10):
        return {"balance": "1", "signers": ["aa"], "threshold": 1, "paid": 0, "cumulative_issuance": "3", "has_tip": True, "tip_height": h, "digest": digest}

    def test_equal_digests_at_the_height_pass(self):
        net = FakeNet(10)
        with mock.patch.object(L, "foundation", return_value=self.read()):
            self.assertEqual(L.require_foundation_agreement(net, 10)["tip_height"], 10)

    def fails(self, net, reads, want, height=10):
        with mock.patch.object(L, "foundation", side_effect=lambda n, i: reads[i]):
            with self.assertRaises(L.Fail) as cm:
                L.require_foundation_agreement(net, height)
        self.assertIn(want, str(cm.exception))

    def test_one_odd_digest_fails(self):
        self.fails(FakeNet(4), {0: self.read(), 1: self.read("e" * 64), 2: self.read(), 3: self.read()}, "differ")

    def test_a_wrong_height_fails(self):
        self.fails(FakeNet(2), {0: self.read(h=9), 1: self.read(h=9)}, "not at height 10")

    def test_no_tip_fails_even_at_height_zero(self):
        r = self.read(h=0)
        r["has_tip"] = False
        self.fails(FakeNet(2), {0: r, 1: r}, "without a tip", height=0)

    def test_a_silent_node_fails(self):
        self.fails(FakeNet(4), {0: self.read(), 1: None, 2: self.read(), 3: self.read()}, "[1]")

    def test_a_malformed_body_fails_not_a_key_error(self):
        self.fails(FakeNet(2), {0: {"balance": "1"}, 1: {}}, "not at height")
        r = self.read()
        del r["digest"]
        self.fails(FakeNet(2), {0: r, 1: r}, "without a digest")

    def test_a_body_that_is_not_an_object_fails_not_an_attribute_error(self):
        self.fails(FakeNet(2), {0: self.read(), 1: ["not", "an", "object"]}, "not a JSON object")

    def test_a_boolean_height_is_not_height_one(self):
        r = self.read(h=1)
        r["tip_height"] = True
        self.fails(FakeNet(2), {0: r, 1: r}, "not at height 1", height=1)

    def test_the_real_helper_reads_the_route_and_a_refusal_is_none(self):
        # The unmocked `foundation()` against a local server: the path it asks for, the body it returns, and a 503 (pre-genesis),
        # a 404 (legacy node) and a 200 whose body is not JSON, each read as "did not answer".
        import http.server, json, threading
        body = self.read()
        asked = []
        # (status, body) per request, in order.
        script = [(200, json.dumps(body).encode()), (503, b"{}"), (404, b"{}"), (200, b"not json")]

        class H(http.server.BaseHTTPRequestHandler):
            def do_GET(self):
                asked.append(self.path)
                code, out = script[len(asked) - 1] if self.path == "/get_agc_foundation" else (500, b"{}")
                self.send_response(code)
                self.end_headers()
                self.wfile.write(out)

            def log_message(self, *a):
                pass

        srv = http.server.HTTPServer(("127.0.0.1", 0), H)
        threading.Thread(target=srv.serve_forever, daemon=True).start()
        try:
            net = FakeNet(1)
            net.nodes[0]["http"] = f"http://127.0.0.1:{srv.server_port}"
            self.assertEqual(L.foundation(net, 0), body)
            for _ in script[1:]:
                self.assertIsNone(L.foundation(net, 0))
            self.assertEqual(asked, ["/get_agc_foundation"] * len(script))
        finally:
            srv.shutdown()

    def test_an_empty_node_list_fails(self):
        with self.assertRaises(L.Fail) as cm:
            L.require_foundation_agreement(FakeNet(2), 10, nodes=[])
        self.assertIn("no nodes to compare", str(cm.exception))


class PaymentChecks(unittest.TestCase):
    """Story 3.3d: each assertion of `payment` is run on a case that must pass and a case that must FAIL, so none is a no-op."""

    def test_the_wallet_is_funded_far_enough_to_owe_something(self):
        # coinbase matured (+2) AND the next block opens a later epoch than the last funded block's
        self.assertEqual(L.filler_target(5), 9)       # next block is 10, epoch 1; block 5 is epoch 0
        self.assertEqual(L.filler_target(9), 11)      # next would be 10 (epoch 1) but the coinbase of 9 is not matured until 11
        self.assertEqual(L.filler_target(10), 19)     # block 10 is epoch 1: the next epoch opens at 20
        self.assertEqual(L.filler_target(12), 19)
        for last in range(1, 60):
            t = L.filler_target(last)
            self.assertGreaterEqual(t, last + L.MATURITY)
            self.assertGreater((t + 1) // L.EPOCH_LEN, last // L.EPOCH_LEN, "the payment's epoch is after the coinbase's: owed > 0")

    def test_the_counter_must_move_by_exactly_owed_on_every_node(self):
        L.require_counters_moved({0: 5, 1: 5}, {0: 105, 1: 105}, 100, "x")
        for after, why in (({0: 105, 1: 5}, "one node did not move"), ({0: 105, 1: 106}, "one node moved by too much"),
                           ({0: 104, 1: 104}, "short of owed"), ({0: 105}, "a node was not read")):
            with self.assertRaises(L.Fail, msg=why):
                L.require_counters_moved({0: 5, 1: 5}, after, 100, "x")
        with self.assertRaises(L.Fail):
            L.require_counters_moved({}, {}, 100, "x")

    def test_every_node_must_report_the_nullifier_spent_in_the_same_block_by_the_right_payment(self):
        ok = {"state": "included", "included_height": 12, "tip_height": 12, "spent_by": "this"}
        L.require_included_everywhere({0: ok, 1: dict(ok, tip_height=14)}, 12, "this", 2)
        for bad, why in ((dict(ok, state="pending"), "still pending"), (dict(ok, included_height=13), "another height"),
                         (dict(ok, tip_height=11), "a tip below the block"), (dict(ok, spent_by="other"), "spent by another payment"),
                         (dict(ok, spent_by="unknown"), "the node does not know")):
            with self.assertRaises(L.Fail, msg=why):
                L.require_included_everywhere({0: ok, 1: bad}, 12, "this", 2)
        with self.assertRaises(L.Fail, msg="a missing node"):
            L.require_included_everywhere({0: ok}, 12, "this", 2)

    def test_the_route_scan_must_show_every_node_exactly_the_kept_block_mirrors_notes(self):
        held = [{"leaf_index": 0, "amount": 8796000000000, "commitment": "aa"}, {"leaf_index": 1, "amount": 8796000000000, "commitment": "bb"}]
        scan = {"notes": [dict(n) for n in held], "found": 2, "encrypted_outputs_skipped": False, "rolled_back_to": None}
        L.require_route_scan_agrees({0: scan, 1: dict(scan)}, held)
        for bad, why in ((dict(scan, notes=held[:1], found=1), "a note missing"),
                         (dict(scan, notes=[dict(held[0], amount=1), held[1]]), "a different amount"),
                         (dict(scan, notes=[dict(held[0], commitment="cc"), held[1]]), "a different commitment"),
                         (dict(scan, notes=[dict(held[0], leaf_index=5), held[1]]), "a different leaf"),
                         (dict(scan, found=3), "the report disagrees with the store"),
                         (dict(scan, encrypted_outputs_skipped=True), "it skipped the encrypted outputs"),
                         (dict(scan, rolled_back_to=3), "a rollback on a settled chain")):
            with self.assertRaises(L.Fail, msg=why):
                L.require_route_scan_agrees({0: scan, 1: bad}, held)

    def test_find_my_payment_must_show_exactly_one_note_of_the_right_amount_at_one_leaf_on_every_node(self):
        note = {"leaf_index": 7, "amount": 100, "commitment": "cc"}
        scan = {"notes": [note], "encrypted_outputs_skipped": False, "dropped": 0, "decrypt_attempts": 1, "outputs_seen": 4}
        L.require_found_payment({0: scan, 1: dict(scan)}, "cc", 100, "x")
        for bad, why in ((dict(scan, notes=[]), "not found"),
                         (dict(scan, notes=[dict(note, amount=99)]), "a different amount"),
                         (dict(scan, notes=[note, dict(note, leaf_index=8)]), "found twice"),
                         (dict(scan, notes=[note, dict(note, commitment="dd")]), "an extra note"),
                         (dict(scan, encrypted_outputs_skipped=True), "the encrypted passes were skipped"),
                         (dict(scan, decrypt_attempts=0), "pass 2 never ran"),
                         (dict(scan, notes=[dict(note, leaf_index=9)]), "another leaf")):
            with self.assertRaises(L.Fail, msg=why):
                L.require_found_payment({0: scan, 1: bad}, "cc", 100, "x")
        L.require_found_payment({0: dict(scan, notes=[dict(note, leaf_index=1, commitment="aa"), note])}, "cc", 100, "x", extra_notes=1)

    def test_a_double_spend_must_be_refused_with_the_nodes_reason_verbatim(self):
        L.require_refused_verbatim({"result": "rejected", "reason": L.LOSER_REASON}, L.LOSER_REASON, "x")
        for got, why in (({"result": "accepted"}, "accepted"), ({"result": "unreachable", "detail": "down"}, "not a verdict"),
                         ({"result": "rejected", "reason": "NullifierAlreadySpent (block 12)"}, "reason embellished"),
                         ({"result": "rejected", "reason": ""}, "no reason")):
            with self.assertRaises(L.Fail, msg=why):
                L.require_refused_verbatim(got, L.LOSER_REASON, "x")

    def test_the_payment_that_lost_is_never_included(self):
        L.require_confirmation({"confirmation": "superseded", "spent_nullifiers": 1, "file_exists": False}, "superseded", 1, False, "x")
        # DW-271 as the bug had it: the loser reported `included`
        with self.assertRaises(L.Fail):
            L.require_confirmation({"confirmation": "included", "spent_nullifiers": 1, "file_exists": False}, "superseded", 1, False, "x")
        with self.assertRaises(L.Fail, msg="two spends recorded for one note"):
            L.require_confirmation({"confirmation": "superseded", "spent_nullifiers": 2, "file_exists": False}, "superseded", 1, False, "x")
        with self.assertRaises(L.Fail, msg="the loser's file kept"):
            L.require_confirmation({"confirmation": "superseded", "spent_nullifiers": 1, "file_exists": True}, "superseded", 1, False, "x")

    def test_kept_blocks_and_grpc_addresses_come_from_the_recorded_network(self):
        net = FakeNet(2)
        net.nodes[1]["dir"] = "/run/node1"
        self.assertEqual(L.grpc_of(net, 1), "127.0.0.1:9101")
        self.assertEqual(str(L.kept_blocks_of(net, 1)), "/run/node1/localnet/data/base_node/agc_blocks")


class Mechanism4Checks(unittest.TestCase):
    """Story 8.7: the model the live run is judged against, and the assertions that must not be no-ops."""

    @classmethod
    def setUpClass(cls):
        cls.perm = L.load_permutation()
        cls.table = L.foundation_table(cls.perm, 130)

    def test_the_model_reproduces_what_ten_live_nodes_served(self):
        # measured on the private network: genesis (epoch 0) and epoch 1
        self.assertEqual((self.table[0].balance, self.table[0].issuance), (2_985_000_000_000_000, 3_000_000_000_000_000))
        self.assertEqual(self.table[1].balance, 2_970_075_000_000_000)
        self.assertEqual(self.table[0].each, 50_000_000_000)

    def test_the_mint_falls_on_each_year_boundary_only(self):
        for e in range(1, 60):
            jump = self.table[e].issuance - self.table[e - 1].issuance
            self.assertEqual(jump, L.FOUNDATION_MINT if e % 12 == 0 else 0, e)

    def test_every_group_is_exactly_300_distinct_cities_including_the_lap_wrap(self):
        for e in range(0, 130):
            self.assertEqual(len(set(self.table[e].cities)), 300, e)
        wrap = L.positions_for_epoch(L.WRAP_EPOCH)
        self.assertEqual(wrap[:214], list(range(28_200, 28_414)))
        self.assertEqual(wrap[214:], list(range(0, 86)))
        self.assertEqual(L.WRAP_EPOCH, 94)

    def test_a_lap_credits_every_city_once_and_the_first_86_twice(self):
        n = {c: 0 for c in range(28_414)}
        for t in self.table[:95]:                            # epochs 0..94: 28,500 seats = one lap of 28,414 + 86
            for c in t.cities:
                n[c] += 1
        self.assertEqual(sorted(set(n.values())), [1, 2])
        self.assertEqual({c for c, v in n.items() if v == 2}, {self.perm[q] for q in range(86)})   # the second lap's first 86 positions

    def test_the_lap_wrap_reads_the_roster_through_the_paged_route_never_city_by_city(self):
        """Story 17.2, DW-981: the full-roster sweep is `all_city_counters` (1,000 cities a page), not 28,414 single-city reads per node."""
        credited = {c: (c % 7) * 10 for c in range(L.ROSTER_LEN)}
        net = mock.Mock(n=10)
        a = mock.Mock(lap_nodes=2)
        paged = {i: {c: (v, 0) for c, v in credited.items()} for i in (0, 9)}
        with mock.patch.object(L, "all_city_counters", return_value=paged) as pg, \
                mock.patch.object(L, "read_counters", side_effect=AssertionError("a per-city read")), \
                mock.patch.object(L, "say"):
            res = L._wrap(a, net, self.perm, self.table, credited, L.WRAP_EPOCH)
        pg.assert_called_once()
        self.assertEqual(res["roster_cities_read"], L.ROSTER_LEN)

    def test_credit_epoch_refuses_a_short_or_repeating_group(self):
        s = L.Settled(5, 0, 0, 0, 1, list(range(299)))
        with self.assertRaises(L.Fail):
            L.credit_epoch({}, s)
        with self.assertRaises(L.Fail):
            L.credit_epoch({}, L.Settled(5, 0, 0, 0, 1, [1] * 300))

    def test_a_double_credit_or_a_missing_credit_fails(self):
        exp = {7: 100, 8: 50}
        L.require_counters_match({0: {7: 100, 8: 50}, 1: {7: 100, 8: 50}}, exp, "x")
        with self.assertRaises(L.Fail):
            L.require_counters_match({0: {7: 200, 8: 50}}, exp, "double credit")
        with self.assertRaises(L.Fail):
            L.require_counters_match({0: {7: 100, 8: 0}}, exp, "no credit")

    def test_the_model_check_names_a_wrong_balance_and_a_changed_signer_set(self):
        s = self.table[3]
        good = {"balance": str(s.balance), "cumulative_issuance": str(s.issuance), "paid": 0, "signers": ["aa"]}
        L.require_foundation_model(good, s, ["aa"], "x")
        for bad in ({**good, "balance": str(s.balance + 1)}, {**good, "cumulative_issuance": "1"}, {**good, "paid": 1}, {**good, "signers": ["bb"]}):
            with self.assertRaises(L.Fail):
                L.require_foundation_model(bad, s, ["aa"], "x")

    def test_the_epoch_constants_are_checked_and_the_permutation_hash_is_enforced(self):
        L.require_epoch_constants()            # reads constants/src/lib.rs: 43,200 / 1,440 / 10, and refuses an uncommitted edit
        self.assertEqual(len(L.load_permutation()), 28_414)

    def test_a_tampered_permutation_is_refused(self):
        import hashlib
        import tempfile
        raw = L.PERM_BIN.read_bytes()
        with tempfile.TemporaryDirectory() as d:
            def put(data: bytes, sha: str | None = None) -> Path:
                f = Path(d) / "p.bin"
                f.write_bytes(data)
                (Path(d) / "p.bin.sha256").write_text((sha or hashlib.sha256(data).hexdigest()) + "  p.bin\n")
                return f
            with self.assertRaises(L.Fail):                      # a flipped byte under the committed hash
                put(bytes([raw[0] ^ 1]) + raw[1:], hashlib.sha256(raw).hexdigest())
                L.load_permutation(Path(d) / "p.bin")
            with self.assertRaises(L.Fail):                      # truncated, hash matches itself
                L.load_permutation(put(raw[:-2]))
            with self.assertRaises(L.Fail):                      # right length and hash, not a permutation
                L.load_permutation(put(raw[:2] + raw[:-2]))

    def test_hash_at_retries_429_and_nothing_else(self):
        import urllib.error
        def err(code):
            return urllib.error.HTTPError("u", code, "x", {}, None)
        net = mock.Mock(nodes=[{"http": "http://x"}])
        with mock.patch.object(L.time, "sleep"), mock.patch.object(L.A, "http_get", side_effect=[err(429), err(429), {"hash": "ab"}]) as g:
            self.assertEqual(L.hash_at(net, 0, 5), "ab")
            self.assertEqual(g.call_count, 3)
        with mock.patch.object(L.time, "sleep"), mock.patch.object(L.A, "http_get", side_effect=[err(500), {"hash": "ab"}]) as g:
            with self.assertRaises(urllib.error.HTTPError):
                L.hash_at(net, 0, 5)
            self.assertEqual(g.call_count, 1)

    def test_no_legs_is_not_a_pass(self):
        with self.assertRaises(L.Fail):
            L.cmd_mechanism4(L.argparse.Namespace(legs=" , "), mock.Mock(), {})

    def test_controls_are_never_credited_cities(self):
        credited = {}
        for t in self.table[:5]:
            L.credit_epoch(credited, t)
        ctl = L.controls_for(self.perm, 4, credited)
        self.assertEqual(len(ctl), 6)
        self.assertFalse(set(ctl) & set(credited))

    def test_controls_survive_the_lap_and_must_read_the_running_total(self):
        credited = {}
        for t in self.table[:98]:
            L.credit_epoch(credited, t)
        self.assertEqual(len(credited), 28_414)              # after the lap nothing is uncredited, so the old "must read 0" set was empty
        touched = frozenset(c for t in self.table[96:98] for c in t.cities)
        ctl = L.controls_for(self.perm, 97, credited, exclude=touched)
        self.assertEqual(len(ctl), 6)
        self.assertFalse(set(ctl) & touched)
        self.assertFalse(set(ctl) & set(self.table[97].cities))
        self.assertTrue(all(credited[c] > 0 for c in ctl))
        # a node that credited a control city once more than the model is caught
        got = {0: {c: credited[c] for c in ctl}}
        got[0][ctl[0]] += 1
        with self.assertRaises(L.Fail):
            L.require_counters_match(got, {c: credited.get(c, 0) for c in ctl}, "after the lap")

    def test_controls_refuse_to_come_back_short(self):
        with self.assertRaises(L.Fail):
            L.controls_for(self.perm, 4, {}, k=6, exclude=frozenset(range(28_414)))

    def test_a_tail_check_that_settled_no_new_epoch_fails(self):
        with mock.patch.object(L, "require_single_tip", return_value={"height": 1_165, "hash": "ab"}):
            with self.assertRaises(L.Fail):              # epoch 116 was already checked: nothing new, no vacuous PASS
                L.verify_tail(mock.Mock(n=10), self.table, self.perm, {}, 116, ["aa"], "x")

    def test_a_failing_git_status_is_not_a_clean_constants_file(self):
        with mock.patch.object(L.subprocess, "run", return_value=mock.Mock(returncode=128, stdout="", stderr="not a git repository")):
            with self.assertRaises(L.Fail):
                L.require_epoch_constants()


class Mechanism3Checks(unittest.TestCase):
    """Story 9.4: each assertion of `mechanism3` is run on a case that must pass and a case that must FAIL, so none is a no-op."""

    @staticmethod
    def table(h=20, live=2, settled=0, tomb=0, rel=0, digest="d1" * 32):
        return {"has_tip": True, "tip_height": h, "live": live, "settled": settled, "tombstones": tomb, "releases_made": rel, "digest": digest}

    def fails(self, reads, why, height=None):
        with self.assertRaises(L.Fail, msg=why) as cm:
            L.require_awards_agree(reads, height, "x")
        return str(cm.exception)

    def test_the_walk_ends_the_block_before_an_epoch_of_at_least_the_minimum(self):
        self.assertEqual(L.blocks_to_epoch_start(0), 9)           # a fresh network: block 10 is the first of epoch 1
        self.assertEqual(L.blocks_to_epoch_start(9), 0)
        self.assertEqual(L.blocks_to_epoch_start(10), 9)          # inside epoch 1: the next epoch opens at 20
        self.assertEqual(L.blocks_to_epoch_start(12, min_epoch=2), 7)
        self.assertEqual(L.blocks_to_epoch_start(3, min_epoch=3), 26)
        for tip in range(0, 60):
            for min_epoch in (1, 2, 3):
                nxt = tip + L.blocks_to_epoch_start(tip, min_epoch) + 1
                self.assertEqual(nxt % L.EPOCH_LEN, 0)
                self.assertGreaterEqual(nxt // L.EPOCH_LEN, min_epoch)
                self.assertGreater(nxt, tip)

    def test_equal_tables_at_the_height_pass_and_one_odd_node_fails(self):
        same = {i: self.table() for i in range(3)}
        self.assertEqual(L.require_awards_agree(same, 20, "x")["live"], 2)
        odd = dict(same)
        odd[1] = self.table(digest="ee" * 32)
        self.assertIn("differ", self.fails(odd, "one digest differs"))
        odd[1] = self.table(rel=1)
        self.assertIn("differ", self.fails(odd, "one release count differs"))
        odd[1] = self.table(h=21)
        self.assertIn("not at height 20", self.fails(odd, "one node at another height", height=20))
        self.assertIn("different heights", self.fails(odd, "no height pinned, still one height"))

    def test_a_silent_or_malformed_or_tipless_read_fails_by_name(self):
        ok = {i: self.table() for i in range(3)}
        self.assertIn("did not answer", self.fails({**ok, 2: None}, "silent"))
        self.assertIn("malformed", self.fails({**ok, 2: {"has_tip": True, "tip_height": 20, "digest": "aa"}}, "no counts"))
        self.assertIn("malformed", self.fails({**ok, 2: {**self.table(), "has_tip": False}}, "no tip"))
        self.assertIn("malformed", self.fails({**ok, 2: {**self.table(), "live": True}}, "a boolean is not a count"))
        self.assertIn("malformed", self.fails({**ok, 2: {**self.table(), "digest": ""}}, "no digest"))
        self.assertIn("malformed", self.fails({**ok, 2: [1]}, "not an object"))
        with self.assertRaises(L.Fail):
            L.require_awards_agree({}, None, "x")

    def test_the_shape_checks_live_releases_and_the_conservation_of_rows(self):
        t = self.table(live=1, settled=1, tomb=1, rel=3)
        L.require_award_shape(t, "x", live=1, releases=3, rows=3)
        L.require_award_shape(t, "x")
        for kw in ({"live": 2}, {"releases": 2}, {"rows": 2}):
            with self.assertRaises(L.Fail, msg=str(kw)):
                L.require_award_shape(t, "x", **kw)

    def test_city_accounts_must_be_equal_on_every_node(self):
        self.assertEqual(L.require_city_account_agrees({0: (5, 7), 1: (5, 7)}, "x"), (5, 7))
        for bad in ({0: (5, 7), 1: (5, 8)}, {0: (5, 7), 1: (6, 7)}, {}):
            with self.assertRaises(L.Fail):
                L.require_city_account_agrees(bad, "x")

    def test_a_release_moves_outflow_by_its_tranche_plus_a_small_fee_and_never_demurrage(self):
        C = L.COIN
        self.assertEqual(L.require_outflow_moved((9, 100), (9, 100 + 25 * C + 4_000), 25 * C, "x"), 4_000)
        self.assertEqual(L.require_outflow_moved((9, 100), (9, 100 + 25 * C), 25 * C, "x"), 0)
        for after, why in (((9, 100 + 25 * C - 1), "short of the tranche"), ((9, 100 + 26 * C), "a fee of a whole coin"),
                           ((10, 100 + 25 * C), "demurrage moved"), ((9, 100), "nothing paid")):
            with self.assertRaises(L.Fail, msg=why):
                L.require_outflow_moved((9, 100), after, 25 * C, "x")

    def test_an_item_the_lane_refused_fails_with_the_nodes_reason_verbatim(self):
        self.assertEqual(L.item_accepted({"result": "accepted"}, "x"), {"result": "accepted"})
        with self.assertRaises(L.Fail) as cm:
            L.item_accepted({"result": "rejected", "code": "InvalidArgument", "reason": "claim exceeds the epoch's commitment cap"}, "award 1")
        self.assertIn("claim exceeds the epoch's commitment cap", str(cm.exception))
        with self.assertRaises(L.Fail):
            L.item_accepted({"result": "built"}, "x")

    def test_the_real_reader_maps_a_refusal_to_none(self):
        net = FakeNet(2)
        good = self.table()
        seq = {"http://127.0.0.1:9000": good}

        def fake(url, timeout=5.0, tries=8):
            base = url.rsplit("/get_agc_awards", 1)[0]
            if base not in seq:
                raise L.urllib.error.URLError("refused")
            return seq[base]

        with mock.patch.object(L.A, "http_get_agc", side_effect=fake):
            got = L.awards_on_all(net)
        self.assertEqual(got, {0: good, 1: None})

    def test_a_block_is_judged_at_one_tip_and_one_block_per_item(self):
        net = FakeNet(2)
        with mock.patch.object(L, "mine", return_value=[{"height": 12, "hash": "ab", "degraded": False}]), \
                mock.patch.object(L, "require_single_tip", return_value={"height": 12, "hash": "ab"}) as one:
            self.assertEqual(L.mine_item_block(net, 0, 30.0, "x")["height"], 12)
            self.assertEqual(one.call_args.kwargs["want"], "ab")
        for rows in ([], [{"height": 1, "hash": "a", "degraded": True}], [{"height": 1, "hash": "a", "degraded": False}] * 2):
            with mock.patch.object(L, "mine", return_value=rows):
                with self.assertRaises(L.Fail):
                    L.mine_item_block(net, 0, 30.0, "x")

    def test_bad_arguments_and_a_short_network_refuse_before_anything_runs(self):
        import argparse
        base = dict(m3_part_a=3, m3_part_b=5, m3_burst=30, m3_while_down=10, miner=0)
        for net, over in ((FakeNet(3), {}), (FakeNet(4), {"m3_part_a": 5}), (FakeNet(4), {"m3_part_a": 0}), (FakeNet(4), {"m3_burst": 1}),
                          (FakeNet(4), {"m3_while_down": 0})):
            with self.assertRaises(L.Fail):
                L.cmd_mechanism3(argparse.Namespace(**{**base, **over}), net, {})

    def test_mechanism3_is_a_standalone_leg_with_its_own_result_name(self):
        self.assertEqual(L.RESULT_NAME["mechanism3"], "mechanism3_e2e")
        src = Path(L.__file__).read_text()
        self.assertIn('if a.cmd in ("propagate", "all"):', src)
        self.assertNotIn('a.cmd in ("mechanism3", "all")', src, "`all` must not include mechanism3 (D-127 section 3.4)")


class RelayLegTests(unittest.TestCase):
    """Story 9.9: the `relay` leg is standalone, and refuses a network that cannot tell a submitter from a miner."""

    def test_relay_is_a_standalone_leg_with_its_own_result_name(self):
        self.assertEqual(L.RESULT_NAME["relay"], "relay_e2e")
        self.assertNotIn('a.cmd in ("relay", "all")', Path(L.__file__).read_text(), "`all` must not include relay")

    def test_relay_needs_three_nodes(self):
        import argparse
        with self.assertRaises(L.Fail):
            L.cmd_relay(argparse.Namespace(miner=0), FakeNet(2), {})


class MvpLegTests(unittest.TestCase):
    """Story 6.0: the `mvp` scenario's own logic that needs no network: its refusals, its independent value arithmetic, its model replay."""

    def test_mvp_is_standalone_and_names_its_result(self):
        self.assertEqual(L.RESULT_NAME["mvp"], "mvp_acceptance")
        self.assertNotIn('a.cmd in ("mvp", "all")', Path(L.__file__).read_text(), "`all` must not include the acceptance scenario")

    def test_a_network_too_small_for_the_scenario_refuses_before_anything_runs(self):
        import argparse
        with self.assertRaises(L.Fail):
            L.cmd_mvp(argparse.Namespace(quick=True, miner=0), FakeNet(0), {})
        with self.assertRaises(L.Fail):
            L.cmd_mvp(argparse.Namespace(quick=False, miner=0), FakeNet(3), {})

    def test_dw968_the_award_plan_never_puts_more_than_the_per_city_limit_in_one_block(self):
        # D-816: 2 awards of one city a block. The plan: w and x at the first epoch-2 block, "expiring" alone after, then the edge award and the syncs.
        self.assertEqual(L.MVP_AWARDS_PER_CITY_PER_BLOCK, 2)
        self.assertEqual(L.MVP_AWARDS_HEIGHT, 2 * L.EPOCH_LEN, "the registration block opens epoch 2 (reg_epoch = 2 in cmd_mvp)")
        self.assertEqual([L.MVP_AWARDS_HEIGHT, L.MVP_THIRD_AWARD_HEIGHT, L.MVP_EDGE_HEIGHT],
                         [2 * L.EPOCH_LEN, 2 * L.EPOCH_LEN + 1, 2 * L.EPOCH_LEN + 2])
        self.assertLess(L.MVP_EDGE_HEIGHT, 3 * L.EPOCH_LEN - 1, "all registrations stay in epoch 2, before the planned advance to the epoch-3 boundary")
        src = Path(L.__file__).read_text()
        body = src[src.index("def cmd_mvp"):src.index("def cmd_mvp") + 60000]
        self.assertEqual(body.count('make_award("w"'), 1)
        for lit in ("at 20 award", "at 21 award", "at 21 sync", "mine_one(\"the block with the edge award and two syncs\", 21)"):
            self.assertNotIn(lit, body, "heights of the award plan come from the named constants")
        # the awards registered in ONE block: exactly the two named in the first block's replay lines
        self.assertEqual(body.count("replay.add(f\"at {MVP_AWARDS_HEIGHT} award"), 1)
        self.assertEqual(body.count("replay.add(f\"at {MVP_THIRD_AWARD_HEIGHT} award"), 1)

    def test_the_independent_true_value_matches_the_wallets_figure_from_the_live_run(self):
        # The live quick run (2026-10-22) showed B's 100 AGC at age 6 as 97.037250935 AGC; the consensus rule computed independently here agrees.
        self.assertEqual(L.true_value_of(100 * L.COIN, 6), (97_037_250_935, 100 * L.COIN - 97_037_250_935))
        self.assertEqual(L.true_value_of(100 * L.COIN, 0), (100 * L.COIN, 0), "a note held no whole epoch owes nothing")
        self.assertEqual(L.k_stepwise(1), (1 << 64) * 995 // 1000)
        for age in (1, 7, 40):
            value, owed = L.true_value_of(123_456_789_012, age)
            self.assertEqual(value + owed, 123_456_789_012)

    def _own_run_folder(self):
        """The replay writes its events file into the network's run folder, which only a started network makes. A test has none (a fresh clone
        has no `testnet/run/`) and must not write into a real one, so it brings its own."""
        import tempfile
        d = tempfile.mkdtemp()
        self.addCleanup(shutil.rmtree, d, ignore_errors=True)
        patch = mock.patch.object(L.A, "RUN", Path(d))
        patch.start()
        self.addCleanup(patch.stop)

    def test_the_replay_refuses_a_refusal_at_a_boundary_and_the_model_has_teeth(self):
        self._own_run_folder()
        r = L.Replay(10, 3)
        with self.assertRaises(L.Fail):
            r.refuse(30, "sync x 161")
        r.refuse(31, "sync x 161")               # recorded; the model must refuse it (no award x): it does
        st = r.state(35)
        self.assertEqual(st["refusals_confirmed"], 1)
        self.assertEqual(st["foundation"]["paid"], 0)
        self.assertEqual(len(st["counter"]), 4 * 300, "epochs 0-3, each spilling to 300 cities of the first lap")
        # a refusal the MODEL would accept is a failure of the scenario, not a pass
        r2 = L.Replay(10, 3)
        r2.refuse(11, "fpay 1000000000 22064")
        with self.assertRaises(L.Fail):
            r2.state(11)
        # and an input the model cannot apply stops the run by name
        r3 = L.Replay(10, 3)
        r3.add("at 5 payment 12 100 1 1")      # no candidate note explains owed = 100
        with self.assertRaises(L.Fail):
            r3.state(5)

    def test_the_model_replay_drops_a_tombstone_once_its_expiry_has_passed(self):
        """Story 17.2, DW-982: the node drops a tombstone when `epoch > expiry` (Story 9.6), so an award that expires and is pruned in epoch
        expiry + 1 leaves NO row: the replay's `pruned` list must not count it (it did, and the young-city-cap leg expected 7 rows where the node held 6)."""
        self._own_run_folder()
        r = L.Replay(10, 3)
        r.add("at 11 award 5 1000000000 6 8011 a1 10000")          # registered in epoch 1, expires after epoch 6
        r.add("at 71 award 5 1000000000 12 8011 c1 10000")         # a touch of the city in epoch 7 prunes a1
        st = r.state(71)
        self.assertEqual(sorted(st["award"]), ["c1"], "a1 is no longer a live row")
        self.assertEqual(st["pruned"], [], "a1's tombstone is dropped in the block that pruned it (epoch 7 > expiry 6)")
        self.assertEqual(L.expected_award_table(st), (1, 1))


class PruneLegTests(unittest.TestCase):
    """Story 6.4: the `prune` leg's own logic that needs no network."""

    def test_it_is_standalone_and_names_its_result(self):
        self.assertEqual(L.RESULT_NAME["prune"], "prune_6_4")
        names = [n for n in dir(L) if n.startswith("cmd_")]
        for cmd, called in (("all", False), ("prune", True)):
            with mock.patch.multiple(L, **{n: mock.MagicMock() for n in names}), mock.patch.object(L.A, "Net") as net, \
                    mock.patch.object(L.A, "save", return_value="x"), mock.patch.object(sys, "argv", ["agc_live.py", cmd]):
                net.return_value.cfg = {"proxies": False}
                net.return_value.n = 10
                self.assertEqual(L.main(), 0)
                self.assertEqual(L.cmd_prune.called, called, f"`{cmd}` must{'' if called else ' not'} dispatch prune")

    def _dir(self, full, pruned):
        import tempfile
        d = Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, d, ignore_errors=True)
        for h in full:
            (d / f"{h:020}.agcblock").write_bytes(b"x" * 10)
        for h in pruned:
            (d / f"{h:020}.agcpruned").write_bytes(b"y")
        return d

    def test_an_archive_holds_everything_whole_and_a_pruned_node_holds_the_floor_exactly(self):
        net = mock.MagicMock()
        tip = 1_800   # floor 360 (Story 1.25: the rewind depth is 1,440; it was tip 900, floor 180 at 720)
        f = tip - L.REWIND
        with mock.patch.object(L, "kept_blocks_of", return_value=self._dir(range(1, tip + 1), [])):
            self.assertEqual(L.require_listing(net, 0, tip, True, "x")["whole"], tip)
        with mock.patch.object(L, "kept_blocks_of", return_value=self._dir(range(f, tip + 1), range(1, f))):
            got = L.require_listing(net, 1, tip, False, "x")
            self.assertEqual((got["floor"], got["records"], got["whole"]), (360, 359, 1_441))
        # an archive with a record, a pruned node with one height still whole below the floor, one pruned at the floor, one missing: each FAILS
        for archive, full, pruned in ((True, range(1, tip + 1), [5]), (False, range(f - 1, tip + 1), range(1, f - 1)),
                                      (False, range(f + 1, tip + 1), range(1, f + 1)), (False, range(f, tip + 1), range(1, f - 1))):
            with mock.patch.object(L, "kept_blocks_of", return_value=self._dir(full, pruned)), self.assertRaises(L.Fail):
                L.require_listing(net, 1, tip, archive, "x")

    def test_a_pruned_peers_refusal_is_counted_as_the_node_logs_it_and_none_is_said(self):
        source = (Path(L.__file__).resolve().parents[2] / "node/applications/agc_node/src/agc_peer_sync.rs").read_text()
        line = re.search(r'"(peer \{peer\}: it prunes below \{floor\}[^"]*)"', source)[1].replace("{peer}", "ab12").replace("{floor}", "360")
        self.assertEqual(L.PRUNED_REFUSAL.findall(f"x\n{line}\ny\n"), [line])
        self.assertIn("1 refusals", L.refusals_said([line]))
        self.assertIn("NOT SHOWN", L.refusals_said([]))


class PairRestoreTests(unittest.TestCase):
    """Story 24.7b: the `pair-restore` leg's own logic that needs no network (owed in the no-test window, the founder 2026-12-09)."""

    def test_it_is_standalone_and_names_its_result(self):
        self.assertEqual(L.RESULT_NAME["pair-restore"], "pair_restore_24_7b")
        names = [n for n in dir(L) if n.startswith("cmd_")]
        for cmd, called in (("all", False), ("pair-restore", True)):
            with mock.patch.multiple(L, **{n: mock.MagicMock() for n in names}), mock.patch.object(L.A, "Net") as net, \
                    mock.patch.object(L.A, "save", return_value="x"), mock.patch.object(sys, "argv", ["agc_live.py", cmd]):
                net.return_value.cfg = {"proxies": False}
                net.return_value.n = 10
                self.assertEqual(L.main(), 0)
                self.assertEqual(L.cmd_pair_restore.called, called, f"`{cmd}` must{'' if called else ' not'} dispatch pair-restore")

    def test_the_note_key_is_read_out_of_a_pair_address(self):
        alphabet = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz"
        raw = bytes([0x35]) + bytes(range(1, 33)) + bytes(40)
        n, text = int.from_bytes(raw, "big"), ""
        while n:
            n, r = divmod(n, 58)
            text = alphabet[r] + text
        self.assertEqual(L.pair_address_pk(text), bytes(range(1, 33)).hex())


class YoungCityCapTests(unittest.TestCase):
    """Story 11.2: the `young-city-cap` leg's own logic that needs no network."""

    def test_it_is_standalone_and_names_its_result(self):
        self.assertEqual(L.RESULT_NAME["young-city-cap"], "young_city_cap")
        names = [n for n in dir(L) if n.startswith("cmd_")]
        for cmd, called in (("all", False), ("young-city-cap", True)):
            with mock.patch.multiple(L, **{n: mock.MagicMock() for n in names}), mock.patch.object(L.A, "Net") as net, \
                    mock.patch.object(L.A, "save", return_value="x"), mock.patch.object(sys, "argv", ["agc_live.py", cmd]):
                net.return_value.cfg = {"proxies": False}
                net.return_value.n = 10
                self.assertEqual(L.main(), 0)
                self.assertEqual(L.cmd_young_city_cap.called, called, f"`{cmd}` must{'' if called else ' not'} dispatch young-city-cap")
                if cmd == "all":
                    self.assertFalse(L.cmd_mvp.called)

    def test_the_cap_refusal_must_be_the_cap_rules_own_words(self):
        for reason in ("§5.2a: claim exceeds the epoch's commitment cap", "fee: §5.2a, the fee exceeds the epoch's commitment cap"):
            L.require_cap_refusal({"result": "rejected", "reason": f"item refused: {reason}"}, "x")
        for r in ({"result": "rejected", "reason": "the lane is at capacity"}, {"result": "rejected", "reason": "BadSignature"},
                  {"result": "accepted", "reason": "exceeds the epoch's commitment cap"}, {}):
            with self.assertRaises(L.Fail):
                L.require_cap_refusal(r, "x")

    def test_an_unclaimable_city_and_a_bad_miner_fail_by_name(self):
        import argparse
        L.require_claimable(L.MIN_AWARD_TOTAL, "x")
        with self.assertRaises(L.Fail):
            L.require_claimable(L.MIN_AWARD_TOTAL - 1, "x")
        with self.assertRaises(L.Fail):
            L.cmd_young_city_cap(argparse.Namespace(miner=9), FakeNet(4), {})

    def test_a_network_too_small_for_a_partition_refuses_before_anything_runs(self):
        import argparse
        with self.assertRaises(L.Fail):
            L.cmd_young_city_cap(argparse.Namespace(miner=0), FakeNet(3), {})

    def test_the_city_is_a_z5_the_spill_walk_never_reaches(self):
        perm, zones = L.load_permutation(), L.load_zones()
        c = L.pick_young_city(perm, zones, 17, L.load_amounts())
        self.assertEqual(zones[c], "Z5")
        self.assertEqual(L.load_amounts()[c], 4_000, "an uncapped Z5 city (Story 1.24: a capped country's Z5 city receives less)")
        reached = {perm[p] for e in range(18) for p in L.positions_for_epoch(e)}
        self.assertNotIn(c, reached)
        with self.assertRaises(L.Fail):       # every Z5 city is reached once the walk is long enough: the picker says so, it does not return one
            L.pick_young_city(perm, ["Z4"] * len(zones), 3)

    def test_the_ramp_check_has_teeth(self):
        grow = {e: (e * 20 + 3) * L.COIN for e in range(1, 15)}
        grow[3] = 61 * L.COIN
        L.check_ramp({**grow, 12: 400 * L.COIN})   # after the ramp a larger one is fine (expired awards are back in `available`)
        L.check_ramp(grow)
        with self.assertRaises(L.Fail):       # a drop inside the ramp: the cap did not follow `available`
            L.check_ramp({**grow, 4: grow[3]})
        with self.assertRaises(L.Fail):       # a city emptied
            L.check_ramp({**grow, 9: 0})
        with self.assertRaises(L.Fail):       # in the ramp, a cap as large as a whole epoch's entitlement is not 10 %
            L.check_ramp({**grow, 3: L.YC_MONTH_ENTITLEMENT})
        with self.assertRaises(L.Fail):       # a missing epoch in the ramp is not a vacuous pass
            L.check_ramp({e: v for e, v in grow.items() if e != 2})

    def test_the_first_epoch_tripwire_is_a_tenth_of_a_z5_epochs_entitlement(self):
        self.assertEqual(L.YC_FIRST_EPOCH_CAP, L.YC_MONTH_ENTITLEMENT * 10 // 100)
        self.assertEqual(L.YC_AWARD_WIRE, L.AWARD_MIN_WIRE + 2)

    def test_the_award_minimum_wire_is_the_nodes_signed_award_min_wire(self):
        """Story 23.3 review (P1): the orchestrator's award wire is `SignedAward::MIN_WIRE` (153 B before the city signature became hybrid, 8,009 B now), derived
        here from the Rust sources so a change of the signature width fails this test instead of a ten-node run."""
        root = L.A.ROOT
        math_src = (root / "reference" / "phase1-math" / "src" / "lib.rs").read_text()
        ed = int(re.search(r"pub const HYBRID_ED25519_SIGNATURE_BYTES: usize = (\d+);", math_src).group(1))
        slh = int(re.search(r"pub const HYBRID_SLH_DSA_SIGNATURE_BYTES: usize = ([\d_]+);", math_src).group(1).replace("_", ""))
        items = (root / "node" / "base_layer" / "core" / "src" / "blocks" / "agc_block" / "items.rs").read_text()
        self.assertIn("const MIN_WIRE: usize = 32 + 4 + 16 + 4 + 32 + 1 + CITY_SIGNATURE_BYTES;", items)
        self.assertEqual(L.AWARD_MIN_WIRE, 32 + 4 + 16 + 4 + 32 + 1 + ed + slh)
        self.assertEqual(L.AWARD_MIN_WIRE, 8_009)

    def test_the_award_amounts_of_the_older_legs_fit_a_z5_citys_first_epoch(self):
        # D-209: two awards of AWARD_TOTAL (mechanism3) must fit one epoch-1 cap, and the mvp leg's three tranches sum to its award
        self.assertLessEqual(2 * L.AWARD_TOTAL + 2 * L.FEE_BOUND, L.YC_FIRST_EPOCH_CAP)
        self.assertEqual(sum(L.AWARD_TRANCHES), L.AWARD_TOTAL)


class FakeYoungCityWorld:
    """Just enough of a ten-node network for `cmd_young_city_cap`'s own call sequence to run offline: a height, the model's cap per epoch
    (one award spends it), the award table the nodes would show, and a log of every offer and every check, in order. Nothing here checks
    the cap rule; it records WHAT the leg asks, so a dropped call or a dropped node shows."""

    def __init__(self, tamper=None):
        self.height = 0
        self.spent = set()            # epochs whose cap an accepted award has used
        self.pending = []             # accepted, not yet in a block
        self.landed = 0               # awards in blocks: the nodes' award table
        self.registered = []          # (height, line) of every replay.add: the model's inputs
        self.events = []
        self.tamper = tamper or {}

    def cap(self, height):
        e = height // L.EPOCH_LEN
        if e in self.spent:
            return 0
        fee = L.FEE_PRICE * L.YC_AWARD_WIRE
        return L.YC_FIRST_EPOCH_CAP - fee if e <= 1 else min(L.YC_FIRST_EPOCH_CAP - fee + (e - 1) * 40 * L.COIN, 300 * L.COIN)

    def land(self):
        self.landed += len(self.pending)
        self.pending = []

    def tip(self, net, what, nodes=None, timeout=60.0, want=None):
        return {"height": self.height, "hash": f"h{self.height}"}

    def mine(self, net, node, blocks, pause_ms=0, check=True, coinbase=None):
        rows = []
        for _ in range(blocks):
            self.height += 1
            self.land()
            rows.append({"height": self.height, "hash": f"h{self.height}", "degraded": False})
        return rows

    def pay(self, *args):
        a = list(args)
        arg = lambda k: a[a.index(k) + 1]  # noqa: E731
        if a[0] == "counter":
            return {"demurrage_in": 0, "outflow": self.tamper.get("outflow", 0)}
        assert a[0] == "award", a
        node = int(arg("--node").split(":")[1]) - 9100
        total, label = int(arg("--total")), Path(arg("--out")).stem
        self.events.append(("offer", label, node, total))
        if total > self.cap(self.height + 1):
            return {"result": "rejected", "code": "x", "reason": "item refused: claim exceeds the epoch's commitment cap"}
        self.spent.add((self.height + 1) // L.EPOCH_LEN)
        self.pending.append(label)
        return {"result": "accepted", "wire_bytes": L.YC_AWARD_WIRE}

    def awards_on_all(self, net, nodes=None):
        self.events.append(("awards", self.height))
        live = self.landed - self.tamper.get("lost", 0)
        return {i: {"has_tip": True, "tip_height": self.height, "digest": "d", "live": live, "settled": 0, "tombstones": 0, "releases_made": 0}
                for i in range(net.n)}

    def city_accounts(self, net, city):
        self.events.append(("counters", self.height))
        return {i: (0, self.tamper.get("outflow", 0)) for i in range(net.n)}

    def partition_heal(self, b, net, res):
        self.events.append(("partition", self.height))
        h0 = self.height
        b.on_partitioned()
        self.events.append(("hook-done", self.height))
        self.height = h0 + b.blocks_b       # half B is the heavier chain; the heal lands on it, with the award only B carried
        self.land()

    def replay_class(world):  # noqa: N805
        class FakeReplay:
            def __init__(self, epoch_len, depth):
                self.lines = []

            def add(self, line):
                world.registered.append(int(line.split()[1]))
                self.lines.append(line)

            def refuse(self, height, line):
                self.lines.append("refuse " + line)

            def probe(self, city, height, wire):
                return world.cap(height)

            def state(self, end):
                n = sum(1 for h in world.registered if h <= end)
                return {"counter": {}, "award": {f"a{i}": {"settled": False} for i in range(n)}, "pruned": []}
        return FakeReplay

    def run(self, net=None, miner=0):
        import argparse
        import tempfile
        net = net or FakeNet(4)
        patches = dict(require_single_tip=self.tip, mine=self.mine, pay=self.pay, awards_on_all=self.awards_on_all,
                       city_accounts=self.city_accounts, cmd_partition_heal=self.partition_heal, Replay=self.replay_class(),
                       require_healthy=lambda n: None, require_epoch_constants=lambda: None,
                       agreement_at_every_height=lambda n: {"tip_height": self.height}, require_legacy_unmoved=lambda n: {},
                       legacy_verdict=lambda r: "unmoved", say=lambda *a, **k: None)
        res = {}
        with tempfile.TemporaryDirectory() as d, mock.patch.multiple(L, **patches), mock.patch.object(L.A, "RUN", Path(d), create=True):
            L.cmd_young_city_cap(argparse.Namespace(miner=miner, settle=1.0), net, res)
        return res


class YoungCityCapCallSequence(unittest.TestCase):
    """DW-549/DW-550: the leg's body (epoch loop, partition hook, post-heal edge) run offline on a fake network."""

    def test_the_whole_leg_runs_and_every_landed_block_is_checked_against_the_award_table_and_counters(self):
        w = FakeYoungCityWorld()
        res = w.run()
        self.assertIn("agreement", res)
        awards = [e[1] for e in w.events if e[0] == "awards"]
        counters = [e[1] for e in w.events if e[0] == "counters"]
        # 14 epoch awards + the heal read + the post-heal award = 16 reads of each, at the same heights, in the same order
        self.assertEqual(awards, counters)
        self.assertEqual(len(awards), L.YC_LONG_LAST + 2)

    def test_the_partition_award_goes_to_half_b_and_the_post_heal_edge_asks_a_node_of_each_half(self):
        w = FakeYoungCityWorld()
        w.run()
        net = FakeNet(4)
        ma, mb = net.half("a")[0], net.half("b")[0]
        names = [e for e in w.events if e[0] == "offer"]
        part = [e for e in names if e[1].startswith("part")]
        self.assertEqual({(e[1], e[2]) for e in part}, {("part-over", mb), ("part", mb)})
        post = [e for e in names if e[1].startswith("post-heal")]
        over = {e[2] for e in post if e[1].endswith("-over-n%d" % e[2])}
        self.assertEqual(over, {ma, mb}, "an over-cap award must be refused by a node of EACH half after the heal")
        # the hook ran while partitioned, and the heal check (award table, then counters) precedes the post-heal offers
        order = [e[0] for e in w.events]
        self.assertLess(order.index("partition"), order.index("offer", order.index("partition")))
        first_post = next(i for i, e in enumerate(w.events) if e[0] == "offer" and e[1].startswith("post-heal"))
        self.assertEqual([e[0] for e in w.events[first_post - 2:first_post]], ["awards", "counters"])

    def test_a_lost_award_is_a_failure_though_the_counters_never_move(self):
        with self.assertRaises(L.Fail) as cm:
            FakeYoungCityWorld(tamper={"lost": 1}).run()
        self.assertIn("award table", str(cm.exception))

    def test_a_counter_that_moved_is_a_failure(self):
        with self.assertRaises(L.Fail) as cm:
            FakeYoungCityWorld(tamper={"outflow": 5}).run()
        self.assertIn("differ from the model", str(cm.exception))

    def test_the_expected_award_table_counts_live_and_every_row(self):
        st = {"award": {"a": {"settled": False}, "b": {"settled": True}}, "pruned": ["c", "d"]}
        self.assertEqual(L.expected_award_table(st), (1, 4))
        self.assertEqual(L.expected_award_table({"award": {}}), (0, 0))


class TermBoundaryTests(unittest.TestCase):
    """Story 10.7: the term-boundary leg's checks are not no-ops. A case that must pass and a case that must FAIL, on a fake network."""

    def view(self, **kw):
        v = {"tip_height": 10, "tip_epoch": 1, "term": 0, "next_boundary": 300, "epochs_to_boundary": 299, "has_seal": False, "seal": None,
             "named_for_removal": [], "removed": [], "city": None}
        return v | kw

    def test_the_constants_come_from_the_node_not_from_this_script(self):
        k = L.term_constants()
        self.assertEqual(set(k), {"DECISION_TERM_EPOCHS", "DECISION_NOTICE_EPOCHS", "REMOVAL_WINDOW_EPOCHS", "TERM_CHUNKS_PER_BLOCK"})
        self.assertTrue(all(v > 0 for v in k.values()))
        with mock.patch.object(L, "K", {}):
            with self.assertRaises(L.Fail) as e:
                L.term_constants()
        self.assertIn("DECISION_TERM_EPOCHS", str(e.exception))

    def test_the_added_city_key_is_a_64_byte_hybrid_key_with_distinct_halves_and_stable(self):
        k = L.tb_added_key()
        self.assertEqual(len(k), 128)
        self.assertNotEqual(k[:64], k[64:], "the halves of a hybrid key differ")
        self.assertEqual(k, L.tb_added_key())
        int(k, 16)

    def test_agreement_on_the_term_state_passes_and_one_odd_node_fails(self):
        net = FakeNet(3)
        same = {i: self.view() | {"cities": {}} for i in range(3)}
        with mock.patch.object(L, "term_on", return_value=same):
            self.assertEqual(L.require_term_agree(net, "x", []), same[0])
        odd = dict(same)
        odd[2] = self.view(removed=[[5, 300]]) | {"cities": {}}
        with mock.patch.object(L, "term_on", return_value=odd):
            with self.assertRaises(L.Fail) as cm:
                L.require_term_agree(net, "x", [])
        self.assertIn("node(s) [2]", str(cm.exception))

    def test_two_halves_at_different_heights_agree_only_when_the_height_is_ignored(self):
        net = FakeNet(2)
        reads = {0: self.view(tip_height=3003) | {"cities": {}}, 1: self.view(tip_height=3008) | {"cities": {}}}
        with mock.patch.object(L, "term_on", return_value=reads):
            with self.assertRaises(L.Fail):
                L.require_term_agree(net, "x", [])
            L.require_term_agree(net, "x", [], ignore_height=True)

    def test_an_entitlement_that_differs_from_the_model_by_one_unit_fails(self):
        net = FakeNet(2)
        row = {"demurrage_in": 7, "outflow": 0, "available": 107}
        reads = {0: {4: row}, 1: {4: dict(row)}}
        with mock.patch.object(L, "require_single_tip", return_value={"height": 3005}), \
                mock.patch.object(L, "accounts_on", return_value=reads), \
                mock.patch.object(L, "model_term", return_value={4: {"entitlement": 100, "genesis_annual": 1}}):
            out = L.require_model_entitlements(net, "x", None, 300, [4])
            self.assertEqual(out["epoch"], 300)
        with mock.patch.object(L, "require_single_tip", return_value={"height": 3005}), \
                mock.patch.object(L, "accounts_on", return_value=reads), \
                mock.patch.object(L, "model_term", return_value={4: {"entitlement": 101, "genesis_annual": 1}}):
            with self.assertRaises(L.Fail) as cm:
                L.require_model_entitlements(net, "x", None, 300, [4])
        self.assertIn("(4, 100, 101)", str(cm.exception))

    def test_a_city_with_an_outflow_is_refused_as_an_entitlement_control(self):
        net = FakeNet(1)
        reads = {0: {4: {"demurrage_in": 0, "outflow": 5, "available": 100}}}
        with mock.patch.object(L, "require_single_tip", return_value={"height": 10}), mock.patch.object(L, "accounts_on", return_value=reads), \
                mock.patch.object(L, "model_term", return_value={4: {"entitlement": 105, "genesis_annual": 1}}):
            with self.assertRaises(L.Fail):
                L.require_model_entitlements(net, "x", None, 300, [4])

    def test_the_payment_refusal_wants_the_exact_name_and_a_reason(self):
        net = FakeNet(2)
        want = re.compile(r"\bCityRemoved\b")
        built = {"payments": [{"file": "p.bin", "epoch": 300}]}

        def run(reply):
            with mock.patch.object(L, "pay", side_effect=lambda *a, **k: built if a[0] == "build" else reply), mock.patch.object(L, "kept_blocks_of", return_value=Path("k")):
                return L.tb_payment_refusal(net, Path("/tmp/w"), Path("a"), Path("b"), 5, 0, {"height": 1, "hash": "aa"}, want, "x")

        self.assertEqual(run({"result": "rejected", "reason": "CityRemoved { city: 5 }"})["city"], 5)
        for bad in ({"result": "rejected", "reason": ""}, {"result": "rejected"}, {"result": "rejected", "reason": "NotCityRemovedAtAll"},
                    {"result": "rejected", "reason": "was removed"}, {"result": "accepted", "reason": "CityRemoved"}):
            with self.assertRaises(L.Fail):
                run(bad)

    def test_a_seal_every_lane_takes_is_a_failure_for_the_refusal_helper_only_if_the_state_moves(self):
        net = FakeNet(2)
        a = mock.Mock(item_wait=0, settle=1)
        before = self.view() | {"cities": {}}
        taken = {"result": "accepted"}
        moved = self.view(has_seal=True, seal={"revision": 1}) | {"cities": {}}
        with mock.patch.object(L, "tb_offer", return_value=taken), mock.patch.object(L, "mine", return_value=[{"height": 11, "hash": "aa"}]), \
                mock.patch.object(L, "require_single_tip", return_value={"height": 11}), mock.patch.object(L, "require_term_agree", side_effect=[before, moved]):
            with self.assertRaises(L.Fail) as cm:
                L.tb_refuse_checked(net, 0, Path("seal.bin"), [], a, "x")
        self.assertIn("term state changed", str(cm.exception))


class SyncPiecesLegTests(unittest.TestCase):
    """Story 16.25 (T8): the `sync-pieces` leg's verdicts are not no-ops. The ten-node run is the orchestrator's; what can be checked here is that each claim fails on the case it must."""

    PIECES_LOG = (
        "2026-11-15 INFO agc::sync block 12 (2301 bytes) taken in pieces through t/agcsync/2: it did not fit one message\n"
        "2026-11-15 INFO agc::sync block 12 (2301 bytes) taken in pieces through t/agcsync/2: it did not fit one message\n"
    )
    V1_LOG = "peer 0abc: the peer cannot serve block 12 in one message and offers no other way (not scored, not credited; the next poll asks another)\n"

    def test_the_log_is_read_into_the_heights_each_path_names(self):
        scan = L.sp_scan_log(self.PIECES_LOG + self.V1_LOG)
        self.assertEqual(scan["pieces"], [12])
        self.assertEqual(scan["pieces_bytes"], {12: 2301})
        self.assertEqual(scan["too_large"], [12])
        self.assertEqual(scan["bans"], [])
        self.assertEqual(L.sp_scan_log("nothing relevant")["pieces"], [])
        banned = L.sp_scan_log("peer x: the peer misbehaved: p (banned for short_ban_period: BadPieces)\nbanned for ban_period: ClaimNotMet")
        self.assertEqual(len(banned["bans"]), 2, "a ban the sync itself carried out, under either period, counts; the words alone do not")
        self.assertEqual(L.sp_scan_log("the peer misbehaved (BadPieces; no new ban started)")["bans"], [])

    def test_the_pieces_leg_passes_only_when_the_payments_block_came_in_pieces(self):
        L.sp_verdict_pieces(L.sp_scan_log(self.PIECES_LOG), 12, 15)
        with self.assertRaises(L.Fail):
            L.sp_verdict_pieces(L.sp_scan_log("no pieces line"), 12, 15)
        with self.assertRaises(L.Fail):
            L.sp_verdict_pieces(L.sp_scan_log(self.PIECES_LOG), 13, 15)          # a different block than the payment's
        with self.assertRaises(L.Fail):
            L.sp_verdict_pieces(L.sp_scan_log(self.PIECES_LOG), 12, 11)          # a block above the tip

    def test_the_v1_only_leg_passes_only_when_the_victim_stops_below_the_block_that_does_not_fit_and_nobody_is_banned(self):
        scan = L.sp_scan_log(self.V1_LOG)
        L.sp_verdict_v1_only(scan, 12, 11)
        with self.assertRaises(L.Fail):
            L.sp_verdict_v1_only(scan, 12, 12)                                   # it got past the block: the peers did serve it
        with self.assertRaises(L.Fail):
            L.sp_verdict_v1_only(scan, 12, 9)                                    # it stopped early: blocks that fit were not taken
        with self.assertRaises(L.Fail):
            L.sp_verdict_v1_only(L.sp_scan_log(self.PIECES_LOG), 12, 11)         # the peers were not v1-only
        with self.assertRaises(L.Fail):
            L.sp_verdict_v1_only(L.sp_scan_log("nothing"), 12, 11)               # no word that the block could not be served
        with self.assertRaises(L.Fail):
            L.sp_verdict_v1_only(L.sp_scan_log(self.V1_LOG + "banned for short_ban_period: BadPieces"), 12, 11)

    def test_the_marker_in_the_script_is_the_one_the_node_compiles(self):
        root = Path(__file__).resolve().parents[2]
        pieces = (root / "node/base_layer/core/src/base_node/sync/agc_sync/pieces.rs").read_text()
        self.assertIn(f'"{L.SP_MARKER}"', pieces)
        self.assertIn(f'SMALL_SYNC_MARKER="{L.SP_MARKER}"', (Path(__file__).resolve().parent / "lib.sh").read_text())
        self.assertIn("$SMALL_SYNC_MARKER", (Path(__file__).resolve().parent / "check_no_localnet_seed.sh").read_text())

    def test_the_leg_refuses_an_unknown_leg_and_a_network_too_small(self):
        a = mock.Mock(sp_leg="nonsense", node=None, miner=0)
        with self.assertRaises(L.Fail):
            L.cmd_sync_pieces(a, FakeNet(4), {})
        a = mock.Mock(sp_leg="pieces", node=None, miner=0)
        with self.assertRaises(L.Fail):
            L.cmd_sync_pieces(a, FakeNet(2), {})

class RelayCompactVerdicts(unittest.TestCase):
    """Story 4.7: the `relay-compact` leg's verdicts are not no-ops. The ten-node run is the orchestrator's; what can be checked here is that each claim fails on the case it must."""

    LOG = (
        "noise\nAGC_COMPACT_RELAY method=9 height=40 outcome=rebuilt payments=3 from_pool=2 fetched=1 rounds=1 bytes_in=751\n"
        "AGC_COMPACT_RELAY method=poll height=40 payments=3 from_pool=3 fetched=0 rounds=0 requests=0 bytes_in=0\n"
        "AGC_COMPACT_RELAY method=9 height=40 outcome=needs_payments payments=3 from_pool=0 missing=3\n"
    )

    def rows(self, **kw):
        base = {"method": 9, "height": 40, "outcome": "rebuilt", "payments": 3, "from_pool": 2, "fetched": 1, "rounds": 1, "bytes_in": 751}
        return [{**base, **kw}]

    def test_the_log_is_read_into_rows(self):
        rows = L.rc_scan_log(self.LOG)
        self.assertEqual([r["method"] for r in rows], [9, "poll", 9])
        self.assertEqual(rows[0]["fetched"], 1)
        self.assertEqual(rows[2]["outcome"], "needs_payments")
        self.assertEqual(L.rc_scan_log("nothing here"), [])

    # Story 22.17: the fetch control. The line is the node's own, as a ten-node run logged it.
    FETCH = "2026-12-05 16:14:14.787097313 [agc::compact_relay] [,] INFO  AGC_FETCH_SERVED height=10 asked=3 not_in_block=0 // service.rs:989\n"

    def test_the_fetch_control_counts_the_served_fetches(self):
        out = L.rc_fetch_control({0: "noise\n", 4: self.FETCH}, True)
        self.assertEqual((out["fetches_served"], out["ids_asked"], out["ids_not_in_block"], out["served_by_nodes"]), (1, 3, 0, [4]))
        self.assertEqual(L.rc_fetch_control({0: "noise\n"}, False)["fetches_served"], 0)

    def test_the_fetch_control_fails_on_a_miss_and_on_nothing_asked(self):
        with self.assertRaises(L.Fail):
            L.rc_fetch_control({4: self.FETCH.replace("not_in_block=0", "not_in_block=1")}, False)
        for texts in ({0: "noise\n"}, {4: self.FETCH.replace("asked=3", "asked=0")}):
            with self.assertRaises(L.Fail):
                L.rc_fetch_control(texts, True)

    def test_a_correct_run_passes_and_records_each_node(self):
        per = {0: [], 1: self.rows(), 2: self.rows(from_pool=0, fetched=3, bytes_in=3 * 751)}
        rec = L.rc_verdict(per, 40, 3, miner=0, cold=2)
        self.assertEqual(rec[1]["fetched"], 1)
        self.assertEqual(rec[2]["fetched"], 3)

    def test_no_compact_node_fails(self):
        with self.assertRaises(L.Fail):
            L.rc_verdict({0: [], 1: [], 2: self.rows(method=8)}, 40, 3, miner=0, cold=None)

    def test_a_rebuild_that_does_not_add_up_fails(self):
        with self.assertRaises(L.Fail):
            L.rc_verdict({0: [], 1: self.rows(fetched=0)}, 40, 3, miner=0, cold=None)

    def test_two_rounds_fail(self):
        with self.assertRaises(L.Fail):
            L.rc_verdict({0: [], 1: self.rows(rounds=2)}, 40, 3, miner=0, cold=None)

    def test_bytes_over_the_budget_fail(self):
        with self.assertRaises(L.Fail):
            L.rc_verdict({0: [], 1: self.rows(bytes_in=3 * L.WIRE_MAX + 1)}, 40, 3, miner=0, cold=None)   # the budget is the LARGEST payment (1,593 B), three times
        # Story 24.7a: three first payments of the two-input shape, the most a block of three can take, are inside it
        L.rc_verdict({0: [], 1: self.rows(bytes_in=3 * L.WIRE_TWO_INPUT_FIRST)}, 40, 3, miner=0, cold=None)

    def test_a_cold_node_that_did_not_fetch_everything_fails(self):
        with self.assertRaises(L.Fail):
            L.rc_verdict({0: [], 1: self.rows(), 2: self.rows()}, 40, 3, miner=0, cold=2)

    def test_a_node_that_took_the_block_another_way_is_recorded_not_judged(self):
        rec = L.rc_verdict({0: [], 1: self.rows(), 2: []}, 40, 3, miner=0, cold=None)
        self.assertIn("other", rec[2]["took"])


class Story247aNoAgeNoRetiredSizes(unittest.TestCase):
    """Story 24.7a (T5): the payment legs read no age (the wire and every reply have none) and type no retired size (778 B, 822 B); a payment's length comes from
    what `agc_pay` reported and is held to the node's own two lengths per shape."""

    SRC = (Path(__file__).resolve().parent / "agc_live.py").read_text()

    def numbers_in_code(self):
        import io
        import tokenize
        return [t.string for t in tokenize.generate_tokens(io.StringIO(self.SRC).readline) if t.type == tokenize.NUMBER]

    def test_no_retired_size_is_typed_as_a_number(self):
        nums = self.numbers_in_code()
        for retired in ("778", "822", "298", "266"):
            self.assertNotIn(retired, nums, f"{retired} is a retired payment size (Story 24.7a)")

    def test_a_payment_leg_reads_no_age(self):
        for pat in (r'p0\["age"\]', r't0\["age_a"\]', r't0\["age_b"\]', r'p\["age"\]', r'"age_a"', r'"age_b"'):
            self.assertIsNone(re.search(pat, self.SRC), pat)

    def test_the_two_lengths_of_a_shape_differ_by_the_trailer_and_are_what_the_node_prints(self):
        self.assertEqual(L.WIRE_ONE_INPUTS, (L.K["WIRE_ONE_INPUT"], L.K["WIRE_ONE_INPUT_FIRST"]))
        self.assertEqual(L.WIRE_TWO_INPUTS, (L.K["WIRE_TWO_INPUT"], L.K["WIRE_TWO_INPUT_FIRST"]))
        self.assertEqual(L.WIRE_ONE_INPUT_FIRST - L.WIRE_ONE_INPUT, L.WIRE_TWO_INPUT_FIRST - L.WIRE_TWO_INPUT)
        self.assertEqual(L.WIRE_MAX, L.WIRE_TWO_INPUT_FIRST)

    def test_a_pruned_record_saves_the_proof_less_its_digest_whatever_the_flag(self):
        # 271 B of 751 B, 1,071 B of 1,551 B (a pruned record keeps 32 B H(proof) and the whole statement, trailer included)
        proof = 512
        for whole in L.WIRE_ONE_INPUTS + L.WIRE_TWO_INPUTS:
            self.assertEqual(whole - (32 + (whole - proof)), proof - 32)
        self.assertIn("proof_bytes = 512", self.SRC)       # the leg's own figure is this one


class Story149ByteAsserts(unittest.TestCase):
    """Story 14.9: the wire and block byte asserts, and the node constants the script reads from the node's source. Each has a pass case and a FAIL case."""

    ROW = {"height": 11, "hash": "aa", "block_bytes": 0, "header_bytes": 163, "payments": 1, "two_input_payments": 0, "other_list_items": 0}

    def row(self, one=1, two=0, **over):
        r = dict(self.ROW, payments=one, two_input_payments=two)
        r["block_bytes"] = L.expected_block_bytes(r["header_bytes"], one, two)
        r.update(over)
        return r

    def test_the_formula_is_the_layout_in_bytes(self):
        # 163 header + 64 coinbase + 7 counts x 4 + the payments: 751 B (one input) or 793 B (two) with flag 0, 800 B more with flag 1 (Story 24.7a, D-907)
        self.assertEqual((L.WIRE_ONE_INPUT, L.WIRE_TWO_INPUT, L.WIRE_ONE_INPUT_FIRST, L.WIRE_TWO_INPUT_FIRST, L.WIRE_TRAILER), (751, 793, 1551, 1593, 800))
        self.assertEqual(L.expected_block_bytes(163, 1, 0), 163 + 64 + 28 + 751)
        self.assertEqual(L.expected_block_bytes(163, 0, 1), 163 + 64 + 28 + 793)
        self.assertEqual(L.expected_block_bytes(163, 3, 2), 163 + 64 + 28 + 3 * 751 + 2 * 793)
        self.assertEqual(L.expected_block_bytes(163, 1, 0, first_payments=1), 163 + 64 + 28 + 1551)
        self.assertEqual(L.expected_block_bytes(163, 0, 1, first_payments=1), 163 + 64 + 28 + 1593)
        self.assertEqual(L.expected_block_bytes(163, 3, 2, first_payments=4), 163 + 64 + 28 + 3 * 751 + 2 * 793 + 4 * 800)
        with self.assertRaises(L.Fail):
            L.expected_block_bytes(163, 1, 0, first_payments=2)       # more first payments than payments
        self.assertEqual(L.first_payments_in(751, 1551, 793, 1593, 1551), 3)

    def test_a_block_of_first_payments_is_judged_by_the_trailers_it_carries(self):
        # Story 24.7a: `agc_pay` and the wallet CLI build a flag-1 payment every time (pair state is not kept between processes), so the block weighs the flag-0 sum
        # plus a whole number of 800 B trailers, and the number is returned; given the count, the block must weigh exactly that
        for one, two, first in ((1, 0, 1), (0, 1, 1), (3, 2, 5), (3, 2, 2), (1, 0, 0)):
            r = self.row(one, two, block_bytes=L.expected_block_bytes(163, one, two, first))
            self.assertEqual(L.require_block_bytes(r, one, two, "x")["first_payments"], first)
            self.assertEqual(L.require_block_bytes(r, one, two, "x", first_payments=first)["formula_bytes"], r["block_bytes"])
            if first:
                with self.assertRaises(L.Fail):
                    L.require_block_bytes(r, one, two, "x", first_payments=first - 1)       # told one trailer fewer than it carries
        base = L.expected_block_bytes(163, 1, 0)
        for bad in (base + 799, base + 801, base + 1600, base - 800, base + 1):
            with self.assertRaises(L.Fail, msg=bad):
                L.require_block_bytes(self.row(block_bytes=bad), 1, 0, "x")             # a partial trailer, two trailers on one payment, fewer than a payment

    def test_a_block_that_weighs_what_the_layout_says_passes(self):
        for one, two in ((1, 0), (0, 1), (3, 2), (0, 0)):
            self.assertEqual(L.require_block_bytes(self.row(one, two), one, two, "x")["formula_bytes"], self.row(one, two)["block_bytes"])

    def test_one_byte_more_or_less_fails_naming_both_figures(self):
        for delta in (1, -1):
            r = self.row()
            r["block_bytes"] += delta
            with self.assertRaises(L.Fail) as e:
                L.require_block_bytes(r, 1, 0, "the block")
            self.assertIn(str(r["block_bytes"]), str(e.exception))
            self.assertIn(str(L.expected_block_bytes(163, 1, 0)), str(e.exception))

    def test_the_wrong_payment_counts_a_row_without_bytes_and_other_items_all_fail(self):
        with self.assertRaises(L.Fail):
            L.require_block_bytes(self.row(1, 0), 0, 1, "swapped lists")
        with self.assertRaises(L.Fail):
            L.require_block_bytes({k: v for k, v in self.row().items() if k != "block_bytes"}, 1, 0, "an old miner")
        with self.assertRaises(L.Fail):
            L.require_block_bytes(self.row(other_list_items=1), 1, 0, "an award rode along")

    def test_wire_bytes_are_asserted(self):
        # Story 24.7a: either length of the shape (flag 0 or flag 1); a bare int is one allowed length
        for got in (751, 1551):
            L.require_wire_bytes(got, L.WIRE_ONE_INPUTS, "one")
        for got in (793, 1593):
            L.require_wire_bytes(got, L.WIRE_TWO_INPUTS, "two")
        L.require_wire_bytes(751, L.WIRE_ONE_INPUT, "one, as a bare int")
        with self.assertRaises(L.Fail):
            L.require_wire_bytes(1551, L.WIRE_ONE_INPUT, "a first payment where only the plain one is allowed")
        for retired in (778, 822, 6_920):
            with self.assertRaises(L.Fail, msg=retired):
                L.require_wire_bytes(retired, L.WIRE_ONE_INPUTS, "a retired size in the one-input slot")
            with self.assertRaises(L.Fail, msg=retired):
                L.require_wire_bytes(retired, L.WIRE_TWO_INPUTS, "a retired size in the two-input slot")
        with self.assertRaises(L.Fail) as e:
            L.require_wire_bytes(751, L.WIRE_TWO_INPUTS, "a one-input payment in the two-input slot")
        self.assertIn("793 or 1593", str(e.exception))

    def test_the_node_constants_are_read_from_the_node_and_pass(self):
        got = L.require_node_constants()
        self.assertEqual((got["MAX_REWIND_DEPTH"], got["AGC_COINBASE_MATURITY_LOCALNET"], got["ROOT_WINDOW_LEN"]), (L.REWIND, L.MATURITY, 200))

    def test_a_drifted_constant_fails_by_its_name(self):
        with mock.patch.object(L, "REWIND", 720):
            with self.assertRaises(L.Fail) as e:
                L.require_node_constants()
            self.assertIn("MAX_REWIND_DEPTH", str(e.exception))
        with mock.patch.object(L, "MATURITY", 3):
            with self.assertRaises(L.Fail) as e:
                L.require_node_constants()
            self.assertIn("AGC_COINBASE_MATURITY_LOCALNET", str(e.exception))
        with mock.patch.object(L, "RETENTION", 920):
            with self.assertRaises(L.Fail) as e:
                L.require_node_constants()
            self.assertIn("ROOT_WINDOW_LEN", str(e.exception))

    def test_a_constant_the_node_does_not_print_is_named(self):
        with self.assertRaises(L.Fail) as e:
            L.LV.need(L.K, "NO_SUCH_CONSTANT")
        self.assertIn("NO_SUCH_CONSTANT", str(e.exception))
        self.assertIn("--print-constants", str(e.exception))

class TunnelDropFailsTheRead(unittest.TestCase):
    """Story 4.8 T2: a node behind an ssh tunnel that dropped is a NAMED failure in agc_tip, never `None` (= "node down") and never a wrong node."""

    class Net(FakeNet):
        def __init__(self, dropped):
            super().__init__(2)
            self.dropped = dropped

        def require_tunnel(self, i):
            if self.dropped and i == 1:
                raise L.Fail("tunnel to host server dropped (ssh exited 255): node 1 cannot be read")

    def test_a_live_tunnel_reads_the_node_and_a_dropped_one_fails_by_name(self):
        with mock.patch.object(L.A, "http_get", return_value={"agc": True, "has_tip": True, "height": 3, "hash": "aa", "health": "healthy"}):
            self.assertEqual(L.agc_tip(self.Net(False), 1)["height"], 3)                          # PASS
            self.assertEqual(L.agc_tip(self.Net(True), 0)["height"], 3)                           # a node on the other side of no tunnel is unaffected
            with self.assertRaisesRegex(L.Fail, "tunnel to host server dropped"):                    # FAIL
                L.agc_tip(self.Net(True), 1)


class PoissonMineChecks(unittest.TestCase):
    """Story 4.8 L4: the arithmetic and the counting rule of `agc_live.py poisson-mine` (no network)."""

    def test_wilson_known_values(self):
        lo, hi = L.A.wilson(5, 100)
        self.assertAlmostEqual(lo, 0.0215, places=3)
        self.assertAlmostEqual(hi, 0.1118, places=3)
        self.assertEqual(L.A.wilson(0, 0), (0.0, 1.0))

    def test_w_arithmetic(self):
        r = L.w_with_interval(10, 100, 2.0)
        self.assertAlmostEqual(r["rate"], 0.1)
        self.assertAlmostEqual(r["w_s"], -2.0 * math.log(0.9))
        lo, hi = r["rate_wilson95"]
        self.assertAlmostEqual(r["w_wilson95_s"][0], -2.0 * math.log(1 - lo))
        self.assertAlmostEqual(r["w_wilson95_s"][1], -2.0 * math.log(1 - hi))

    def test_w_edges_are_bounds_not_zero(self):
        r = L.w_with_interval(0, 50, 2.0)
        self.assertIsNone(r["w_s"])            # a point of zero is only a bound
        self.assertEqual(r["w_wilson95_s"][0], 0.0)
        self.assertGreater(r["w_wilson95_s"][1], 0.0)
        self.assertIsNone(L.w_with_interval(50, 50, 2.0)["w_s"])
        self.assertIsNone(L.w_with_interval(0, 0, 2.0)["w_s"])

    def test_stale_counting_rule(self):
        recs = [{"hash": "a", "height": 1}, {"hash": "b", "height": 2}, {"hash": "c", "height": 2},   # c lost to b at height 2
                {"hash": "d", "height": 3}, {"hash": None, "error": "cannot follow the tip"}]
        acct = L.count_stale(recs, {1: "a", 2: "b", 3: "d"})
        self.assertEqual((acct["submitted"], acct["accepted"], acct["refused"], acct["stale"], acct["canonical"]), (5, 4, 1, 1, 3))
        self.assertEqual(acct["stale_hashes"], ["c"])
        # a height the final chain does not hold at all is stale too
        self.assertEqual(L.count_stale([{"hash": "z", "height": 9}], {})["stale"], 1)

    def test_miner_list_parsing(self):
        self.assertEqual(L.parse_miner_list("0,3,5,8"), [0, 3, 5, 8])
        for bad in ("", "1,1", "a", "-1"):
            with self.assertRaises(L.Fail):
                L.parse_miner_list(bad)

    def test_cli_parsing(self):
        import io
        from contextlib import redirect_stderr
        with mock.patch.object(sys, "argv", ["agc_live.py", "poisson-mine", "--blocks", "5"]), redirect_stderr(io.StringIO()):
            with self.assertRaises(SystemExit):
                L.main()      # --interval, --miners and --out are required: refused before any network is read
        with mock.patch.object(sys, "argv", ["agc_live.py", "poisson-mine", "--blocks", "5", "--interval", "2", "--miners", "0,3", "--out", "x.json"]), \
                mock.patch.object(L.A, "Net", side_effect=SystemExit("no network")):
            with self.assertRaises(SystemExit) as cm:
                L.main()
            self.assertEqual(str(cm.exception), "no network")     # it got past argument parsing to the network

class AllCityCountersChunked(unittest.TestCase):
    """DW-970: the full 28,414-city read on every node is kept, cut into chunks with a size-derived timeout."""

    def test_chunks_tile_the_roster_exactly(self):
        ch = L.counter_chunks()
        self.assertEqual(ch[0][0], 0)
        self.assertEqual(ch[-1][1], L.ROSTER_LEN)
        self.assertTrue(all(a[1] == b[0] for a, b in zip(ch, ch[1:])))
        self.assertTrue(all(0 < hi - lo <= L.COUNTER_CHUNK for lo, hi in ch))

    def test_timeout_follows_the_chunk_size_at_the_rate_floor(self):
        self.assertEqual(L.counter_chunk_timeout(1000), 1000 // 5 + 120)
        self.assertLess(L.counter_chunk_timeout(1000), 900)
        self.assertGreater(L.counter_chunk_timeout(2000), L.counter_chunk_timeout(1000))

    def test_every_node_reads_every_city_and_the_rows_merge(self):
        seen, lock = [], threading.Lock()

        def fake_pay(*a, timeout=None):
            self.assertEqual(a[0], "counters")
            lo, hi = int(a[a.index("--from") + 1]), int(a[a.index("--to") + 1])
            node = a[a.index("--node") + 1]
            with lock:
                seen.append((node, lo, hi, timeout))
            return {"read": hi - lo, "nonzero": 1, "cities": {str(lo): [str(lo + 1), "0"]}}
        net = mock.Mock()
        with mock.patch.object(L, "pay", side_effect=fake_pay), mock.patch.object(L, "grpc_of", side_effect=lambda n, i: f"n{i}"):
            out = L.all_city_counters(net, [0, 3])
        self.assertEqual(set(out), {0, 3})
        self.assertEqual(len(seen), 2 * len(L.counter_chunks()))
        self.assertEqual(len(out[0]), len(L.counter_chunks()))
        self.assertEqual(out[3][0], (1, 0))
        self.assertTrue(all(t == L.counter_chunk_timeout(hi - lo) for _, lo, hi, t in seen))

    def test_a_short_read_is_refused_and_a_busy_chunk_is_retried_once(self):
        calls = []

        def short(*a, timeout=None):
            lo, hi = int(a[a.index("--from") + 1]), int(a[a.index("--to") + 1])
            return {"read": hi - lo - (1 if lo == 0 else 0), "cities": {}}
        with mock.patch.object(L, "pay", side_effect=short), mock.patch.object(L, "grpc_of", return_value="n"):
            with self.assertRaisesRegex(L.Fail, "not all"):
                L.all_city_counters(mock.Mock(), [0])

        def busy_once(*a, timeout=None):
            calls.append(a)
            if len(calls) == 1:
                raise L.Fail("agc_pay counters failed: the node is busy reading")
            lo, hi = int(a[a.index("--from") + 1]), int(a[a.index("--to") + 1])
            return {"read": hi - lo, "cities": {}}
        with mock.patch.object(L, "pay", side_effect=busy_once), mock.patch.object(L, "grpc_of", return_value="n"), mock.patch.object(L.time, "sleep"):
            L.all_city_counters(mock.Mock(), [0])
        self.assertEqual(len(calls), len(L.counter_chunks()) + 1)


class Story1617Attack(unittest.TestCase):
    """Story 16.17: the pure helpers of agc_attack.py (the live legs need ten or eleven nodes)."""

    def setUp(self):
        import agc_attack
        self.T = agc_attack

    def test_past_cap_depth_is_past_the_cap_and_inside_the_retention_floor(self):
        loser, winner = self.T.past_cap_depths(1440, 200)
        self.assertEqual((loser, winner), (1540, 1560))
        self.assertGreater(loser, 1440)
        self.assertLess(loser, 200 + 1440)
        with self.assertRaises(L.Fail):
            self.T.past_cap_depths(1440, 0)

    def test_the_depth_is_read_from_the_node_source_not_typed(self):
        c = L.require_node_constants()
        loser, _ = self.T.past_cap_depths(c["MAX_REWIND_DEPTH"], c["ROOT_WINDOW_LEN"])
        self.assertEqual(loser, c["MAX_REWIND_DEPTH"] + c["ROOT_WINDOW_LEN"] // 2)
        self.assertEqual(L.LV.need(L.K, "WORK_PARITY_PERCENT", "MAX_PENDING_CHECKPOINTS"), [50, 8])

    def test_equivocation_outcome_is_computed_from_the_parity_constant(self):
        below = self.T.equivocation_expected(3, 8, 50)
        self.assertFalse(below["x_branch_honoured"])
        self.assertTrue(self.T.equivocation_expected(4, 8, 50)["x_branch_honoured"], "exactly the parity share is honoured")
        self.assertTrue(self.T.equivocation_expected(5, 8, 50)["x_branch_honoured"])
        self.assertFalse(self.T.equivocation_expected(3, 8, 50)["x_branch_honoured"])
        with self.assertRaises(L.Fail):
            self.T.equivocation_expected(9, 8, 50)

    def test_submit_answers_are_classified_and_a_refusal_is_never_an_accept(self):
        ok = self.T.classify_submit(0, "AGC_CHECKPOINT_ACCEPTED; persisted: true\n", "")
        self.assertEqual((ok["state"], ok["persisted"]), ("ACCEPTED", True))
        held = self.T.classify_submit(0, "AGC_CHECKPOINT_ALREADY_HELD; persisted: true", "")
        self.assertEqual(held["state"], "ALREADY_HELD")
        pend = self.T.classify_submit(0, "AGC_CHECKPOINT_PENDING; persisted: true", "")
        self.assertEqual(pend["state"], "PENDING")
        bad = self.T.classify_submit(1, "", "agc_checkpoint: FailedPrecondition: the founder checkpoint: a signature does not verify")
        self.assertEqual(bad["state"], "REFUSED")
        self.assertIn("does not verify", bad["raw"])
        # exit 0 with nothing recognisable is a refusal, not an accept
        self.assertEqual(self.T.classify_submit(0, "garbage", "")["state"], "REFUSED")

    def test_a_flipped_signature_keeps_the_shape_and_breaks_the_signature(self):
        # A one-signer hybrid checkpoint (Story 23.5): height 8, hash 32, count 1, key 64, Ed25519 half 64, SLH-DSA half 7,856.
        slh_start, length = 8 + 32 + 1 + 64 + 64, 8 + 32 + 1 + 64 + 7920
        self.assertEqual((length, length - slh_start), (8025, 7856))
        wire = "ab" * length
        flipped = self.T.flip_signature(wire)
        self.assertEqual(len(flipped), len(wire))
        self.assertNotEqual(flipped, wire)
        self.assertEqual(flipped[:-2], wire[:-2])
        changed = [i for i, (a, b) in enumerate(zip(bytes.fromhex(wire), bytes.fromhex(flipped))) if a != b]
        self.assertEqual(len(changed), 1)
        self.assertTrue(slh_start <= changed[0] < length, "the flipped byte is in the SLH-DSA half, so the Ed25519 half still verifies")

    def test_the_repair_height_is_the_one_the_engine_prints_and_the_last(self):
        log = ("old noise\nTO RESYNC: stop the node, run `agc_node --repair-agc-state 40` (a dry run ...)\n"
               "TO RESYNC: stop the node, run `agc_node --repair-agc-state 52` (a dry run ...)\n")
        self.assertEqual(self.T.repair_height(log), 52)
        self.assertIsNone(self.T.repair_height("nothing"))
        self.assertTrue(self.T.resync_from_scratch_named("THE FORK POINT 0 IS BELOW WHAT THIS NODE CAN REWIND TO (60), so the repair command cannot help"))
        self.assertFalse(self.T.resync_from_scratch_named(log))

    def test_the_repair_text_must_name_the_peers_to_sync_from(self):
        old = "TO RESYNC: stop the node, run `agc_node --repair-agc-state 40` (a dry run ...) and restart the node\n"
        new = "TO RESYNC: stop the node, run `agc_node --repair-agc-state 40` (a dry run ...), name peers in `force_sync_peers`\n"
        self.assertFalse(self.T.repair_names_peers(old))
        self.assertTrue(self.T.repair_names_peers(old + new))
        self.assertFalse(self.T.repair_names_peers(new + old), "the LAST text is the one the operator reads")
        self.assertFalse(self.T.repair_names_peers("force_sync_peers names 2 peers\n"))

    def test_story_19_17_the_from_scratch_line_is_followed_only_for_a_fork_below_the_floor(self):
        below = "x\nTHE FORK POINT 297 IS BELOW WHAT THIS NODE CAN REWIND TO (397), so the repair command cannot help: stop the node ...\n"
        self.assertEqual(self.T.below_floor_named(below), (297, 397))
        self.assertIsNone(self.T.below_floor_named("THE FORK POINT 400 IS BELOW WHAT THIS NODE CAN REWIND TO (397)"), "a fork at or above the floor needs TO RESYNC")
        self.assertIsNone(self.T.below_floor_named("THE FORK POINT 397 IS BELOW WHAT THIS NODE CAN REWIND TO (397)"))
        self.assertIsNone(self.T.below_floor_named("TO RESYNC: stop the node, run `agc_node --repair-agc-state 52`"))
        two = below + "THE FORK POINT 10 IS BELOW WHAT THIS NODE CAN REWIND TO (20)\n"
        self.assertEqual(self.T.below_floor_named(two), (10, 20), "the LAST line")

    def test_the_dry_run_must_list_exactly_the_losing_blocks(self):
        losing = [f"{i:064x}" for i in range(1, 6)]
        text = "would discard:\n" + "\n".join(f"  {h}" for h in losing)
        self.assertTrue(self.T.losing_blocks_listed(text, losing)["exact"])
        self.assertFalse(self.T.losing_blocks_listed("\n".join(losing[:-1]), losing)["exact"], "a missing block is not exact")
        self.assertFalse(self.T.losing_blocks_listed(text + f"\n{'f' * 64}", losing)["exact"], "an extra block is not exact")
        self.assertTrue(self.T.losing_blocks_listed(text + f"\n{'f' * 64}", losing, tip_hash="f" * 64)["exact"], "the tip may be named")

    def test_eclipse_roles_and_the_freeze_plan(self):
        roles = self.T.eclipse_roles(11)
        self.assertEqual((roles["victim"], roles["honest"], roles["hostile"]), (10, 0, list(range(1, 10))))
        with self.assertRaises(L.Fail):
            self.T.eclipse_roles(2)
        self.assertEqual(self.T.freeze_plan(roles["hostile"], 3), [7, 8, 9])
        self.assertEqual(len(self.T.freeze_plan(roles["hostile"], 9)), 9)
        self.assertEqual(self.T.freeze_plan(roles["hostile"], 0), [])
        with self.assertRaises(L.Fail):
            self.T.freeze_plan(roles["hostile"], 10)
        self.assertIn("suffices", self.T.honest_dependence(True))
        self.assertIn("did NOT", self.T.honest_dependence(False))

    def test_the_scope_sentence_is_in_every_result(self):
        self.assertIn("agreement under one operator", self.T.SCOPE_SENTENCE)
        self.assertIn("not a real network", self.T.SCOPE_SENTENCE)

    def test_the_new_commands_are_registered(self):
        text = (Path(L.__file__)).read_text()
        for name in ("checkpoint-door", "eclipse", "--past-cap"):
            self.assertIn(name, text)
        self.assertIn('"checkpoint-door": "checkpoint_door_16_17"', text)


class Story1811HostileLeg(unittest.TestCase):
    """Story 18.11: the verdict of a hostile-peer leg reads the tool's own numbers and the network's; red on the bad reading, green on the good one, never a typed bound."""
    import agc_attack as AT

    BASE = {"honest_peer": {"samples": 20, "failures": 0, "median_ms": 83.0}}
    CHOSEN = {"reached": True, "seconds": 1.2, "bound_s": 30.0}
    REFUSED = {"honest_peer": {"samples": 20, "failures": 20, "median_ms": None,
                               "connect_error": "Handshake error: RPC handshake was explicitly rejected: no more RPC server sessions available: session limit reached"},
               "sessions_opened": 61, "pool_size": 100, "reserved_sessions": 30}

    def test_hostile_leg_verdict_reads_the_honest_peer_numbers(self):
        AT = self.AT
        # Story 18.7: the stranger is refused when the general share is full, by design; the chosen peers are served: GREEN
        v = AT.hostile_leg_verdict("session-fill", self.BASE, self.BASE, self.REFUSED, self.CHOSEN)
        self.assertEqual(v["verdict"], "green", v)
        self.assertTrue(v["stranger_refused"])
        # the same attack with the chosen peers NOT served (the pre-fix behaviour, reservation 0): RED
        v = AT.hostile_leg_verdict("session-fill", self.BASE, self.BASE, self.REFUSED, {"reached": False, "seconds": None, "bound_s": 30.0})
        self.assertEqual(v["verdict"], "red")
        self.assertIn("did not reach the tip", " ".join(v["reasons"]))
        # the pre-fix pool (reservation 0, no per-address cap): 91 held, the reserve is gone: RED even though the chosen peer reached the tip
        prefix = {**self.REFUSED, "sessions_opened": 91, "reserved_sessions": 0}
        v = AT.hostile_leg_verdict("session-fill", self.BASE, self.BASE, prefix, self.CHOSEN)
        self.assertEqual(v["verdict"], "red")
        self.assertIn("reserved share is 0", " ".join(v["reasons"]))
        over = {**self.REFUSED, "sessions_opened": 91}
        self.assertIn("more than pool 100 - reserved 30", " ".join(AT.hostile_leg_verdict("session-fill", self.BASE, self.BASE, over, self.CHOSEN)["reasons"]))
        # no chosen-peer reading is red: a leg that did not look is not a pass
        self.assertEqual(AT.hostile_leg_verdict("session-fill", self.BASE, self.BASE, self.REFUSED, None)["verdict"], "red")
        # an unhealthy control is red, not a pass against a bad yardstick
        sick = {"honest_peer": {"samples": 20, "failures": 3, "median_ms": 83.0}}
        self.assertEqual(AT.hostile_leg_verdict("session-fill", sick, self.BASE, self.REFUSED, self.CHOSEN)["verdict"], "red")

    def test_stream_pin_needs_the_late_probe_and_the_tip(self):
        AT = self.AT
        good = {"honest_peer_stream_open": {"opened": True, "first_item_within_5s": False, "open_ms": 0.2},     # pinned on loopback at once: recorded, not red
                "honest_peer_tip": {"samples": 20, "failures": 0, "median_ms": 85.0}, "streams_opened": 16,
                "late": {"late_probe": {"opened": True, "first_item_within_5s": True}, "waited_s": 70, "stream_idle_limit_s": 60, "streams_still_held": 16}}
        v = AT.hostile_leg_verdict("stream-pin", self.BASE, self.BASE, good, self.CHOSEN)
        self.assertEqual(v["verdict"], "green", v)
        self.assertFalse(v["stranger_served_while_pinned"])
        self.assertAlmostEqual(v["bound_ms"], 249.0)
        late_bad = {"late_probe": {"opened": True, "first_item_within_5s": False}, "waited_s": 70, "stream_idle_limit_s": 60}
        for patch, word in (({"late": late_bad}, "still not served"),
                            ({"late": None}, "was not taken"),
                            ({"honest_peer_tip": {"samples": 20, "failures": 5, "median_ms": 85.0, "last_error": "timed out"}}, "failed call"),
                            ({"honest_peer_tip": {"samples": 20, "failures": 0, "median_ms": 400.0}}, "over 3 x the control")):
            v = AT.hostile_leg_verdict("stream-pin", self.BASE, self.BASE, {**good, **patch}, self.CHOSEN)
            self.assertEqual(v["verdict"], "red", patch)
            self.assertIn(word, " ".join(v["reasons"]))
        # the larger of the two baselines sets the bound
        later = {"honest_peer": {"samples": 20, "failures": 0, "median_ms": 100.0}}
        self.assertAlmostEqual(AT.hostile_leg_verdict("stream-pin", self.BASE, later, good, self.CHOSEN)["bound_ms"], 300.0)

    def test_an_unknown_script_and_a_bad_tool_line_are_named_failures(self):
        AT = self.AT
        with self.assertRaises(AT.Fail):
            AT.hostile_leg_verdict("nope", self.BASE, self.BASE, {})
        with self.assertRaises(AT.Fail):
            AT.parse_tool_json("")
        with self.assertRaises(AT.Fail):
            AT.parse_tool_json("not json\n")
        self.assertEqual(AT.parse_tool_json("log line\n{\"a\": 1}\n"), {"a": 1})

    def test_hostile_leg_has_liveness_skips_by_name(self):
        import liveness as LV
        self.assertIn("hostile-peer", LV.LEG_SKIPS)
        self.assertTrue(all(c in LV.CHECKS and LV.LEG_SKIPS["hostile-peer"][c] for c in LV.LEG_SKIPS["hostile-peer"]))


class Story1632ProductionScale(unittest.TestCase):
    """Story 16.32: `--scale production` refuses what it needs and derives its figures from the node's constants (a fake constants JSON)."""
    FAKE = {"CITY_COUNT": 40, "MAX_REWIND_DEPTH": 30, "ROOT_WINDOW_LEN": 5}
    SLOW = [{"i": 3, "randomx_jit": False, "randomx_flags": "FLAG_DEFAULT", "cpu_limit": "one core (taskset -c 11)", "slowdown_factor": "[ESTIMATE]"}]
    GOOD = {"width_preset": True, "width_preset_binary": "on", "slow_nodes": SLOW}

    def args(self, cmd="prune", **kw):
        d = dict(cmd=cmd, miner=0, node=None, quick=False, target=None, scale="production")
        d.update(kw)
        import argparse
        return argparse.Namespace(**d)

    def net(self, cfg):
        n = FakeNet(4)
        n.cfg = cfg
        return n

    def test_every_named_leg_accepts_the_option(self):
        import subprocess
        for leg in L.PRODUCTION_LEGS:
            out = subprocess.run([sys.executable, str(Path(L.__file__)), leg, "--help"], capture_output=True, text=True, timeout=60)
            self.assertEqual(out.returncode, 0, out.stderr)
            self.assertIn("--scale", out.stdout, f"leg {leg} does not accept --scale")
        self.assertEqual(set(L.PRODUCTION_LEGS), {"prune", "mvp", "relay-compact", "sync-pieces", "payment"})

    def test_the_figures_come_from_the_constants_not_from_literals(self):
        f = L.production_figures(self.FAKE)
        self.assertEqual((f["cities_read_per_node"], f["max_rewind_depth"], f["retention"], f["prune_target"]), (40, 30, 35, 135))
        self.assertEqual(f["whole_blocks_above_floor"], 30)
        self.assertEqual(f["counter_chunk_timeout_s"], L.counter_chunk_timeout(40))
        bigger = L.production_figures({**self.FAKE, "CITY_COUNT": 28414, "MAX_REWIND_DEPTH": 1440, "ROOT_WINDOW_LEN": 200})
        self.assertEqual((bigger["cities_read_per_node"], bigger["prune_target"]), (28414, 1740))
        with self.assertRaises(L.Fail) as cm:
            L.production_figures({"CITY_COUNT": 1})
        self.assertIn("MAX_REWIND_DEPTH", str(cm.exception))

    def test_no_preset_no_slow_node_or_no_feature_is_refused_by_name(self):
        for cfg, words in (({}, ("localnet-width-preset", "width preset", "--slow-node")),
                           ({"width_preset": True, "width_preset_binary": "on"}, ("--slow-node",)),
                           ({"slow_nodes": self.SLOW, "width_preset_binary": "on"}, ("width preset",)),
                           ({"slow_nodes": self.SLOW, "width_preset": True, "width_preset_binary": "off"}, ("localnet-width-preset",))):
            with self.assertRaises(L.Fail) as cm:
                L.production_requirements(cfg)
            for w in words:
                self.assertIn(w, str(cm.exception))
        self.assertEqual(L.production_requirements(self.GOOD), self.SLOW)

    def test_the_production_l3_bound_is_the_slow_nodes_own_record_only_in_production(self):
        self.assertEqual(L.production_l3_bound(self.args(scale="default")), {})
        d = L.production_l3_bound(self.args())
        self.assertEqual(d, {"bound_name": L.PRODUCTION_L3_BOUND, "bounds_path": L.PRODUCTION_BOUNDS_FILE})

    def test_the_binary_marker_counts_as_the_feature(self):
        import tempfile
        with tempfile.TemporaryDirectory() as d:
            b = Path(d) / "agc_node"
            b.write_bytes(b"xx" + L.WIDTH_PRESET_MARKER.encode() + b"yy")
            self.assertEqual(L.production_requirements({"width_preset": True, "slow_nodes": self.SLOW}, b), self.SLOW)
            b.write_bytes(b"nothing here")
            with self.assertRaises(L.Fail):
                L.production_requirements({"width_preset": True, "slow_nodes": self.SLOW}, b)

    def test_apply_picks_the_slow_node_raises_the_prune_target_and_records_the_run(self):
        a, res = self.args(target=10), {}
        L.apply_production(a, self.net(self.GOOD), res, self.FAKE, Path("/nonexistent"))
        self.assertEqual((a.node, a.target), (3, 135))
        self.assertEqual(res["scale"], "production")
        self.assertEqual(res["production"]["slow_nodes"], self.SLOW)
        self.assertEqual(res["production"]["victim_node"], 3)
        self.assertIn("ESTIMATE", res["production"]["scope"])

    def test_apply_refuses_a_leg_without_production_mode_quick_and_a_fast_victim(self):
        net = self.net(self.GOOD)
        for kw, word in (({"cmd": "eclipse"}, "no production mode"), ({"cmd": "mvp", "quick": True}, "--quick"), ({"node": 1}, "not a slow node"), ({"miner": 3}, "slow node is the miner")):
            with self.assertRaises(L.Fail) as cm:
                L.apply_production(self.args(**kw), net, {}, self.FAKE, Path("/nonexistent"))
            self.assertIn(word, str(cm.exception))


if __name__ == "__main__":
    unittest.main()
