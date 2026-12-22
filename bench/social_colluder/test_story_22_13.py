"""Story 22.13 tests: `cd bench/social_colluder && python3 -m unittest -k story_22_13_`. Every test name begins story_22_13_.

Each test says, in its comment, the wrong behaviour it would let through. The mutants of the spec's T9 (the arm's policy swapped for today's; the order of events
ignored; a two-input payment over two persons; the name leaked into an attack; the partner threshold ignored) each turn one of these red.
"""
import ast
import contextlib
import copy
import inspect
import io
import json
import os
import re
import tempfile
import unittest
from unittest import mock

import arms
import attacks
import colluder
import harness
import harness_arms as ha
import model
import observer
import profiles
import report_arms as rep
import run_arms as ra
import run_colluder as rc
import run_volumes
import standing
import statement
from ktable import FEE_ONE_INPUT as F1, FEE_ONE_INPUT_FIRST as F1_FIRST, FEE_TWO_INPUT as F2, load_k_table, owed

KT = load_k_table()
POPS = profiles.load_populations()
A = 50 * 10 ** 9           # a 50 AGC release
VOL, SEEDS = 300, (1, 2, 3)


def hexes(n):
    return f"{n:064x}"


class Chain:
    """A hand-built public chain on the LIVE wire (no age): one block an epoch, only the fields of 22.1's statement."""

    def __init__(self, epochs=5):
        self.blocks = [dict(height=e, epoch=e, note_root=hexes(10_000 + e), public_notes=[], payments=[]) for e in range(epochs)]
        self.n = 0

    def new(self):
        self.n += 1
        return hexes(self.n)

    def release(self, epoch, amount):
        c = self.new()
        self.blocks[epoch]["public_notes"].append(dict(kind="release", commitment=c, amount=amount, stamp=epoch))
        return dict(commitment=c, amount=amount, epoch=epoch, at_epoch_end=False)

    def pay(self, epoch, ins, fee):
        """A payment in `epoch` spending notes `ins` = [(amount, age)]; `owed` is what the frozen k table says (0 at age 0). Returns its id."""
        pid = self.new()
        inputs = [dict(nullifier=self.new(), city=0, owed=owed(a, KT.k(g)) if g else 0) for a, g in ins]
        self.blocks[epoch]["payments"].append(dict(id=pid, root=self.blocks[0]["note_root"], epoch=epoch, fee=fee, inputs=inputs, outputs=[self.new(), self.new()]))
        return pid

    def spend(self, epoch, amount, age, fee=F1):
        return self.pay(epoch, [(amount, age)], fee)

    def observer(self):
        return observer.Observer(statement.validate_chain(dict(format=statement.FORMAT, blocks=copy.deepcopy(self.blocks))), KT)


def ids_of(obs, idxs):
    return sorted(obs.spends[i].tx.id for i in idxs)


class FakeTruth:
    """A verdict that calls exactly one spend key `reached` and the rest `other`."""

    def __init__(self, key):
        self.key = key

    def verdict(self, person, key, money=False):
        return "reached" if key == self.key else "other"


class Story2213(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.w = {(t, arm): [standing.generate_standing(VOL, t, arm, s, KT, POPS, 0.2, 0.3) for s in SEEDS] for t in standing.TIMINGS for arm in standing.ARMS}
        cls.big = {arm: standing.generate_standing(1000, "spread", arm, 1, KT, POPS, 0.2, 0.0) for arm in ("today", "a", "b")}

    def worlds(self, timing, arm):
        return self.w[(timing, arm)]

    @classmethod
    def big_rows(cls, arm):
        if not hasattr(cls, "_big_rows"):
            cls._big_rows = {}
        if arm not in cls._big_rows:
            cls._big_rows[arm] = ha.measure_arm(cls.big[arm], "spread", KT, 1)
        return cls._big_rows[arm]

    def every(self):
        return [(t, arm, w) for (t, arm), ws in self.w.items() for w in ws]

    # ---- the world ------------------------------------------------------------------------------------------------
    def test_story_22_13_the_standing_world_gives_every_arm_the_same_persons_releases_and_ordinary_events(self):
        # the wrong behaviour: an arm that changes who exists, what a release pays, when it comes or which worker gets it (a different world, not a different policy)
        for timing in standing.TIMINGS:
            for i in range(len(SEEDS)):
                base = self.worlds(timing, "today")[i]
                for arm in standing.ARMS:
                    w = self.worlds(timing, arm)[i]
                    self.assertEqual([p.city for p in w.persons], [p.city for p in base.persons])
                    self.assertEqual([(r.epoch, r.k, r.worker, r.amount, r.t, r.sweeps_it, r.frac_s, r.frac_m) for r in w.releases],
                                     [(r.epoch, r.k, r.worker, r.amount, r.t, r.sweeps_it, r.frac_s, r.frac_m) for r in base.releases])
                    self.assertEqual(w.schedule, base.schedule)
                    self.assertEqual([w.stats[e]["ord_events"] for e in w.stats], [base.stats[e]["ord_events"] for e in base.stats])
        self.assertEqual(len(self.worlds("spread", "today")[0].schedule[1]), VOL)        # `volume` ordinary events an epoch
        self.assertEqual(self.worlds("spread", "today")[0].schedule[0], [])             # epoch 0 only creates notes

    def test_story_22_13_the_events_of_an_epoch_run_in_time_order_and_a_note_exists_before_it_is_spent(self):
        # the wrong behaviour: the order inside an epoch ignored (a payment spending a note made later in the epoch, or the block's list out of time order)
        for _t, arm, w in self.every():
            for b in w.blocks:
                ts = [w.payments[i]["t"] for i in b["payments"]]
                self.assertEqual(ts, sorted(ts), arm)
            for p in w.payments:
                for nid in p["inputs"]:
                    n = w.notes[nid]
                    self.assertTrue(n["stamp"] < p["epoch"] or n["t"] < p["t"], (arm, p["kind"], n["t"], p["t"]))
                    self.assertEqual(p["ages"][p["inputs"].index(nid)], p["epoch"] - n["stamp"])
                self.assertEqual(sum(w.notes[i]["amount"] for i in p["inputs"]),
                                 sum(w.notes[o]["amount"] for o in p["outputs"]) + sum(p["owed"]) + p["fee"])      # value is conserved
        self.assertTrue(all(len(b["payments"]) == 0 for b in self.worlds("spread", "today")[0].blocks[:1]))        # epoch 0: no payment

    def test_story_22_13_a_two_input_payment_spends_two_notes_of_one_person(self):
        # the wrong behaviour: a two-input payment over two persons' notes (22.20's stated limit; the circuit has ONE key)
        seen = 0
        for _t, _arm, w in self.every():
            for p in w.payments:
                owners = {w.notes[i]["owner"] for i in p["inputs"]}
                self.assertEqual(owners, {p["person"]})
                seen += len(p["inputs"]) == 2
                self.assertEqual(p["fee"], F1 if len(p["inputs"]) == 1 else F2)
        self.assertGreater(seen, 0)

    def test_story_22_13_arm_today_reproduces_22_28_on_the_old_world_for_the_committed_seeds(self):
        # the wrong behaviour: an extended harness whose arm (c) no longer gives 22.28's committed figures
        seen = []
        real = model.public_view
        for timing in standing.TIMINGS:
            with open(os.path.join(rep.COMMITTED_22_28, f"{timing}_100.json")) as f:
                old = json.load(f)
            for seed in (1, 2, 3):
                with mock.patch.object(model, "public_view", side_effect=lambda world, publish=True: seen.append(publish) or real(world, publish)):
                    rows = ha.regression(100, timing, seed, KT, POPS)
                self.assertEqual({str(e): [r["payees"], r["reached"]] for e, r in rows.items()}, old["per_seed"][str(seed)])
        self.assertEqual(set(seen), {True})                                             # the age PUBLISHED: the regression cell's reading

    # ---- the arms -------------------------------------------------------------------------------------------------
    def test_story_22_13_arm_a_merges_the_swept_note_with_an_age_zero_partner_and_only_when_one_exists(self):
        # the wrong behaviour: a merge with no partner, a partner below the threshold or made later, or the partner threshold ignored
        merges = 0
        for w in self.worlds("spread", "a"):
            pay = {p["id"]: p for p in w.payments}
            for r in w.releases:
                self.assertEqual(r.merge_pid is not None, r.feasible_a)                 # a merge exactly when a partner existed
                if r.merge_pid is None:
                    continue
                merges += 1
                p = pay[r.merge_pid]
                self.assertEqual((p["ages"], p["owed"], p["fee"], p["kind"]), ([0, 0], [0, 0], F2, "merge"))
                self.assertEqual({w.notes[i]["owner"] for i in p["inputs"]}, {r.worker})
                self.assertIn(r.swept_nid, p["inputs"])
                partner = w.notes[next(i for i in p["inputs"] if i != r.swept_nid)]
                self.assertGreaterEqual(partner["amount"], standing.PARTNER_MIN_SHARE * r.amount)
                self.assertEqual(partner["stamp"], r.epoch)
                self.assertLess(partner["t"], p["t"])
                self.assertIn(partner["kind"], ("received", "change"))
                self.assertEqual(w.notes[p["outputs"][0]]["amount"] + w.notes[p["outputs"][1]]["amount"], sum(w.notes[i]["amount"] for i in p["inputs"]) - F2)
        self.assertGreater(merges, 0)
        # the partner rule on hand-built holdings (nid, amount, stamp, made_at, kind)
        held = [(1, 10 * 10 ** 9, 1, 0.2, "received"), (2, 30 * 10 ** 9, 1, 0.3, "change"), (3, 40 * 10 ** 9, 1, 0.9, "received"), (4, 40 * 10 ** 9, 0, 0.1, "received"),
                (5, 45 * 10 ** 9, 1, 0.1, "coinbase"), (6, 2 * 10 ** 9, 1, 0.1, "received"), (7, 20 * 10 ** 9, 1, 0.1, "received")]
        self.assertEqual(arms.pick_partner(held, 7, 1, 0.5, A, 0.25), 2)               # the largest of the eligible; not later, not older, not public, not the swept note
        self.assertIsNone(arms.pick_partner(held, 7, 1, 0.5, A, 1.0))                  # a threshold of the whole release: none
        self.assertEqual(arms.pick_partner(held, 7, 1, 0.5, A, 0.1), 2)
        self.assertIsNone(arms.pick_partner([], 7, 1, 0.5, A, 0.25))

    def test_story_22_13_arm_a_is_infeasible_for_an_epoch_end_release(self):
        # the wrong behaviour: a merge claimed at age 0 for a release that cannot be swept at age 0
        for w in self.worlds("end", "a") + self.worlds("end", "today"):
            self.assertFalse(any(r.feasible_a for r in w.releases))
            self.assertFalse(any(p["kind"] == "merge" for p in w.payments))
            sweeps = [p for p in w.payments if p["kind"] == "sweep"]
            self.assertTrue(sweeps)
            self.assertTrue(all(p["ages"] == [1] and p["owed"][0] > 0 for p in sweeps))   # the sweep is the next epoch's first act, at age 1
            self.assertTrue(all(p["t"] == 0.0 for p in sweeps))

    def test_story_22_13_arm_b_spends_the_release_directly_only_in_a_payment_it_covers_alone(self):
        # the wrong behaviour: a direct payment the release cannot cover, one that leaves no change, one at age 1 or more, or one under the epoch-end timing
        direct = 0
        for w in self.worlds("spread", "b") + [self.big["b"]]:
            pay = {p["id"]: p for p in w.payments}
            for r in w.releases:
                if r.direct_pid is None:
                    continue
                direct += 1
                p = pay[r.direct_pid]
                self.assertEqual((p["inputs"], p["ages"], p["owed"], p["fee"], p["kind"]), ([r.nid], [0], [0], F1, "direct"))
                outs = sorted(w.notes[o]["amount"] for o in p["outputs"])
                self.assertEqual(sum(outs), r.amount - F1)
                self.assertGreater(outs[0], 0)                                          # a positive change: `covers_alone` is strict
                self.assertEqual(w.notes[p["outputs"][0]]["owner"] == r.worker or w.notes[p["outputs"][1]]["owner"] == r.worker, True)
                self.assertGreater(p["t"], r.t)
        self.assertGreater(direct, 0)
        for w in self.worlds("end", "b"):
            self.assertFalse(any(p["kind"] == "direct" for p in w.payments))
        self.assertTrue(arms.covers_alone(A - F1 - 1, A, F1))
        self.assertFalse(arms.covers_alone(A - F1, A, F1))
        self.assertFalse(arms.covers_alone(A, A, F1))

    def test_story_22_13_arm_b_strict_never_spends_a_release_at_age_one_or_more_and_counts_what_it_strands(self):
        # the wrong behaviour: a release spent at age 1 or more under Jean's condition, or a stranded release not counted
        for timing in standing.TIMINGS:
            for w in self.worlds(timing, "b_strict"):
                releases = {r.nid: r for r in w.releases if r.epoch >= 1}
                for p in w.payments:
                    for nid, age in zip(p["inputs"], p["ages"]):
                        self.assertFalse(nid in releases and age >= 1)
                stranded = [r for r in releases.values() if r.stranded]
                self.assertTrue(all(r.nid not in w.input_of for r in stranded))
                self.assertEqual(sum(w.stats[e]["stranded"] for e in w.stats), len(stranded))
                self.assertAlmostEqual(sum(w.stats[e]["stranded_agc"] for e in w.stats), sum(r.amount for r in stranded) / 10 ** 9)
                self.assertTrue(all(r.stranded or r.done == "direct" for r in releases.values()))
                if timing == "end":
                    self.assertEqual(len(stranded), len(releases))                      # every release of the epoch-end timing is stranded
        sweeps_b = [p for w in self.worlds("end", "b") for p in w.payments if p["kind"] == "sweep"]
        self.assertTrue(any(a == 1 for p in sweeps_b for a in p["ages"]))              # (b) non-strict does spend a release at age 1

    def test_story_22_13_the_arms_differ_only_by_their_own_policy_on_common_random_numbers(self):
        # the wrong behaviour: arms that diverge before their own act (a policy that leaks into the draws), or a (b) that is today's under another name
        for i in range(len(SEEDS)):
            t, a = self.worlds("spread", "today")[i], self.worlds("spread", "a")[i]
            first = next((k for k, p in enumerate(a.payments) if p["kind"] == "merge"), len(a.payments))
            for k in range(first):
                x, y = t.payments[k], a.payments[k]
                self.assertEqual((x["epoch"], x["t"], x["kind"], x["inputs"], x["outputs"]), (y["epoch"], y["t"], y["kind"], y["inputs"], y["outputs"]))
                self.assertEqual([t.notes[o]["amount"] for o in x["outputs"]], [a.notes[o]["amount"] for o in y["outputs"]])
            if first == len(a.payments):
                self.assertEqual(len(t.payments), len(a.payments))
        kinds = {arm: sum(p["kind"] == "direct" for w in self.worlds("spread", arm) + [self.big.get(arm)] if w for p in w.payments) for arm in standing.ARMS if arm != "a"}
        self.assertEqual(kinds["today"], 0)
        self.assertGreater(kinds["b"], 0)

    # ---- the attacks ----------------------------------------------------------------------------------------------
    def test_story_22_13_the_anonymous_single_spend_join_names_no_person_and_scores_right_and_wrong(self):
        # the wrong behaviour: a join that needs a name, or a claim made on two candidates, or a wrong claim scored as right
        ch = Chain()
        ch.release(1, A)
        ok = ch.spend(2, A - F1, 1)
        obs = ch.observer()
        cands = attacks.anon_candidates(obs, A, 1)
        self.assertEqual(ids_of(obs, cands), [ok])
        self.assertEqual(list(inspect.signature(attacks.anon_candidates).parameters), ["obs", "amount", "epoch"])    # no person, no key, no timing
        key_of = {s.idx: (s.tx.id, s.i) for s in obs.spends}
        row = {"all": dict.fromkeys(ha.COUNTS, 0)}
        ha._score_set(row, ("all",), "anon", FakeTruth((ok, 0)), "p", key_of, cands)
        self.assertEqual((row["all"]["anon_claims"], row["all"]["anon_reached"], row["all"]["anon_wrong_other"]), (1, 1, 0))
        ha._score_set(row, ("all",), "anon", FakeTruth(("someone else", 0)), "p", key_of, cands)
        self.assertEqual((row["all"]["anon_claims"], row["all"]["anon_reached"], row["all"]["anon_wrong_other"]), (2, 1, 1))
        decoy = ch.spend(3, A, 2)                                                       # a second candidate for the release spent as it is
        obs2 = ch.observer()
        both = attacks.anon_candidates(obs2, A, 1)
        self.assertIn(decoy, ids_of(obs2, both))
        self.assertGreater(len(both), 1)
        ha._score_set(row, ("all",), "anon", FakeTruth((ok, 0)), "p", {s.idx: (s.tx.id, s.i) for s in obs2.spends}, both)
        self.assertEqual((row["all"]["anon_claims"], row["all"]["anon_ambiguous"]), (2, 1))   # two candidates: no claim
        ha._score_set(row, ("all",), "anon", FakeTruth((ok, 0)), "p", key_of, [])
        self.assertEqual(row["all"]["anon_none"], 1)

    def test_story_22_13_the_amount_range_join_counts_its_candidates(self):
        # the wrong behaviour: a range that admits a spend too small to be the merged note, or a candidate count that is not the count
        ch = Chain()
        ch.release(1, A)
        big = ch.spend(2, A, 1)
        ch.spend(2, A // 10, 1)
        ch.spend(2, A // 2, 1)
        obs = ch.observer()
        got = attacks.range_candidates(obs, A, 1)
        self.assertEqual(ids_of(obs, got), [big])
        ch.spend(3, A + 10 ** 9, 2)
        obs2 = ch.observer()
        self.assertEqual(len(attacks.range_candidates(obs2, A, 1)), 2)
        rows = ha.measure_arm(self.worlds("spread", "a")[2], "spread", KT, 3)
        for e in range(1, 5):                                                           # on a world every payee falls in exactly one bucket, per group
            for g in ("all", "use_a"):
                r = rows[e][g]
                self.assertEqual(r["rng_0"] + r["rng_1"] + r["rng_2"] + r["rng_3"], r["payees"])

    def test_story_22_13_the_age_zero_picker_reports_its_precision_and_its_set_size(self):
        # the wrong behaviour: a picker that names a payment with an age, or a one-input payment, or whose recall of the merges is not total
        ch = Chain()
        merge = ch.pay(2, [(A, 0), (A // 2, 0)], F2)
        ch.pay(2, [(A, 1), (A // 2, 0)], F2)
        ch.pay(2, [(A, 0)], F1)
        obs = ch.observer()
        self.assertEqual([obs.txs[i].id for i in attacks.picker(obs, 2)], [merge])
        self.assertEqual(attacks.picker(obs, 3), [])
        w = self.worlds("spread", "a")[2]
        rows = ha.measure_arm(w, "spread", KT, 3)
        total = 0
        for e, r in rows.items():
            wr = r["world"]
            self.assertEqual(wr["picked_merges"], wr["merges_made"])                    # recall 100 % by construction
            self.assertLessEqual(wr["picked_merges"], wr["picked"])                     # the set size is at least the merges in it
            self.assertEqual(wr["picked"], wr["picked_merges"] + wr["picked_ordinary"])    # a sweep and a direct payment have ONE input: only merges and ordinary payments are picked
            total += wr["merges_made"]
        self.assertGreater(total, 0)

    def test_story_22_13_the_pair_sum_join_finds_both_outputs_of_a_direct_payment(self):
        # the wrong behaviour: a pair join that misses the two outputs, makes a claim on two pairs, or ignores the first-payment fee
        x = 20 * 10 ** 9
        for fee in (F1, F1_FIRST):
            ch = Chain()
            ch.release(1, A)
            s1 = ch.spend(2, x, 1)
            s2 = ch.spend(2, A - fee - x, 1)
            ch.spend(2, 7 * 10 ** 9, 1)                                                 # a spend that pairs with nothing
            obs = ch.observer()
            pairs = attacks.pair_candidates(obs, A, 1)
            self.assertEqual(len(pairs), 1)
            self.assertEqual(ids_of(obs, pairs[0]), sorted([s1, s2]))
        ch.spend(2, A - F1_FIRST - x, 1)                                               # a second spend of the same amount: two pairs
        obs = ch.observer()
        self.assertEqual(len(attacks.pair_candidates(obs, A, 1)), 2)                    # no claim is made on two
        rows = self.big_rows("b")
        for e in range(1, 5):
            r = rows[e]["all"]
            self.assertLessEqual(r["pair_right"], r["direct_both"])                    # a right pair needs both outputs spent later
            self.assertEqual(r["pair_right"] + r["pair_wrong"], r["pair_claims"])

    def test_story_22_13_the_one_spent_output_join_is_a_necessary_condition_only(self):
        # the wrong behaviour: reading the one-output join as an identification (the set it leaves is large) or missing the true spend
        ch = Chain()
        ch.release(1, A)
        true = ch.spend(2, 12 * 10 ** 9, 1)
        ch.spend(2, 8 * 10 ** 9, 1)
        ch.spend(2, 3 * 10 ** 9, 1)
        ch.spend(2, A + 5 * 10 ** 9, 1)
        obs = ch.observer()
        idx = next(s.idx for s in obs.spends if s.tx.id == true)
        self.assertTrue(attacks.one_in_set(obs, A, 1, idx))                             # the true spend is always in the set ...
        self.assertEqual(attacks.one_count(obs, A, 1), 3)                               # ... and the set is not a name: three spends, never the big one
        self.assertEqual(attacks.one_bucket(3), "2-10")
        self.assertEqual([attacks.one_bucket(n) for n in (0, 1, 10, 11, 100, 101)], ["1", "1", "2-10", "11-100", "11-100", ">100"])
        rows = self.big_rows("b")
        for e in range(1, 5):
            r = rows[e]["all"]
            self.assertLessEqual(r["one_truth_in"], r["one_n"])
            self.assertEqual(r["one_b1"] + r["one_b2"] + r["one_b3"] + r["one_b4"], r["one_n"])
        # necessary for every spend whose amount the observer can read: the true spend is in the set unless it is an age-0 spend (no `owed`, so no readable amount)
        w = self.big["b"]
        obs = observer.Observer(statement.validate_chain(model.public_view(w, False)), KT)
        idx_of = {(s.tx.id, s.i): s.idx for s in obs.spends}
        checked, pay_of = 0, {p["id"]: i for i, p in enumerate(w.payments)}
        for r in w.releases:
            if r.epoch < 1 or r.direct_pid is None:
                continue
            for o in w.payments[pay_of[r.direct_pid]]["outputs"]:
                pi = w.input_of.get(o)
                if pi is None:
                    continue
                pay, j = w.payments[pi], w.payments[pi]["inputs"].index(o)
                checked += 1
                self.assertEqual(attacks.one_in_set(obs, r.amount, r.epoch, idx_of[(pay["id"], j)]), pay["ages"][j] >= 1)
        self.assertGreater(checked, 0)

    def test_story_22_13_a_later_spend_at_age_zero_is_modelled_and_scored(self):
        # the wrong behaviour: a model whose workers spend only at age 1 or more (the 22.28 limit that favoured the colluder), or a scorer that drops the age-0 spend
        found = 0
        for w in self.worlds("spread", "today"):
            self.assertGreater(sum(w.stats[e]["ord_age0"] for e in w.stats), 0)
            truth = ha.TruthArm(w)
            by_id = {p["id"]: p for p in w.payments}
            for person, t in truth.payees.items():
                for pid, j in t["ordinary"]:
                    p = by_id[pid]
                    if p["ages"][j] == 0 and p["kind"] == "ordinary":
                        found += 1
                        self.assertEqual(p["owed"][j], 0)                               # an age-0 spend shows no `owed`
                        self.assertEqual(truth.verdict(person, (pid, j)), "reached")
        self.assertGreater(found, 0)

    def test_story_22_13_feasibility_counts_are_taken_where_the_arm_could_act_not_where_it_did(self):
        # the wrong behaviour: a feasibility count that is just what the wallet did, so an arm that is never used reads as one that cannot be
        today = self.big["today"]
        self.assertTrue(any(r.feasible_b and r.direct_pid is None for r in today.releases))      # the world offered a covered payment today's wallet did not use
        self.assertTrue(any(r.feasible_a and r.merge_pid is None for r in today.releases))       # a partner existed that today's wallet did not merge
        b = self.big["b"]
        self.assertTrue(any(r.feasible_b for r in b.releases))
        self.assertEqual(sum(r.done == "direct" for r in b.releases), sum(r.direct_pid is not None for r in b.releases))
        rows = self.big_rows("today")
        total = lambda k: sum(rows[e]["all"][k] for e in rows)  # noqa: E731
        self.assertEqual(total("feasible_b"), sum(r.feasible_b for r in today.releases if r.epoch >= 1))
        self.assertEqual(total("done_direct"), 0)
        self.assertGreater(total("feasible_b"), 0)

    # ---- the scorer and the record --------------------------------------------------------------------------------
    def test_story_22_13_the_scorer_controls_hold_for_every_arm(self):
        # the wrong behaviour: a control that claims nothing passing, an oracle that is not right by construction, a shuffled or guessing colluder above chance
        cells = {}
        for arm in standing.ARMS:
            cell = ra.new_cell(VOL, "spread", 0.2, 0.3, arm, standing.PARTNER_MIN_SHARE, SEEDS)
            for seed, w in zip(SEEDS, self.worlds("spread", arm)):
                ra.add_seed(cell, seed, ha.measure_arm(w, "spread", KT, seed))
            cells[ra.cell_name("spread", VOL, 0.2, 0.3, arm)] = cell
        self.assertEqual(rep.controls_hold(cells), [])
        name = ra.cell_name("spread", VOL, 0.2, 0.3, "today")

        def broken(mutate):
            c = copy.deepcopy(cells)
            for r in c[name]["totals"].values():
                mutate(r["all"])
            return rep.controls_hold(c)

        self.assertTrue(broken(lambda a: a.update(oracle_made=0, oracle_right=0)))      # an oracle that claims nothing fails
        self.assertTrue(broken(lambda a: a.update(guess_made=0, guess_right=0)))        # a knows-nothing control that claims nothing fails
        self.assertTrue(broken(lambda a: a.update(shuffled_claims=0, shuffled_right=0)))   # a shuffled control that claims nothing, while the colluder claims, fails
        self.assertTrue(broken(lambda a: a.update(oracle_right=max(0, a["oracle_right"] - 1))))   # an oracle that is not right by construction fails
        self.assertTrue(broken(lambda a: a.update(guess_right=a["guess_made"] + 100)))   # a chance control far above chance fails

    def test_story_22_13_the_colluder_module_still_cannot_see_the_truth(self):
        # the wrong behaviour: the name or the truth leaking into an attack, or the colluder importing what holds the truth
        def imports(path):
            with open(path) as f:
                tree = ast.parse(f.read())
            names = set()
            for node in ast.walk(tree):
                if isinstance(node, ast.Import):
                    names.update(a.name for a in node.names)
                elif isinstance(node, ast.ImportFrom):
                    names.add(node.module)
            return names

        self.assertEqual(imports(os.path.join(colluder.HERE, "colluder.py")), {"bisect", "os", "sys", "ktable", "statement"})
        self.assertEqual(imports(os.path.join(colluder.HERE, "attacks.py")), {"bisect", "os", "sys", "ktable"})
        for fn in (attacks.lookup, attacks.anon_candidates, attacks.range_candidates, attacks.picker, attacks.pair_candidates, attacks.one_count, attacks.one_in_set):
            self.assertTrue(set(inspect.signature(fn).parameters) <= {"obs", "stamp", "amount", "epoch", "spend_idx"}, fn.__name__)
        with open(os.path.join(colluder.HERE, "attacks.py")) as f:
            tree = ast.parse(f.read())
        idents = ({n.id for n in ast.walk(tree) if isinstance(n, ast.Name)} | {n.arg for n in ast.walk(tree) if isinstance(n, ast.arg)}
                  | {n.attr for n in ast.walk(tree) if isinstance(n, ast.Attribute)})
        self.assertFalse(idents & {"person", "persons", "knowledge", "truth", "world", "release_of", "owner", "nid"})   # no name and no truth in any identifier
        self.assertEqual(colluder.ALLOWED["release"], {"commitment", "amount", "epoch", "at_epoch_end"})

    def test_story_22_13_every_cell_has_enough_seeds_and_the_report_quotes_no_all_epochs_share(self):
        # the wrong behaviour: a cell with too few seeds to say anything, or a share that mixes the last epoch (no later spends) with the rest
        for v in ra.VOLUMES:
            seeds = rc.seeds_for(v)
            self.assertGreaterEqual(len(seeds), run_volumes.MIN_SEEDS)
            self.assertGreaterEqual(len(seeds) * rc.releases_per_epoch(v), run_volumes.TARGET_POOLED)
            for t, a, q in ra.families():
                for arm, partner in ra.variants(a, q):
                    self.assertEqual(ra.new_cell(v, t, a, q, arm, partner, seeds)["seeds_planned"], seeds)
        cells = {}
        for arm in standing.ARMS:
            cell = ra.new_cell(VOL, "spread", 0.2, 0.3, arm, standing.PARTNER_MIN_SHARE, SEEDS)
            for seed, w in zip(SEEDS[:2], self.worlds("spread", arm)):
                ra.add_seed(cell, seed, ha.measure_arm(w, "spread", KT, seed))
            cells[ra.cell_name("spread", VOL, 0.2, 0.3, arm)] = cell
        text = rep.render(cells, (VOL,))
        self.assertIn("2 of 3 seeds (PARTIAL)", text)
        self.assertTrue(all("never all epochs" in ln for ln in text.splitlines() if "all epochs" in ln))
        heads = [ln for ln in text.splitlines() if ln.startswith("| today (c) |")]
        self.assertEqual([ln.split("|")[2].strip() for ln in heads[:5]], ["1", "2", "3", "4", "5"])
        self.assertIn(rep.NO_LATER, heads[4])                                           # the last epoch is marked, not quoted
        self.assertNotIn(rep.NO_LATER, heads[0])
        self.assertIn("NOT RUN", text)                                                  # the cells that did not run are named

    def test_story_22_13_a_run_never_overwrites_cells(self):
        # the wrong behaviour: a second run silently replacing measured cells
        with tempfile.TemporaryDirectory() as out:
            name = ra.planned_names([100])[0]
            ra.save(out, name, ra.new_regression_cell(100, "spread", (1,)))
            with contextlib.redirect_stderr(io.StringIO()), self.assertRaises(SystemExit):
                ra.main(["--out", out, "--volumes", "100"])
            self.assertTrue(os.path.exists(ra.cell_path(out, name)))

    def test_story_22_13_the_report_says_which_figures_are_modelled_and_that_no_design_is_chosen(self):
        # the wrong behaviour: an arm's figure read as a measurement of a built wallet, a recommendation written as a decision, or W-2's change left unsaid
        cells = {}
        for arm in standing.ARMS:
            cell = ra.new_cell(VOL, "spread", 0.2, 0.3, arm, standing.PARTNER_MIN_SHARE, SEEDS)
            ra.add_seed(cell, 1, ha.measure_arm(self.worlds("spread", arm)[0], "spread", KT, 1))
            cells[ra.cell_name("spread", VOL, 0.2, 0.3, arm)] = cell
        text = rep.render(cells, (VOL,))
        for needed in (ra.CANNOT_SHOW, "MODELLED", "No design is chosen", "Controls HOLD.", "Parameters", "Half-widths reached", "Regression: 22.28's world",
                       "J-anon", "amount-range join", "pair-sum join", "J-pair", "J-one", "picker", "Jean's condition", "D-205"):
            self.assertIn(needed, text)
        room = rep.render_room(cells, (VOL,))
        for needed in ("This page chooses nothing", "FOR THE FOUNDER", "CHANGES W-2", "ADDS to W-2", "never merging it with another note", "no change is built until the founder",
                       "one-sweep-per-anchor-root", "DW-1831", "MODELLED"):
            self.assertIn(needed, room)
        self.assertNotIn("recommend", room.lower())
        self.assertNotIn("we choose", room.lower())


if __name__ == "__main__":
    unittest.main()
