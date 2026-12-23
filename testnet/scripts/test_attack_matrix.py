#!/usr/bin/env python3
"""Tests of attack_matrix.py that start no node."""
import unittest
from unittest import mock

import attack_matrix as M

P2P = M.AN.PORTS["p2p"]
VICTIM, HONEST = {"name": "v", "v4": "10.0.0.9"}, {"name": "h", "v4": "10.0.0.1"}
HONEST_FIRST, VICTIM_FIRST = [("10.0.0.9", P2P, "10.0.0.1", 40000)], [("10.0.0.9", 40000, "10.0.0.1", P2P)]


class Dials(unittest.TestCase):
    def run_it(self, seen):
        """`seen[n]` is what the victim's sockets show after its n-th start."""
        clock, starts, slept = [0.0], [], []

        def sleep(s): clock[0] += s; slept.append(s)
        with mock.patch.multiple(M.AN, rm_container=mock.DEFAULT, node_args=lambda v, h: [], http_tip=lambda ip: {"height": 1},
                                 run_node_container=lambda v, args: starts.append(args), ss_of=lambda name: seen[min(len(starts), len(seen)) - 1]), \
                mock.patch.object(M.time, "sleep", sleep), mock.patch.object(M.time, "monotonic", lambda: clock[0]):
            return M.recreate_until_it_dials(VICTIM, HONEST, ["-p", "x"]), starts, slept

    def test_a_victim_that_dials_at_once_is_started_once(self):
        tries, starts, _ = self.run_it([VICTIM_FIRST])
        self.assertEqual((tries, starts), (1, [["-p", "x"]]))

    def test_when_the_honest_node_is_first_the_victim_stays_away_longer(self):
        tries, starts, slept = self.run_it([HONEST_FIRST, HONEST_FIRST, VICTIM_FIRST])
        self.assertEqual((tries, len(starts), slept), (3, 3, [0, 20, 40]))

    def test_it_gives_up_by_name(self):
        for seen in ([HONEST_FIRST], [[]]):
            with self.assertRaisesRegex(M.AN.Fail, "did not dial its honest peer"):
                self.run_it(seen)


if __name__ == "__main__":
    unittest.main()
