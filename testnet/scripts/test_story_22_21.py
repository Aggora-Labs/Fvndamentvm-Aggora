"""Story 22.21: the comparer's offline tests (no network, no binary). `python3 -m unittest testnet/scripts/test_story_22_21.py`.

They are the PASS LINES of the story written as tests BEFORE the first live run, with their negative controls: a planted difference in one request must be
reported, and two identical logs must not report anything. `[CANDIDATE]`; nothing clears I-9.
"""
import importlib.util
import json
import tempfile
import unittest
from pathlib import Path

_spec = importlib.util.spec_from_file_location("wallet_requests_compare", Path(__file__).resolve().parent / "wallet_requests_compare.py")
C = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(C)


def line(seq, method, sha="aa" * 32, size=40, mono=0):
    return {"seq": seq, "method": method, "mono_us": mono, "wall_unix_ms": 0, "request_bytes": size, "request_sha256": sha, "reply_bytes": 10, "code": "Ok"}


def run(spec, start=0, gap=1000):
    """spec: [(method, sha, size)] -> lines with a constant gap."""
    return [line(i, m, sha, size, start + i * gap) for i, (m, sha, size) in enumerate(spec)]


SCAN = [
    ("GetAgcPublicNotes", "01" * 32, 4),
    ("GetAgcPublicNotes", "02" * 32, 6),
    ("GetAgcEncryptedOutputs", "03" * 32, 8),
    ("GetAgcCiphertexts", "04" * 32, 70),
    ("GetAgcHeaderRange", "05" * 32, 6),
]


class Comparer(unittest.TestCase):
    def test_story_22_21_identical_logs_hold_p1_and_nothing_separates(self):
        a, b = run(SCAN), run(SCAN)
        self.assertEqual(C.compare(a, b), {"ok": True, "problems": [], "requests": [5, 5]})
        t = C.timing([a, a, a], [b, b, b], [a, a, a])
        self.assertEqual((t["separating_count"], t["control_separates"], t["void"]), (0, [], False))

    def test_story_22_21_one_flipped_hash_of_a_same_request_is_reported_with_its_index_and_method(self):
        a = run(SCAN)
        spec = list(SCAN)
        spec[3] = ("GetAgcCiphertexts", "ff" * 32, 70)
        r = C.compare(a, run(spec))
        self.assertFalse(r["ok"])
        self.assertEqual(len(r["problems"]), 1)
        self.assertIn("index 3", r["problems"][0])
        self.assertIn("GetAgcCiphertexts", r["problems"][0])
        # a different SIZE of a SAME request is reported too
        spec[3] = ("GetAgcCiphertexts", "04" * 32, 71)
        self.assertFalse(C.compare(a, run(spec))["ok"])

    def test_story_22_21_an_own_request_may_differ_in_bytes_not_in_size(self):
        base = [("GetAgcPublicNotes", "01" * 32, 4), ("GetAgcPaymentStatus", "10" * 32, 900), ("SubmitAgcPayment", "11" * 32, 893)]
        same_size_other_bytes = [("GetAgcPublicNotes", "01" * 32, 4), ("GetAgcPaymentStatus", "20" * 32, 900), ("SubmitAgcPayment", "21" * 32, 893)]
        self.assertTrue(C.compare(run(base), run(same_size_other_bytes))["ok"])
        other_size = [("GetAgcPublicNotes", "01" * 32, 4), ("GetAgcPaymentStatus", "20" * 32, 900), ("SubmitAgcPayment", "21" * 32, 1_493)]
        r = C.compare(run(base), run(other_size))
        self.assertFalse(r["ok"])
        self.assertIn("SubmitAgcPayment", r["problems"][0])
        self.assertIn("SIZE", r["problems"][0])

    def test_story_22_21_a_different_method_sequence_is_reported(self):
        a = run(SCAN)
        swapped = list(SCAN)
        swapped[2], swapped[3] = swapped[3], swapped[2]
        r = C.compare(a, run(swapped))
        self.assertFalse(r["ok"])
        self.assertIn("method sequence differs at index 2", r["problems"][0])
        shorter = C.compare(a, run(SCAN[:4]))
        self.assertFalse(shorter["ok"])
        self.assertIn("length", shorter["problems"][0])

    def test_story_22_21_an_unlisted_method_fails_the_report_by_name(self):
        spec = SCAN + [("GetAgcFoundation", "06" * 32, 2)]
        r = C.compare(run(spec), run(spec))
        self.assertFalse(r["ok"])
        self.assertEqual(r["problems"], ["unlisted method GetAgcFoundation"])
        out = C.analyze({"A": [run(spec)], "B": [run(spec)], "Aprime": [run(spec)]})
        self.assertEqual(out["unlisted"], ["GetAgcFoundation"])
        # every method the table lists carries a class and a reason
        for method, (cls, why) in C.REQUEST_CLASSES.items():
            self.assertIn(cls, (C.SAME, C.OWN, C.SIZE), method)
            self.assertTrue(why, method)

    def test_story_22_21_timing_separates_exactly_the_index_the_shift_is_at(self):
        n = len(SCAN)
        # five runs of A with gaps in [900, 1100]; B equal except that gap index 3 (before request 4) is 5,000 us above A's top.
        def runs_of(base_gap, bump_at=None, bump=0, count=5):
            out = []
            for k in range(count):
                mono, rows = 0, []
                for i in range(n):
                    if i > 0:
                        mono += base_gap + 50 * (k - 2) + (bump if bump_at == i - 1 else 0)
                    rows.append(line(i, SCAN[i][0], SCAN[i][1], SCAN[i][2], mono))
                out.append(rows)
            return out

        a, a2 = runs_of(1000), runs_of(1000)
        none = C.timing(a, runs_of(1000), a2)
        self.assertEqual((none["indices"], none["separating"], none["void"]), (n - 1, [], False))
        shifted = C.timing(a, runs_of(1000, bump_at=3, bump=5_000), a2)
        self.assertEqual(shifted["separating"], [3])
        self.assertFalse(shifted["void"])
        self.assertGreater(shifted["elapsed_ratio_a_to_b"], 0)
        self.assertLess(shifted["elapsed_ratio_a_to_b"], 1)
        # the same shift in the CONTROL voids the figure of the command
        voided = C.timing(a, runs_of(1000), runs_of(1000, bump_at=3, bump=5_000))
        self.assertTrue(voided["void"])
        self.assertEqual(voided["control_separates"], [3])
        self.assertIsNone(voided["figure"])

    def test_story_22_21_read_record_reads_by_seq_and_refuses_a_gap_a_step_back_and_reports_a_cut(self):
        with tempfile.TemporaryDirectory() as d:
            def write(rows, tail=""):
                p = Path(d) / "r.jsonl"
                p.write_text("".join(json.dumps(r) + "\n" for r in rows) + tail)
                return p

            rows = run(SCAN)
            got = C.read_record(write(rows), since_seq=2)
            self.assertEqual([r["seq"] for r in got], [2, 3, 4])
            self.assertEqual((got.total, got.truncated, got.partial_tail), (5, False, False))
            gap = [rows[0], rows[1], rows[3]]
            with self.assertRaises(C.RecordError):
                C.read_record(write(gap))
            back = [rows[0], rows[1], rows[0]]
            with self.assertRaises(C.RecordError):
                C.read_record(write(back))
            # a request still being written (no newline) is left out, not read as a run
            partial = C.read_record(write(rows[:2], tail='{"seq": 2, "meth'))
            self.assertEqual((partial.total, partial.partial_tail), (2, True))
            # a file cut at the node's cap is reported
            full = [line(i, "GetAgcPublicNotes", mono=i) for i in range(C.MAX_RECORDED_REQUESTS)]
            cut = C.read_record(write(full), since_seq=C.MAX_RECORDED_REQUESTS - 2)
            self.assertTrue(cut.truncated)
            self.assertEqual(len(cut), 2)

    def test_story_22_21_p3_a_first_window_that_differs_passes_and_a_difference_after_a_common_window_fails(self):
        a = run(SCAN)
        # C: its first request names another window; the rest is A's
        first_differs = list(SCAN)
        first_differs[0] = ("GetAgcPublicNotes", "99" * 32, 4)
        ok = C.compare_other_bucket(a, run(first_differs))
        self.assertTrue(ok["ok"], ok["problems"])
        self.assertEqual(ok["first_difference"], 0)
        # C reads extra windows first (reads only) and then A's requests: the stated residual
        extra = [("GetAgcPublicNotes", "a1" * 32, 4), ("GetAgcEncryptedOutputs", "a2" * 32, 8)] + SCAN
        ok = C.compare_other_bucket(a, run(extra))
        self.assertTrue(ok["ok"], ok["problems"])
        self.assertEqual(ok["extra_requests_of_c"], 2)
        # a difference AFTER both read a common window fails
        late = list(SCAN)
        late[3] = ("GetAgcCiphertexts", "bb" * 32, 70)
        bad = C.compare_other_bucket(a, run(late))
        self.assertFalse(bad["ok"])
        self.assertTrue(any("after the first common window" in p for p in bad["problems"]), bad["problems"])
        # a request A makes that C does not, after a common window, fails
        missing = SCAN[:3] + SCAN[4:]
        self.assertFalse(C.compare_other_bucket(a, run(missing))["ok"])
        # an extra request of C that is not a read fails
        own = SCAN + [("GetAgcPaymentStatus", "cc" * 32, 900)]
        self.assertFalse(C.compare_other_bucket(a, run(own))["ok"])
        # runs that share nothing say so
        nothing = [("GetAgcPublicNotes", f"{0x70 + i:02x}" * 32, 4) for i in range(5)]
        self.assertFalse(C.compare_other_bucket(a, run(nothing))["ok"])

    def test_story_22_21_analyze_holds_the_four_lines_for_one_command_and_flags_a_noisy_control(self):
        a, b = [run(SCAN)] * 3, [run(SCAN)] * 3
        out = C.analyze({"A": a, "B": b, "Aprime": [run(SCAN)] * 3, "C": [run(SCAN)]})
        self.assertTrue(out["p1"]["ok"] and out["p2"]["ok"] and out["p3"]["ok"])
        self.assertFalse(out["comparer_noise_limited"])
        flipped = list(SCAN)
        flipped[1] = ("GetAgcPublicNotes", "ee" * 32, 6)
        out = C.analyze({"A": a, "B": [run(flipped)], "Aprime": [run(flipped)]})
        self.assertFalse(out["p1"]["ok"])
        self.assertFalse(out["p2"]["ok"])
        self.assertTrue(out["comparer_noise_limited"])      # a control that fails says P1's verdict is noise-limited

    def test_story_22_21_p3_the_shared_tip_read_alone_is_not_a_common_window(self):
        tip = ("GetAgcPublicNotes", "00" * 32, 4)
        a = run([tip, ("GetAgcPublicNotes", "11" * 32, 6), ("GetAgcEncryptedOutputs", "12" * 32, 8)])
        c = run([tip, ("GetAgcPublicNotes", "21" * 32, 6), ("GetAgcEncryptedOutputs", "22" * 32, 8)])
        ok = C.compare_other_bucket(a, c)      # the windows differ, only the opening tip read is common: the stated residual, not a failure
        self.assertTrue(ok["ok"], ok["problems"])
        # but once a window IS common, a later difference still fails
        c2 = run([tip, ("GetAgcPublicNotes", "11" * 32, 6), ("GetAgcEncryptedOutputs", "22" * 32, 8)])
        self.assertFalse(C.compare_other_bucket(a, c2)["ok"])

    def test_story_22_21_p3_the_founder_checkpoint_read_and_the_tip_read_together_are_not_a_common_window(self):
        # Story 21.31 (second review, 2026-12-11): a `scan` or `rescan` opens with GetAgcFounderCheckpoint (an empty request), then the tip read.
        founder = ("GetAgcFounderCheckpoint", "0f" * 32, 0)
        tip = ("GetAgcPublicNotes", "00" * 32, 4)
        a = run([founder, tip, ("GetAgcPublicNotes", "11" * 32, 6), ("GetAgcEncryptedOutputs", "12" * 32, 8)])
        c = run([founder, tip, ("GetAgcPublicNotes", "21" * 32, 6), ("GetAgcEncryptedOutputs", "22" * 32, 8)])
        ok = C.compare_other_bucket(a, c)
        self.assertTrue(ok["ok"], ok["problems"])
        c2 = run([founder, tip, ("GetAgcPublicNotes", "11" * 32, 6), ("GetAgcEncryptedOutputs", "22" * 32, 8)])
        self.assertFalse(C.compare_other_bucket(a, c2)["ok"])

    def test_story_22_21_two_empty_runs_are_not_a_pass_and_a_mark_past_the_file_is_refused(self):
        bad = C.compare([], [])
        self.assertFalse(bad["ok"])
        self.assertTrue(any("empty run" in p for p in bad["problems"]), bad["problems"])
        self.assertFalse(C.compare(run(SCAN), [])["ok"])
        self.assertFalse(C.compare_other_bucket([], [])["ok"])      # P3 on two empty runs is not a pass either
        self.assertFalse(C.analyze({"A": [], "B": [run(SCAN)]})["p1"]["ok"])      # no runs of A: P1 compares nothing
        with tempfile.TemporaryDirectory() as d:
            f = Path(d) / "r.jsonl"
            f.write_text("".join(json.dumps(r) + "\n" for r in run(SCAN)))
            with self.assertRaises(C.RecordError):
                C.read_record(f, since_seq=len(SCAN) + 1)
            self.assertEqual(len(C.read_record(f, since_seq=len(SCAN))), 0)


if __name__ == "__main__":
    unittest.main()
