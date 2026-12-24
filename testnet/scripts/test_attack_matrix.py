#!/usr/bin/env python3
"""Tests of attack_matrix.py that start no node."""
import unittest
from unittest import mock

import attack_matrix as M

P2P = M.AN.PORTS["p2p"]
VICTIM, HONEST = {"name": "v", "v4": "10.0.0.9", "dir": "/none"}, {"name": "h", "v4": "10.0.0.1"}
HONEST_FIRST, VICTIM_FIRST = [("10.0.0.9", P2P, "10.0.0.1", 40000)], [("10.0.0.9", 40000, "10.0.0.1", P2P)]


class Dials(unittest.TestCase):
    def run_it(self, seen):
        """`seen[n]` is what the victim's sockets show after its n-th start; a function of the seconds since that start, or the same all the time."""
        clock, starts, slept, born = [0.0], [], [], [0.0]

        def start(v, args): starts.append(args); born[0] = clock[0]

        def ss(name, established=False):
            now = seen[min(len(starts), len(seen)) - 1]
            return now(clock[0] - born[0]) if callable(now) else now

        def sleep(s): clock[0] += s; slept.append(s)
        with mock.patch.multiple(M.AN, rm_container=mock.DEFAULT, node_args=lambda v, h: [], http_tip=lambda ip: {"height": 1},
                                 run_node_container=start, ss_of=ss), \
                mock.patch.object(M.time, "sleep", sleep), mock.patch.object(M.time, "monotonic", lambda: clock[0]):
            return M.recreate_until_it_dials(VICTIM, HONEST, ["-p", "x"]), starts, slept

    def test_a_victim_that_dials_at_once_is_started_once(self):
        tries, starts, _ = self.run_it([VICTIM_FIRST])
        self.assertEqual((tries, starts), (1, [["-p", "x"]]))

    def test_when_the_honest_node_is_first_the_victim_stays_away_longer(self):
        tries, starts, slept = self.run_it([HONEST_FIRST, HONEST_FIRST, VICTIM_FIRST])
        self.assertEqual((tries, len(starts), slept), (3, 3, [0, 20, 40, M.CFG["dial_lasts_s"]]))

    def test_the_short_call_a_starting_node_makes_to_its_seed_is_not_the_connection(self):
        """The victim calls its seed and hangs up; then the honest node dials it, and that is the connection that stays."""
        tries, starts, _ = self.run_it([lambda t: VICTIM_FIRST if t < 1 else [] if t < 12 else HONEST_FIRST, VICTIM_FIRST])
        self.assertEqual((tries, len(starts)), (2, 2))

    def test_a_call_that_ends_and_a_later_one_that_stays(self):
        later = [("10.0.0.9", 40001, "10.0.0.1", P2P)]
        tries, starts, _ = self.run_it([lambda t: VICTIM_FIRST if t < 1 else later])
        self.assertEqual((tries, len(starts)), (1, 1))

    def test_a_connection_lost_while_it_earns_its_history_means_another_start(self):
        def history(_dir, limit_s, still):
            end = M.time.monotonic() + 700
            while M.time.monotonic() < end:
                if not still():
                    return None
                M.time.sleep(5)
            return {"anchors": 1, "proven": 1}
        with mock.patch.object(M.HN, "history_wanted_s", lambda: 1200), mock.patch.object(M.AN, "mine", lambda n, b: None), \
                mock.patch.object(M.HN, "wait_for_a_history", history):
            tries, starts, _ = self.run_it([lambda t: VICTIM_FIRST if t < 100 else HONEST_FIRST, VICTIM_FIRST])
        self.assertEqual((tries, len(starts)), (2, 2))

    def test_it_gives_up_by_name(self):
        for seen in ([HONEST_FIRST], [[]]):
            with self.assertRaisesRegex(M.AN.Fail, "did not dial its honest peer"):
                self.run_it(seen)


if __name__ == "__main__":
    unittest.main()
