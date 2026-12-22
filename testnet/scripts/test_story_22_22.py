"""Story 22.22: the launcher's pure parts (no network, no binary). `python3 -m unittest testnet/scripts/test_story_22_22.py`."""
import collections
import importlib.util
import random
import unittest
from pathlib import Path

_spec = importlib.util.spec_from_file_location("spy_run", Path(__file__).resolve().parent / "spy_run.py")
S = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(S)


class SpyRun(unittest.TestCase):
    def test_origins_are_balanced_and_reproducible(self):
        got = S.origins(123, 10, random.Random(7))
        counts = collections.Counter(got)
        self.assertEqual((len(got), len(counts), max(counts.values()) - min(counts.values())), (123, 10, 1))
        self.assertEqual(got, S.origins(123, 10, random.Random(7)))
        self.assertNotEqual(got, [i % 10 for i in range(123)])

    def test_a_target_is_the_key_and_the_loopback_address(self):
        self.assertEqual(S.spy_target("ab", 28200), "ab@/ip4/127.0.0.1/tcp/28200")
        self.assertEqual(S.spy_target("ab", "/ip4/10.240.0.2/tcp/1"), "ab@/ip4/10.240.0.2/tcp/1")

    def test_the_stock_is_built_at_the_last_block_of_an_epoch_with_every_coinbase_matured(self):
        for tip, funded in ((128, 128), (129, 128), (130, 130), (9, 1), (139, 138)):
            t = S.opening_tip(tip, funded, 2, 10)
            self.assertEqual((t % 10, t >= tip, t >= funded + 2, t - max(tip, funded + 2) < 10), (9, True, True, True), (tip, funded, t))

    def test_the_batches_hold_every_payment_once(self):
        parts = S.batches(list(range(120)), 5)
        self.assertEqual([len(p) for p in parts], [24] * 5)
        self.assertEqual(sum(S.batches(list(range(101)), 5), []), list(range(101)))

    def test_the_truth_names_payments_before_any_block_has_a_hash(self):
        blocks = [{"origin": 3, "id": None}, {"origin": 1, "id": "bb"}]
        doc = S.truth_doc(10, [{"id": "aa", "origin": 2, "file": "/x"}], blocks)
        self.assertEqual(doc["payments"], [{"id": "aa", "origin": 2}])
        self.assertEqual(doc["blocks"], [{"id": "bb", "origin": 1}])
        self.assertEqual(doc["planned_block_origins"], [3, 1])


if __name__ == "__main__":
    unittest.main()
