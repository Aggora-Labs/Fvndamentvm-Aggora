#!/usr/bin/env python3
"""Story 25.8: the rules of testnet/scripts/silent_switch.py, without a node.

    python3 testnet/scripts/test_story_25_8.py
"""
from __future__ import annotations

import contextlib
import io
import os
import re
import signal
import sys
import time
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import silent_switch as S  # noqa: E402

HASH = "ab" * 32


def tip_line(second: int, height: int, source: str, payments: str = "0") -> str:
    return (f"2026-01-01 00:00:{second:02d}.000 [agc::host] [k,n] INFO  AGC_BLOCK_TIP height={height} hash={HASH} bytes=500 "
            f"payments={payments} source={source}\n")


def log(old_tip: int = 1430, fork: int = 10, new_tip: int = 1435, payments: str = "0") -> str:
    return (tip_line(1, old_tip - 1, "local") + tip_line(2, old_tip, "local", payments) + tip_line(9, new_tip, "reorg")
            + f"2026-01-01 00:00:10.000 [agc::peer_sync] INFO  peer p: applied {new_tip - fork} block(s) in a reorg from height {fork}; "
              f"our tip is now {new_tip} ({HASH})\n")


class Gaps(unittest.TestCase):
    def test_story_25_8_the_longest_silence_is_between_two_answers(self):
        self.assertEqual(S.longest_gap([1.0, 2.0, 212.0, 213.0], 1.0, 213.0), (210.0, 2.0, 212.0))

    def test_story_25_8_the_window_edges_count_and_no_answer_is_the_whole_window(self):
        self.assertEqual(S.longest_gap([9.0, 10.0], 0.0, 10.0), (9.0, 0.0, 9.0))
        self.assertEqual(S.longest_gap([0.0, 1.0], 0.0, 10.0), (9.0, 1.0, 10.0))
        self.assertEqual(S.longest_gap([], 5.0, 65.0), (60.0, 5.0, 65.0))

    def test_story_25_8_answers_out_of_order_or_outside_the_window_do_not_shorten_a_silence(self):
        self.assertEqual(S.longest_gap([99.0, 8.0, -1.0, 2.0], 0.0, 10.0)[0], 6.0)
        with self.assertRaises(ValueError):
            S.longest_gap([], 2.0, 1.0)

    def test_story_25_8_every_long_silence_is_listed(self):
        self.assertEqual(S.gaps_over([0.0, 1.0, 9.0, 10.0, 15.0], 0.0, 15.0, 2.0), [(1.0, 8.0), (10.0, 5.0)])

    def test_story_25_8_a_silence_needs_both_tip_questions_unanswered(self):
        http, grpc = [0.0, 1.0, 200.0], [0.0, 100.0, 200.0]
        self.assertEqual(S.longest_gap(sorted(http + grpc), 0.0, 200.0)[0], 100.0)
        self.assertEqual(S.CHAIN_PROBES, ("http_tip", "grpc_tip"))          # the version call reads no chain and is not one of them


class NotRunRule(unittest.TestCase):
    def test_story_25_8_a_switch_of_the_planned_depth_is_a_result(self):
        switch = S.read_switch(log())
        self.assertEqual((switch["depth"], switch["fork_height"], switch["old_tip"], switch["new_tip"]), (1420, 10, 1430, 1435))
        self.assertIsNone(S.not_run_reason(1420, switch, True, True))

    def test_story_25_8_a_switch_one_block_short_is_not_run(self):
        switch = S.read_switch(log(fork=11))
        self.assertIn("1419 blocks, fewer than the 1420", S.not_run_reason(1420, switch, True, True))

    def test_story_25_8_the_depth_is_the_log_s_not_the_plan_s(self):
        self.assertEqual(S.read_switch(log(old_tip=40, fork=10, new_tip=45))["depth"], 30)

    def test_story_25_8_no_tip_no_baseline_no_reorg_line_or_a_payment_is_not_run(self):
        switch = S.read_switch(log())
        self.assertIn("did not reach", S.not_run_reason(1420, switch, False, True))
        self.assertIn("before the switch", S.not_run_reason(1420, switch, True, False))
        self.assertIn("unknown", S.not_run_reason(1420, None, True, True))
        self.assertIn("coinbase", S.not_run_reason(1420, S.read_switch(log(payments="1")), True, True))

    def test_story_25_8_a_log_that_does_not_say_one_switch_is_not_read(self):
        self.assertIsNone(S.read_switch(tip_line(1, 5, "local")))
        self.assertIsNone(S.read_switch(log() + log()))
        self.assertIsNone(S.read_switch(log(payments="?")))
        self.assertEqual(S.read_switch(log(), tip_line(3, 11, "local", "2"))["payments"], 2)      # the other branch counts too
        self.assertIsNone(S.read_switch(log().replace("tip is now 1435", "tip is now 1436")))


class SwitchTime(unittest.TestCase):
    def test_story_25_8_the_switch_is_timed_from_the_first_sync_session_after_the_dial(self):
        def session(at: str) -> str:
            return f"2026-01-01 00:00:{at} [comms] DEBUG Attempting to establish RPC protocol `t/agcsync/1` to peer `p`\n"
        before = session("01.000000000")
        after = before + session("10.500000000") + session("99.000000000")
        self.assertEqual(S.sync_to_tip_s(after, before, "2026-01-01 00:00:13.000000000"), 2.5)
        self.assertIsNone(S.sync_to_tip_s(before, before, "2026-01-01 00:00:13.000000000"))


class Bounds(unittest.TestCase):
    def test_story_25_8_the_branch_limit_is_read_from_the_node(self):
        self.assertNotIn("MAX_BRANCH_LEN", vars(S), "the script must not carry its own copy of the node's number")
        src = (S.ROOT / "node/applications/agc_node/src/print_constants.rs").read_text()
        self.assertIn('put("MAX_BRANCH_LEN", MAX_BRANCH_LEN);', src)

    def test_story_25_8_the_default_is_1420_blocks_and_a_branch_past_the_limit_is_refused(self):
        src = (S.ROOT / "node/base_layer/core/src/chain_storage/agc_state/mod.rs").read_text()
        cap = int(re.search(r"pub const MAX_REWIND_DEPTH: u64 = ([\d_]+);", src)[1])
        self.assertIn("pub const MAX_BRANCH_LEN: u64 = MAX_REWIND_DEPTH;", src)
        a = S.parse([])
        self.assertEqual(a.depth, 1420)
        self.assertIsNone(S.depth_problem(a.depth, a.extra, cap))
        self.assertIsNone(S.depth_problem(cap - a.extra, a.extra, cap))
        self.assertIn(str(cap), S.depth_problem(cap, a.extra, cap))


class Teardown(unittest.TestCase):
    def test_story_25_8_sigterm_still_tears_down_and_a_second_one_does_not_cut_it(self):
        done = []
        before = signal.getsignal(signal.SIGTERM)

        def body():
            os.kill(os.getpid(), signal.SIGTERM)
            time.sleep(2)
            done.append("the body went on")

        def teardown():
            os.kill(os.getpid(), signal.SIGTERM)
            done.append("torn down")

        with self.assertRaises(S.Stopped):
            S.guarded(body, teardown)
        self.assertEqual(done, ["torn down"])
        self.assertIs(signal.getsignal(signal.SIGTERM), before)

    def test_story_25_8_a_failed_run_tears_down_too(self):
        done = []
        with self.assertRaises(S.NotRun):
            S.guarded(lambda: (_ for _ in ()).throw(S.NotRun("x")), lambda: done.append(1))
        self.assertEqual(done, [1])


if __name__ == "__main__":
    unittest.main()
