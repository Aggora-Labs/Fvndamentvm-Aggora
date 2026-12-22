"""Story 22.28 tests: `cd bench/social_colluder && python3 -m unittest -v`. Every test name begins story_22_28_."""
import ast
import contextlib
import copy
import io
import os
import tempfile
import unittest
from unittest import mock

import colluder
import harness
import model
import observer
import profiles
import report_colluder as rep
import report_volumes
import run_colluder as rc
import run_volumes
import statement
from ktable import FEE_ONE_INPUT as F, load_k_table, owed

KT = load_k_table()
POPS = profiles.load_populations()
A = 50 * 10 ** 9          # the audit's 50 AGC release


def hexes(n):
    return f"{n:064x}"


class Chain:
    """A hand-built public chain: one block an epoch, only the fields of 22.1's statement."""

    def __init__(self, epochs=5):
        self.blocks = [dict(height=e, epoch=e, note_root=hexes(10_000 + e), public_notes=[], payments=[]) for e in range(epochs)]
        self.n = 0

    def new(self):
        self.n += 1
        return hexes(self.n)

    def release(self, epoch, amount, kind="release"):
        c = self.new()
        self.blocks[epoch]["public_notes"].append(dict(kind=kind, commitment=c, amount=amount, stamp=epoch))
        return dict(commitment=c, amount=amount, epoch=epoch, at_epoch_end=False)

    def spend(self, epoch, amount, age, fee=F):
        """A one-input payment in `epoch` of a note worth `amount` and `age` epochs old; returns its id."""
        pid = self.new()
        inp = dict(nullifier=self.new(), city=0, owed=owed(amount, KT.k(age)) if age else 0, age=age)
        self.blocks[epoch]["payments"].append(dict(id=pid, root=self.blocks[0]["note_root"], epoch=epoch, fee=fee, inputs=[inp],
                                                   outputs=[self.new(), self.new()]))
        return pid

    def observer(self, hide_age=False):
        """The observer on this chain. `hide_age`: the LIVE wire's reading (Story 24.7a: no age is published), the same payments with every `age` removed."""
        blocks = copy.deepcopy(self.blocks)
        if hide_age:
            for b in blocks:
                for p in b["payments"]:
                    for i in p["inputs"]:
                        del i["age"]
        return observer.Observer(statement.validate_chain(dict(format=statement.FORMAT, blocks=blocks)), KT)


def know(*releases):
    return dict(format=colluder.KNOWLEDGE_FORMAT,
                payees=[dict(person=f"p{i}", one_time_key=hexes(i), releases=[r]) for i, r in enumerate(releases)])


def candidate_ids(chain, release, hide_age=False):
    obs = chain.observer(hide_age)
    return sorted(obs.spends[i].tx.id for i in colluder.Colluder(obs, know(release)).candidates(release))


class Story2228(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.worlds, cls.rows = {}, {}
        for timing in harness.TIMINGS:
            cls.worlds[timing] = [harness.make_world(1000, timing, s, KT, POPS) for s in (1, 2, 3)]
            cls.rows[timing] = [harness.measure(w, timing, KT, s) for s, w in zip((1, 2, 3), cls.worlds[timing])]

    def total(self, timing, name):
        return sum(r[name] for rows in self.rows[timing] for r in rows.values())

    # ---- the knowledge table is enforced ----------------------------------------------------------------------------
    def test_story_22_28_a_join_with_a_forbidden_datum_is_refused(self):
        ch = Chain()
        rel = ch.release(1, A)
        ch.spend(2, A - F, 1)
        other = ch.release(1, A + 1, kind="coinbase")
        obs = ch.observer()
        good = know(rel)
        colluder.Colluder(obs, good)

        def refused(change):
            bad = copy.deepcopy(good)
            change(bad)
            with self.assertRaises(statement.ForbiddenField):
                colluder.Colluder(obs, bad)

        for field in ("spending_key", "later_payments", "wallet_city", "address", "network_address"):
            refused(lambda k: k["payees"][0].__setitem__(field, "x"))
        for field in ("swept", "spent_by", "nullifier", "swept_note_commitment", "owed"):
            refused(lambda k: k["payees"][0]["releases"][0].__setitem__(field, 1))
        refused(lambda k: k.__setitem__("truth", {}))
        refused(lambda k: k["payees"][0]["releases"][0].__setitem__("amount", A + 1))      # an amount the chain does not show
        refused(lambda k: k["payees"][0]["releases"][0].__setitem__("epoch", 2))
        refused(lambda k: k["payees"][0]["releases"][0].__setitem__("commitment", hexes(999_999)))
        refused(lambda k: k["payees"][0]["releases"].__setitem__(0, other))                # not a release note
        refused(lambda k: k["payees"].append(dict(k["payees"][0], person="q")))            # one release, two payees
        refused(lambda k: k["payees"][0].pop("one_time_key"))
        refused(lambda k: k.__setitem__("format", "other"))
        refused(lambda k: k["payees"][0]["releases"][0].__setitem__("at_epoch_end", 1))
        refused(lambda k: k["payees"].append(dict(k["payees"][0], releases=[])))           # one person twice
        # Story 24.7a: the colluder used to REFUSE a chain without the age; the live wire has none, so it now runs on that reading (and says which it ran on)
        self.assertTrue(colluder.Colluder(obs, good).age_published)
        live = ch.observer(hide_age=True)
        self.assertIs(live.age_published, False)
        self.assertFalse(colluder.Colluder(live, good).age_published)
        for change in (lambda k: k["payees"][0].__setitem__("spending_key", "x"), lambda k: k["payees"][0]["releases"][0].__setitem__("amount", A + 1)):
            bad = copy.deepcopy(good)
            change(bad)
            with self.assertRaises(statement.ForbiddenField):       # the knowledge table is enforced on the live reading too
                colluder.Colluder(live, bad)

    def test_story_22_28_the_harness_measures_the_live_reading_by_default_and_the_counterfactual_on_request(self):
        self.assertIs(harness.PUBLISH_AGE, False)
        w = self.worlds["spread"][0]
        seen = []
        real = model.public_view
        with mock.patch.object(model, "public_view", side_effect=lambda world, publish=True: seen.append(publish) or real(world, publish)):
            default = harness.measure(w, "spread", KT, 1)
            counterfactual = harness.measure(w, "spread", KT, 1, publish_age=True)
        self.assertEqual(seen, [False, True])
        self.assertEqual({e: r["payees"] for e, r in default.items()}, {e: r["payees"] for e, r in counterfactual.items()})  # the same payees on one world
        self.assertEqual(rc.new_cell(100, "spread", [1])["age_published"], False)

    def test_story_22_28_the_report_says_which_reading_its_cells_were_measured_on(self):
        live, old = dict(age_published=False), {}          # a cell written before Story 24.7a has no such key: it was the pre-24.7a wire
        self.assertIn("NOT published", rep.age_note({(100, "spread"): live, (100, "end"): live}))
        self.assertIn("COUNTERFACTUAL", rep.age_note({(100, "spread"): old, (100, "end"): dict(age_published=True)}))
        self.assertIn("MIXED", rep.age_note({(100, "spread"): live, (100, "end"): old}))

    def test_story_22_28_the_colluder_module_cannot_see_the_truth(self):
        with open(os.path.join(colluder.HERE, "colluder.py")) as f:
            tree = ast.parse(f.read())
        names = set()
        for node in ast.walk(tree):
            if isinstance(node, ast.Import):
                names.update(a.name for a in node.names)
            elif isinstance(node, ast.ImportFrom):
                names.add(node.module)
        self.assertEqual(names, {"bisect", "os", "sys", "ktable", "statement"})
        self.assertEqual(colluder.ALLOWED["release"], {"commitment", "amount", "epoch", "at_epoch_end"})
        self.assertEqual(colluder.ALLOWED["payee"], {"person", "one_time_key", "releases"})

    # ---- the joins --------------------------------------------------------------------------------------------------
    def test_story_22_28_a_swept_release_is_followed_into_the_next_payment(self):
        ch = Chain()
        rel = ch.release(1, A)
        ch.spend(1, A, 0)                                  # the age-0 sweep: says nothing
        later = ch.spend(2, A - F, 1)                      # L2: owed 249,996,523 of 49,999,304,468 base units
        self.assertEqual(F, 894 * 751)                     # Story 24.7a: the floor of a flag-0 one-input payment (751 B)
        self.assertEqual(A - F, 49_999_328_606)
        self.assertEqual(owed(A - F, KT.k(1)), 249_996_644)
        self.assertEqual(candidate_ids(ch, rel), [later])
        claim = colluder.Colluder(ch.observer(), know(rel)).claims()[0]
        self.assertEqual((claim["candidates"], claim["claim"] is not None), (1, True))

    def test_story_22_28_without_the_age_the_same_joins_run_and_a_spend_can_fit_under_another_age(self):
        # the live wire has no age (Story 24.7a): the observer hypothesises every age from `owed`, the joins are the same, and the payee's spend is still found
        ch = Chain()
        rel = ch.release(1, A)
        ch.spend(1, A, 0)
        later = ch.spend(2, A - F, 1)
        self.assertEqual(candidate_ids(ch, rel, hide_age=True), [later])
        claim = colluder.Colluder(ch.observer(hide_age=True), know(rel)).claims()[0]
        self.assertEqual((claim["candidates"], claim["claim"] is not None), (1, True))
        # a decoy of epoch 3 and age 1 (so stamp 2, and no candidate when the age is read) whose `owed` is exactly what a note of A - F owes at age 2: with no age it
        # ALSO fits a note of A - F stamped 1, so the joins leave two candidates and make no claim
        target = owed(A - F, KT.k(2))
        lo, hi = 0, 10 ** 12
        while lo < hi:
            mid = (lo + hi) // 2
            if owed(mid, KT.k(1)) < target:
                lo = mid + 1
            else:
                hi = mid
        self.assertEqual(owed(lo, KT.k(1)), target)
        decoy = ch.spend(3, lo, 1)
        self.assertEqual(candidate_ids(ch, rel), [later])                              # with the age: only the payee's
        self.assertEqual(candidate_ids(ch, rel, hide_age=True), sorted([later, decoy]))  # without it: both
        claim = colluder.Colluder(ch.observer(hide_age=True), know(rel)).claims()[0]
        self.assertEqual((claim["candidates"], claim["claim"]), (2, None))

    def test_story_22_28_two_candidates_make_no_claim(self):
        ch = Chain()
        rel = ch.release(1, A)
        ch.spend(2, A - F, 1)
        ch.spend(3, A - F, 2)
        claim = colluder.Colluder(ch.observer(), know(rel)).claims()[0]
        self.assertEqual((claim["candidates"], claim["claim"]), (2, None))

    def test_story_22_28_an_epoch_end_release_is_matched_by_time_as_well(self):
        ch = Chain()
        rel = dict(ch.release(1, A), at_epoch_end=True)
        ch.spend(2, A, 1)                                  # the sweep, in the very next epoch
        s1 = A - owed(A, KT.k(1)) - F
        later = ch.spend(3, s1, 1)
        decoy = ch.spend(2, A - F, 1)                      # fits an age-0 sweep, which an epoch-end release cannot have had
        self.assertEqual(candidate_ids(ch, rel), [later])
        self.assertIn(decoy, candidate_ids(ch, dict(rel, at_epoch_end=False)))

        # a payment of the release two epochs later is not read as the sweep when the release was timed at the end
        ch = Chain()
        rel = dict(ch.release(1, A), at_epoch_end=True)
        late = ch.spend(3, A, 2)
        onward = ch.spend(4, A - owed(A, KT.k(2)) - F, 1)
        self.assertEqual(candidate_ids(ch, rel), [late])
        self.assertEqual(candidate_ids(ch, dict(rel, at_epoch_end=False)), [onward])

    def test_story_22_28_a_dearer_payment_is_not_read_as_a_sweep(self):
        ch = Chain()
        rel = ch.release(1, A)
        dear = ch.spend(2, A, 1, fee=F + 1)
        ch.spend(3, A - owed(A, KT.k(1)) - F - 1, 1)
        self.assertEqual(candidate_ids(ch, rel), [dear])

    def test_story_22_28_a_two_input_payment_is_not_read_as_a_sweep(self):
        ch = Chain()
        rel = ch.release(1, A)
        merged = ch.spend(2, A, 1)                         # floor fee, but a second input (a note of another stamp)
        ch.blocks[2]["payments"][-1]["inputs"].append(dict(nullifier=ch.new(), city=0, owed=owed(A, KT.k(2)), age=2))
        ch.spend(3, A - owed(A, KT.k(1)) - F, 1)           # would be the onward spend had `merged` been a sweep
        self.assertEqual(candidate_ids(ch, rel), [merged])

    # ---- the epoch-end timing in the world ----------------------------------------------------------------------------
    def test_story_22_28_epoch_end_releases_are_never_swept_at_age_0(self):
        for timing, age in (("spread", 0), ("end", 1)):
            swept = 0
            for w in self.worlds[timing]:
                for nid, note in w.notes.items():
                    i = w.input_of.get(nid)
                    if note["public"] != "release" or note["stamp"] < 1 or i is None:
                        continue
                    p = w.payments[i]
                    at = p["epoch"] - note["stamp"]
                    if timing == "end":
                        self.assertGreaterEqual(at, 1)
                    if w.notes[p["outputs"][1]]["amount"] == 0:
                        swept += 1
                        self.assertEqual(at, age, timing)
            self.assertGreater(swept, 20, timing)

    def test_story_22_28_the_spread_world_is_22_20s_own(self):
        prof = profiles.PeopleProfile(1000, epochs=harness.EPOCHS, city_populations=POPS)
        theirs = profiles.generate_with_cities(prof, KT, 1)
        self.assertEqual([p["id"] for p in self.worlds["spread"][0].payments], [p["id"] for p in theirs.payments])
        self.assertNotEqual([p["id"] for p in self.worlds["end"][0].payments], [p["id"] for p in theirs.payments])

    def test_story_22_28_the_harness_tells_the_colluder_the_timing(self):
        w = self.worlds["end"][0]
        for timing in harness.TIMINGS:
            k = harness.knowledge_of(w, harness.Truth(w), timing)
            self.assertEqual({r["at_epoch_end"] for p in k["payees"] for r in p["releases"]}, {timing == "end"})

    def test_story_22_28_measure_hands_the_colluder_the_worlds_timing(self):
        real, seen = colluder.Colluder, []

        def spy(obs, knowledge):
            seen.append({r["at_epoch_end"] for p in knowledge["payees"] for r in p["releases"]})
            return real(obs, knowledge)

        for timing in harness.TIMINGS:
            seen.clear()
            with mock.patch.object(colluder, "Colluder", spy):
                harness.measure(self.worlds[timing][0], timing, KT, 1)
            self.assertEqual(seen, [{timing == "end"}] * 2, timing)    # the colluder and the shuffled control

    def test_story_22_28_both_timings_have_the_same_volume_and_about_the_same_sweep_share(self):
        for timing in harness.TIMINGS:
            swept = payees = 0
            for w in self.worlds[timing]:
                for e in range(1, harness.EPOCHS):
                    self.assertAlmostEqual(sum(p["epoch"] == e for p in w.payments), 1000, delta=10)
                for p in harness.Truth(w).payees.values():
                    if p["epoch"] < harness.EPOCHS - 1:
                        payees += 1
                        swept += p["swept"]
            self.assertAlmostEqual(swept / payees, 0.8, delta=0.1, msg=timing)

    def test_story_22_28_the_breakdown_counts_say_what_they_are_named(self):
        # under the spread timing a sweep is at age 0 and no join can claim it; at the epoch's end it is visible
        for name in ("wrong_sweep", "alone_sweep"):
            self.assertEqual(self.total("spread", name), 0, name)
            self.assertGreater(self.total("end", name), 0, name)
        for timing in harness.TIMINGS:
            self.assertGreater(self.total(timing, "reached_swept"), 0)
            for rows in self.rows[timing]:
                for r in rows.values():
                    self.assertLessEqual(r["reached_swept"], min(r["reached"], r["swept_with_spend"]))
                    self.assertEqual(r["alone_matched"], r["alone_right"] + r["alone_sweep"] + r["alone_other"])

    # ---- the measure and the controls ---------------------------------------------------------------------------------
    def test_story_22_28_the_truth_keeps_the_sweep_out_of_ordinary_spending(self):
        for w in self.worlds["spread"] + self.worlds["end"]:
            t = harness.Truth(w)
            by_id = {p["id"]: p for p in w.payments}
            for person, p in t.payees.items():
                if p["swept"]:
                    self.assertNotIn(p["sweep"], p["ordinary"])
                    self.assertEqual(t.verdict(person, p["sweep"]), "sweep")
                    moved = by_id[p["sweep"][0]]["outputs"][0]
                    i = w.input_of.get(moved)
                    if i is not None:
                        key = (w.payments[i]["id"], w.payments[i]["inputs"].index(moved))
                        self.assertEqual(t.verdict(person, key), "reached")
                elif p["nid"] in w.input_of:
                    q = w.payments[w.input_of[p["nid"]]]
                    self.assertEqual(t.verdict(person, (q["id"], q["inputs"].index(p["nid"]))), "reached")
                self.assertEqual(t.verdict(person, ("no such payment", 0)), "other")

    def test_story_22_28_every_payee_is_counted_once(self):
        for timing in harness.TIMINGS:
            for rows, w in zip(self.rows[timing], self.worlds[timing]):
                for e, r in rows.items():
                    self.assertEqual(r["payees"], sum(1 for n in w.notes.values() if n["public"] == "release" and n["stamp"] == e))
                    wrong = r["wrong_sweep"] + r["wrong_other"]
                    self.assertEqual(r["claims"], r["reached"] + wrong)
                    self.assertEqual(r["payees"], r["claims"] + r["ambiguous"] + r["none"])
                    self.assertLessEqual(r["reached"], r["with_spend"])
                obs = observer.Observer(statement.validate_chain(model.public_view(w, True)), KT)
                claims = colluder.Colluder(obs, harness.knowledge_of(w, harness.Truth(w), timing)).claims()
                self.assertEqual(sum(r["ambiguous"] for r in rows.values()), sum(c["candidates"] > 1 for c in claims))
                self.assertEqual(sum(r["none"] for r in rows.values()), sum(c["candidates"] == 0 for c in claims))

    def test_story_22_28_the_oracle_reaches_all_and_chance_reaches_about_nothing(self):
        for timing in harness.TIMINGS:
            self.assertGreater(self.total(timing, "with_spend"), 50)
            self.assertEqual(self.total(timing, "oracle_made"), self.total(timing, "with_spend"))
            self.assertEqual(self.total(timing, "oracle_right"), self.total(timing, "with_spend"))
            for name in ("shuffled", "guess"):
                expected = self.total(timing, f"{name}_expected")
                self.assertLessEqual(self.total(timing, f"{name}_right"), expected + 4 * expected ** 0.5 + 1)
                self.assertLess(expected, self.total(timing, "reached") / 10)
            # the colluder with its knowledge is far from chance
            self.assertGreater(self.total(timing, "reached"), 10 * (self.total(timing, "shuffled_right") + 1))

    def test_story_22_28_shuffled_knowledge_hands_out_the_same_releases(self):
        import random
        w = self.worlds["spread"][0]
        k = harness.knowledge_of(w, harness.Truth(w), "spread")
        s = harness.shuffled(k, random.Random(5))
        names = lambda x: [p["releases"][0]["commitment"] for p in x["payees"]]
        self.assertEqual(sorted(names(k)), sorted(names(s)))
        self.assertNotEqual(names(k), names(s))
        self.assertEqual([p["person"] for p in k["payees"]], [p["person"] for p in s["payees"]])
        colluder.validate_knowledge(s, observer.Observer(model.public_view(w), KT).pub_list)

    # ---- the interval (22.24's) and the report ----------------------------------------------------------------------
    def test_story_22_28_the_interval_is_22_24s(self):
        self.assertIs(rep.share, report_volumes.share)
        self.assertIs(rep.seed_half_width, report_volumes.seed_half_width)
        lo, hi = run_volumes.wilson(50, 100)
        self.assertAlmostEqual(lo, 0.40383, places=5)
        self.assertAlmostEqual(hi, 0.59617, places=5)
        self.assertEqual(rep.share(50, 100), "50.0 % [40.4, 59.6]")
        self.assertEqual(rep.share(0, 0), "n/a")

    def test_story_22_28_the_report_columns_use_the_right_counts(self):
        r = dict.fromkeys(harness.COUNTS, 0)
        r.update(payees=100, swept=80, with_spend=50, claims=40, reached=30, reached_swept=24, wrong_sweep=7, wrong_other=3,
                 ambiguous=5, none=55, alone_right=10, alone_sweep=2, alone_other=1)
        cell = dict(per_seed={"1": {"1": [100, 30]}})
        row = rep.main_row(cell, 1, r, True)
        self.assertEqual([row[5], row[7], row[8], row[9]],
                         [rep.share(30, 100), rep.share(30, 50), "7 / 3", rep.share(10, 40)])
        self.assertEqual([row[4], row[6], row[10], row[11]], ["30", "30.0 to 30.0 (sd 0.0)", "5", "55"])
        self.assertEqual(rep.split_row(1, r, True), ["1", rep.share(24, 80), rep.share(6, 20)])
        self.assertEqual(rep.named_row(1, r, True), ["1", rep.share(10, 100), "2 / 1"])

    def test_story_22_28_a_control_that_claims_nothing_fails(self):
        cell = rc.new_cell(1000, "spread", (1,))
        rc.add_seed(cell, 1, self.rows["spread"][0])
        for r in cell["totals"].values():
            r["shuffled_claims"] = r["shuffled_right"] = r["guess_made"] = r["guess_right"] = 0
        self.assertEqual(len(rep.controls_hold({(1000, "spread"): cell})), 2)

    def test_story_22_28_a_run_never_overwrites_cells(self):
        with tempfile.TemporaryDirectory() as out:
            rc.save(out, rc.new_cell(100, "spread", (1,)))
            with contextlib.redirect_stderr(io.StringIO()), self.assertRaises(SystemExit):
                rc.main(["--out", out, "--volumes", "100"])

    def test_story_22_28_every_cell_has_five_seeds_or_more(self):
        for v in rc.VOLUMES:
            self.assertGreaterEqual(len(rc.seeds_for(v)), 5)
            self.assertGreaterEqual(len(rc.seeds_for(v)) * rc.releases_per_epoch(v), run_volumes.TARGET_POOLED)

    def test_story_22_28_the_report_marks_the_last_epoch_and_checks_the_controls(self):
        cells = {}
        for timing in harness.TIMINGS:
            cell = rc.new_cell(1000, timing, (1, 2, 3, 4))
            for seed, rows in zip((1, 2, 3), self.rows[timing]):
                rc.add_seed(cell, seed, rows)
            cells[(1000, timing)] = cell
        self.assertEqual([q for _e, _r, q in rep.rows_of(cells[(1000, "spread")])], [True] * 4 + [False])
        last = rep.rows_of(cells[(1000, "spread")])[-1]
        self.assertEqual(rep.main_row(cells[(1000, "spread")], *last)[4:], [rep.NO_LATER] * 8)
        self.assertEqual(rep.controls_hold(cells), [])
        text = rep.render(cells, (1000, 10000))
        for needed in (rc.CANNOT_SHOW, "3 of 4 seeds (PARTIAL)", "10000 an epoch, spread: NOT RUN", "Controls HOLD.",
                       "NOT RUN: the fix is not built (22.13)", "ruled NO (D-837 item 3)", "observer alone", "shuffled knowledge"):
            self.assertIn(needed, text)
        a, b = (cells[(1000, t)]["totals"]["1"] for t in ("spread", "end"))      # the timing table: spread, then end
        self.assertIn(" | ".join(["| 1000", "1"] + [rep.share(x["reached"], x[d]) for d in ("with_spend", "payees")
                                                    for x in (a, b)]) + " |", text)
        broken = copy.deepcopy(cells)
        broken[(1000, "spread")]["totals"]["1"]["oracle_right"] -= 1
        broken[(1000, "end")]["totals"]["1"]["shuffled_right"] += 1000
        self.assertEqual(len(rep.controls_hold(broken)), 2)
        self.assertIn("CONTROLS FAILED", rep.render(broken, (1000,)))


if __name__ == "__main__":
    unittest.main()
