"""Story 22.24 tests: `cd bench/traffic_profiles && python3 -m unittest -v -k story_22_24_`. Every test name begins story_22_24_."""
import json
import math
import tempfile
import unittest

import profiles
import report_volumes as rv
import run_volumes as r
import model
import observer
from ktable import load_k_table

KT = load_k_table()
POPS = profiles.load_populations()
SEEDS = (1, 2)


def small_cell(profile="random", volume=60, reading="age", seeds=SEEDS):
    cell = r.new_cell(profile, volume, reading, seeds)
    results = []
    for seed in seeds:
        res = r.measure(r.make_world(profile, volume, seed, KT, POPS), reading == "age", KT, seed)
        r.add_seed(cell, seed, res)
        results.append(res)
    return cell, results


class Story2224(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.cell, cls.results = small_cell()

    def test_story_22_24_the_wilson_interval_has_its_known_values(self):
        lo, hi = r.wilson(50, 100)                       # the textbook value for 50 of 100 at 95 %
        self.assertAlmostEqual(lo, 0.40383, places=5)
        self.assertAlmostEqual(hi, 0.59617, places=5)
        lo, hi = r.wilson(0, 10)
        self.assertEqual(lo, 0.0)
        self.assertAlmostEqual(hi, 0.27753, places=5)
        self.assertIsNone(r.wilson(0, 0))
        with self.assertRaises(ValueError):
            r.wilson(2, 1)
        # the pooled target is what keeps the worst case (a share of one half) under 2 points either side
        lo, hi = r.wilson(r.TARGET_POOLED // 2, r.TARGET_POOLED)
        self.assertLess((hi - lo) / 2, 0.02)

    def test_story_22_24_each_epoch_keeps_its_denominators(self):
        worlds = [r.make_world("random", 60, s, KT, POPS) for s in SEEDS]
        for row in rv.epoch_rows(self.cell):
            e, k = row["epoch"], row["counts"]
            payments = sum(sum(1 for p in w.payments if p["epoch"] == e) for w in worlds)
            later = sum(1 for w in worlds for p in w.payments for i in p["inputs"]
                        if not w.notes[i]["public"] and w.notes[i]["stamp"] == e and p["epoch"] > e)
            self.assertEqual(row["payments"], payments)
            self.assertEqual(row["outputs_made"], 2 * payments)
            self.assertEqual(row["outputs_spent_later"], later)
            self.assertEqual(row["evaluated"], payments)             # 60 an epoch is under the sample: all are evaluated
            self.assertEqual(k["pinned"] + k["ambiguous"] + k["none"] + k["unconstrained"], k["evaluated"])
            self.assertEqual(k["pins_right"] + k["pins_wrong"], k["pinned"])
            self.assertEqual(k["sets_evaluated"], later)
            for kind in ("paired", "sound"):
                self.assertEqual(sum(k[kind][b]["n"] for b in r.BUCKETS), later)
            self.assertEqual(sum(k["sound_notes_hist"].values()), later)
            # the sound set always holds the truth
            self.assertEqual(sum(k["sound"][b]["truth_in_set"] for b in r.BUCKETS), later)
        # the pooled counts are the sums of the seeds
        self.assertEqual(self.cell["totals"]["epochs"]["1"]["pinned"], sum(x["epochs"][1]["pinned"] for x in self.results))
        self.assertEqual(self.cell["per_seed"]["2"]["1"], [self.results[1]["epochs"][1]["evaluated"], self.results[1]["epochs"][1]["pinned"]])

    def test_story_22_24_the_last_epoch_is_not_quoted(self):
        rows = rv.epoch_rows(self.cell)
        self.assertEqual([x["epoch"] for x in rows], [1, 2, 3, 4, 5])
        last = rows[-1]
        self.assertFalse(last["quoted"])
        self.assertEqual(last["outputs_spent_later"], 0)
        self.assertNotIn("pinned_interval", last)
        self.assertTrue(all(x["quoted"] for x in rows[:-1]))
        cols = rv.pinned_cells(last)
        self.assertEqual(cols[4:], [rv.NO_LATER] * 8)
        self.assertNotIn("%", " ".join(cols))
        with tempfile.TemporaryDirectory() as out:
            r.save(out, small_cell(volume=100, seeds=(1,))[0])      # the report reads the story's volumes only
            text, ok = rv.render(out)
        self.assertTrue(ok)
        self.assertIn(r.CANNOT_SHOW, text)
        marked = [ln for ln in text.splitlines() if rv.NO_LATER in ln and ln.startswith("| 5 | ")]
        self.assertEqual(len(marked), 2, "the one cell's epoch 5 is marked in the pinned table and in the candidate-set table")
        for ln in marked:
            self.assertNotIn("%", ln)

    def test_story_22_24_the_launch_table_has_its_seeds(self):
        self.assertEqual(r.LAUNCH_VOLUMES, (1, 5, 10, 25, 100))
        self.assertEqual(r.MAIN_VOLUMES, (100, 1000, 10000))
        for v in set(r.LAUNCH_VOLUMES) | set(r.MAIN_VOLUMES):
            seeds = r.seeds_for(v)
            self.assertEqual(seeds, list(range(1, len(seeds) + 1)), "seeds are 1..N, so the volumes share them")
            self.assertGreaterEqual(len(seeds), r.MIN_SEEDS)
            self.assertGreaterEqual(len(seeds) * min(v, r.SAMPLE_PER_EPOCH), r.TARGET_POOLED, v)
        self.assertEqual(len(r.seeds_for(1)), r.TARGET_POOLED)
        self.assertEqual(len(r.seeds_for(100)), 30)
        self.assertEqual(len(r.seeds_for(10000)), r.MIN_SEEDS)
        # every volume, profile and reading has a row, and a missing one says so
        with tempfile.TemporaryDirectory() as out:
            r.save(out, small_cell(volume=1, seeds=(1,))[0])
            rows = rv.launch_rows(rv.load(out, r.LAUNCH_VOLUMES), 1)
        self.assertEqual(len(rows), len(r.LAUNCH_VOLUMES) * len(r.PROFILES) * len(r.READINGS))
        self.assertEqual({len(x) for x in rows}, {11})
        self.assertEqual(sum(1 for x in rows if "NOT RUN" in x), len(rows) - 1)

    def test_story_22_24_the_memo_changes_no_result(self):
        for pub in (True, False):
            world = r.make_world("people_nosweep", 60, 3, KT, POPS)
            plain = observer.Observer(model.public_view(world, pub), KT)
            fast = r.memoised_observer(model.public_view(world, pub), KT)
            for t_plain, t_fast in zip(plain.txs, fast.txs):
                self.assertEqual(plain.eval_tx(t_plain), fast.eval_tx(t_fast))
            for s_plain, s_fast in list(zip(plain.spends, fast.spends))[::7]:
                self.assertEqual(plain.spend_candidates(s_plain), fast.spend_candidates(s_fast))

    def test_story_22_24_the_scorer_controls_hold_in_every_run(self):
        for res in self.results:
            c = res["controls"]
            self.assertGreater(c["oracle_made"], 0)
            self.assertEqual(c["oracle_right"], c["oracle_made"])
            self.assertEqual(c["wrong_right"], 0)
            sd = math.sqrt(max(c["random_expected"], 1.0))
            self.assertLess(abs(c["random_right"] - c["random_expected"]), 4 * sd)
        # a broken control is reported, not passed over
        bad = json.loads(json.dumps(self.cell))
        bad["totals"]["controls"]["wrong_right"] = 1
        ok, _lines = rv.controls_lines({("x",): bad})
        self.assertFalse(ok)
        bad = json.loads(json.dumps(self.cell))
        bad["totals"]["controls"]["random_right"] = bad["totals"]["controls"]["random_made"]
        self.assertFalse(rv.controls_lines({("x",): bad})[0], "a random guess far from chance fails the report")
        bad = json.loads(json.dumps(self.cell))
        sound = bad["totals"]["epochs"]["1"]["sound"]
        bucket = next(b for b in r.BUCKETS if sound[b]["truth_in_set"] > 0)
        sound[bucket]["truth_in_set"] -= 1
        self.assertFalse(rv.controls_lines({("x",): bad})[0], "a truth outside the sound set fails the report")

    def test_story_22_24_the_columns_print_their_own_counts(self):
        counts = dict(pins_right=7, pins_wrong=3, output_matches_right=15, output_matches_wrong=5)
        row = dict(epoch=1, quoted=True, outputs_made=80, outputs_spent_later=30, evaluated=40, counts=counts, pinned=10,
                   seed_min=0.2, seed_max=0.3, seed_sd=0.05)
        cols = rv.pinned_cells(row)
        self.assertEqual(cols[:5], ["1", "80", "30", "40", "10"])
        self.assertEqual(cols[7:9], ["7", "3"])
        self.assertEqual(cols[10:], ["20", "5"])
        self.assertEqual(rv.median_of_hist({"2": 1, "10": 3}), 10)   # numeric order, not string order
        self.assertAlmostEqual(rv.seed_half_width([0.4, 0.5, 0.6]), 4.303 * 0.1 / 3 ** 0.5)
        self.assertIsNone(rv.seed_half_width([0.4]))

    def test_story_22_24_both_readings_are_the_same_world_and_labelled(self):
        world = r.make_world("random", 40, 1, KT, POPS)
        age, noage = (r.measure(world, pub, KT, 1) for pub in (True, False))
        for e in age["epochs"]:
            for k in ("payments", "evaluated", "outputs_spent_later", "sets_evaluated"):
                self.assertEqual(age["epochs"][e][k], noage["epochs"][e][k])
        self.assertNotEqual([age["epochs"][e]["sound_notes_hist"] for e in age["epochs"]],
                            [noage["epochs"][e]["sound_notes_hist"] for e in noage["epochs"]], "hiding the age changes the sound sets")
        swept = {p: sum(1 for x in r.make_world(p, 60, 1, KT, POPS).payments if 0 in x["ages"]) for p in ("people", "people_nosweep")}
        self.assertGreater(swept["people"], 0)
        self.assertEqual(swept["people_nosweep"], 0)
        self.assertIn("MODELLED, the fix does not exist", rv.READING_LABEL["noage"])
        states = " ".join(row[2] for row in rv.BEFORE_AFTER[1:3])
        self.assertEqual(states.count("NOT RUN: the fix is not built"), 2)

    def test_story_22_24_the_pins_are_scored_against_the_world(self):
        """Right and wrong are recounted from the world itself, not through the scorer, so a swapped column goes red."""
        world = r.make_world("random", 60, 1, KT, POPS)
        res = r.measure(world, True, KT, 1)
        obs = observer.Observer(model.public_view(world, True), KT)
        spent = {(p["id"], j): world.notes[n]["commitment"] for p in world.payments for j, n in enumerate(p["inputs"])}
        total_right = total_wrong = 0
        for e, row in res["epochs"].items():
            right = wrong = out_right = out_wrong = 0
            for t in obs.txs_by_epoch.get(e, []):                    # 60 an epoch is under the sample: all are evaluated
                found = obs.eval_tx(t)
                if found["status"] != "pinned":
                    continue
                hits = [spent[(obs.spends[s].tx.id, obs.spends[s].i)] in obs.txs[t.idx].outs for s in found["pair"]]
                right += all(hits)
                wrong += not all(hits)
                out_right += sum(hits)
                out_wrong += len(hits) - sum(hits)
            self.assertEqual((row["pins_right"], row["pins_wrong"]), (right, wrong), e)
            self.assertEqual((row["output_matches_right"], row["output_matches_wrong"]), (out_right, out_wrong), e)
            total_right, total_wrong = total_right + right, total_wrong + wrong
        self.assertNotEqual(total_right, total_wrong, "equal counts could not show a swap")

    def test_story_22_24_a_partial_cell_says_so_in_every_table(self):
        cell = r.new_cell("random", 100, "age", (1, 2))
        r.add_seed(cell, 1, r.measure(r.make_world("random", 100, 1, KT, POPS), True, KT, 1))
        with tempfile.TemporaryDirectory() as out:
            r.save(out, cell)
            text, _ok = rv.render(out)
        mark = "(PARTIAL: 1 of 2 seeds)"
        headings = [ln for ln in text.splitlines() if ln.startswith("### 100 payments an epoch, random, age published")]
        self.assertEqual(len(headings), 2)
        self.assertTrue(all(mark in ln for ln in headings))
        rows = [ln for ln in text.splitlines() if ln.startswith("| 100 | random | age") and "NOT RUN" not in ln]
        self.assertEqual(len(rows), 8, "four quoted epochs of the change table and four launch tables")
        self.assertTrue(all(mark in ln for ln in rows))


if __name__ == "__main__":
    unittest.main()
