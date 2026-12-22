"""Story 22.20 tests: `cd bench/traffic_profiles && python3 -m unittest -v -k story_22_20_`. Every test name begins story_22_20_.
(22.1's own tests: `cd bench/linkage_observer && python3 -m unittest -k story_22_1_`.)"""
import json
import math
import os
import random
import tempfile
import unittest

import profiles
from profiles import PeopleProfile, generate_with_cities, hold_hazard, ladder_floor, load_populations
import cost
from truth import TruthWriter

import linkage_observer as lo
import model
import observer
from ktable import COIN, load_k_table

KT = load_k_table()
POPS = load_populations()


def world(volume=100, epochs=5, seed=1, **kw):
    kw.setdefault("city_populations", POPS)
    prof = PeopleProfile(volume, epochs=epochs, **kw)
    return prof, generate_with_cities(prof, KT, seed)


def spent_kinds(prof, w):
    """kind of every spent note, with the age at which it was spent."""
    out = []
    for pay in w.payments:
        for nid, age in zip(pay["inputs"], pay["ages"]):
            out.append((prof.kind[nid], age))
    return out


class Story2220(unittest.TestCase):
    def test_story_22_20_the_profile_is_a_subclass_of_22_1s_interface(self):
        self.assertTrue(issubclass(PeopleProfile, model.Profile))

    def test_story_22_20_the_roster_is_read_and_has_every_city(self):
        self.assertEqual(len(POPS), 28414)
        self.assertTrue(all(p > 0 for p in POPS))

    def test_story_22_20_the_hold_hazard_is_the_stated_mixture(self):
        f, m1, m2 = 0.7, 1.5, 8.0
        pmf = lambda a: f * (1 / m1) * (1 - 1 / m1) ** (a - 1) + (1 - f) * (1 / m2) * (1 - 1 / m2) ** (a - 1)
        surv = lambda a: f * (1 - 1 / m1) ** a + (1 - f) * (1 - 1 / m2) ** a
        for a in range(1, 12):
            self.assertAlmostEqual(hold_hazard(a, f, m1, m2), pmf(a) / surv(a - 1), places=12)
        hs = [hold_hazard(a, f, m1, m2) for a in range(1, 30)]
        self.assertTrue(all(x >= y - 1e-12 for x, y in zip(hs, hs[1:])), "a mixture of a fast and a slow geometric has a falling hazard")
        # control: one geometric (fast == slow) has a constant hazard, so the falling shape comes from the parameters
        flat = [hold_hazard(a, 0.5, 4.0, 4.0) for a in range(1, 10)]
        self.assertTrue(all(abs(x - 0.25) < 1e-12 for x in flat))

    def test_story_22_20_the_amount_ladder(self):
        self.assertEqual(ladder_floor(1.0), 1)
        self.assertEqual(ladder_floor(7.3), 5)
        self.assertEqual(ladder_floor(19.99), 10)
        self.assertEqual(ladder_floor(20.0), 20)
        self.assertEqual(ladder_floor(0.001), 0.01)

    def test_story_22_20_round_share_puts_amounts_on_the_ladder(self):
        def share_on_ladder(round_share):
            prof = PeopleProfile(10, round_share=round_share)
            rng = random.Random(7)
            vs = [prof.pay_amount(10**18, 0, rng) for _ in range(200)]
            return sum(1 for v in vs if v == round(ladder_floor(v / COIN) * COIN)) / len(vs)
        self.assertEqual(share_on_ladder(1.0), 1.0)
        self.assertLess(share_on_ladder(0.0), 0.2)

    def test_story_22_20_each_note_kind_takes_its_own_hazard(self):
        prof = PeopleProfile(10, bulk_hazard=0.91, dribble_hazard=0.07, foundation_hazard=0.41, release_hazard=0.23, change_hazard=0.31)
        for i, (kind, want) in enumerate((("coinbase", 0.91), ("foundation", 0.41), ("release", 0.23), ("change", 0.31), ("dust", 0.0))):
            prof.kind[i] = kind
            self.assertEqual(prof.hazard(i, 3), want, kind)

    def test_story_22_20_each_epoch_has_the_stated_volume(self):
        for n in (30, 100):
            prof, w = world(n, 5)
            for e in range(1, 5):
                self.assertEqual(len(w.blocks[e]["payments"]), n, f"volume {n} epoch {e}")
            self.assertEqual(len(w.blocks[0]["payments"]), 0)

    def test_story_22_20_the_profile_tracks_the_world_exactly(self):
        # the profile predicts the world's ids; a payment's change is the payer's, its recipient a new owner
        prof, w = world(60, 4)
        for pay in w.payments:
            rec, chg = pay["outputs"]
            self.assertEqual(prof.kind[rec], "received")
            self.assertIn(prof.kind[chg], ("change", "dust"))
            self.assertEqual(w.notes[chg]["owner"], w.notes[pay["inputs"][0]]["owner"])
            self.assertNotEqual(w.notes[rec]["owner"], w.notes[chg]["owner"])
        for nid, n in w.notes.items():
            if n["public"]:
                self.assertEqual(prof.kind[nid], n["public"])

    def test_story_22_20_award_workers_sweep_a_release_at_age_zero_with_zero_change(self):
        prof, w = world(100, 5, sweep_share=1.0)
        sweeps = [p for p in w.payments if len(p["inputs"]) == 1 and prof.kind[p["inputs"][0]] == "release" and p["ages"][0] == 0]
        self.assertTrue(sweeps)
        for p in sweeps:
            self.assertEqual(w.notes[p["outputs"][1]]["amount"], 0)
            self.assertGreater(w.notes[p["outputs"][0]]["amount"], 0)
        # share: sweep_share 1.0 sweeps every release created from epoch 1 on
        rels = [n for n in w.notes.values() if n["public"] == "release" and n["stamp"] >= 1]
        self.assertEqual(len(sweeps), len(rels))
        # control: sweep_share 0 gives no age-0 spend at all
        prof0, w0 = world(100, 5, sweep_share=0.0)
        self.assertFalse([1 for p in w0.payments if p["ages"][0] == 0])

    def test_story_22_20_miners_bulk_against_dribble(self):
        def share_spent_by_epoch_2(style, **kw):
            prof, w = world(100, 5, miner_style=style, **kw)
            cbs = [i for i, n in w.notes.items() if n["public"] == "coinbase" and n["stamp"] == 0]
            return sum(1 for i in cbs if i in w.input_of) / len(cbs)
        bulk, drib = share_spent_by_epoch_2("bulk"), share_spent_by_epoch_2("dribble")
        self.assertGreater(bulk, 2 * drib)
        # control: breaking the bulk parameter to the dribble value removes the difference
        broken = share_spent_by_epoch_2("bulk", bulk_hazard=0.08)
        self.assertLess(abs(broken - drib), 0.1)
        self.assertLess(broken, bulk)

    def test_story_22_20_change_is_respent_and_the_control_breaks_it(self):
        def share(h):
            prof, w = world(100, 6, change_hazard=h)
            ks = spent_kinds(prof, w)
            return sum(1 for k, _a in ks if k == "change") / len(ks)
        self.assertGreater(share(0.5), 3 * share(0.001))

    def test_story_22_20_holding_time_follows_the_mixture_parameters(self):
        def share_of_received_spent(**kw):
            prof, w = world(100, 5, **kw)
            rec = [i for i in w.notes if prof.kind.get(i) == "received" and w.notes[i]["stamp"] <= 2]
            return sum(1 for i in rec if i in w.input_of) / len(rec)
        quick = share_of_received_spent(fast_share=1.0, fast_mean=1.05)
        slow = share_of_received_spent(fast_share=0.0, slow_mean=30.0)
        self.assertGreater(quick, 2 * slow, (quick, slow))
        # control: the same parameters on both sides give the same shape
        a = share_of_received_spent(fast_share=0.0, slow_mean=30.0)
        self.assertEqual(a, slow)

    def test_story_22_20_cities_follow_the_roster_population(self):
        prof, w = world(300, 4)
        owners = {}
        for pay in w.payments:
            for j, nid in enumerate(pay["inputs"]):
                owners[w.notes[nid]["owner"]] = pay["cities"][j]
        cities = list(owners.values())
        self.assertGreater(len(set(cities)), 64, "population weighting gives far more than the 64 cities of the Zipf law")
        order = sorted(range(len(POPS)), key=lambda i: -POPS[i])
        top = set(order[:1000])
        expected = sum(POPS[i] for i in top) / sum(POPS)
        got = sum(1 for c in cities if c in top) / len(cities)
        self.assertLess(abs(got - expected), 0.08, (got, expected))
        # control: the Zipf(64) default of 22.1 never leaves its 64 cities
        zp = PeopleProfile(100, epochs=4, city_populations=None)
        zw = generate_with_cities(zp, KT, 1)
        zc = {c for pay in zw.payments for c in pay["cities"]}
        self.assertLessEqual(max(zc), 63)

    def test_story_22_20_the_city_patch_is_undone(self):
        saved = model._zipf_cumulative
        world(30, 3)
        self.assertIs(model._zipf_cumulative, saved)
        rp = model.RandomProfile(30, epochs=3)
        w = model.generate(rp, KT, 1)
        self.assertLessEqual(max(c for p in w.payments for c in p["cities"]), 63)

    def test_story_22_20_foundation_payments_are_at_least_one_agc(self):
        prof, w = world(60, 4, foundation_per_epoch=2)
        fnd = [n for n in w.notes.values() if n["public"] == "foundation"]
        self.assertEqual(len(fnd), 2 * 4)
        self.assertTrue(all(n["amount"] >= COIN for n in fnd))

    def test_story_22_20_conservation_holds_to_the_unit(self):
        prof, w = world(80, 4)
        for p in w.payments:
            total_in = sum(w.notes[i]["amount"] for i in p["inputs"])
            total_out = sum(w.notes[o]["amount"] for o in p["outputs"])
            self.assertEqual(total_in, total_out + sum(p["owed"]) + p["fee"])

    def test_story_22_20_the_truth_round_trips_through_22_1s_scorer(self):
        prof, w = world(60, 5)
        truth = model.truth_of(w)
        rep = lo.run_observer(model.public_view(w, True), truth, KT, 60, "model", (60, 60, 60), None, 1)
        c = rep["figures"]["controls"]
        self.assertEqual(c["oracle"]["precision"], 1.0)
        self.assertEqual(c["wrong"]["precision"], 0.0)
        self.assertEqual(c["oracle"]["false_positives"], 0)

    def test_story_22_20_the_live_truth_writer_makes_the_scorers_format(self):
        prof, w = world(40, 4)
        tw = TruthWriter()
        for p in w.payments:
            for j, nid in enumerate(p["inputs"]):
                tw.record(p["id"], j, w.notes[nid]["commitment"])
        self.assertEqual(tw.document(), model.truth_of(w))
        with self.assertRaises(ValueError):
            tw.record(w.payments[0]["id"], 0, "aa")
        with tempfile.TemporaryDirectory() as d:
            path = os.path.join(d, "t.json")
            tw.write(path)
            with open(path) as f:
                truth = json.load(f)
        rep = lo.run_observer(model.public_view(w, True), truth, KT, 40, "model", (40, 40, 40), None, 1)
        self.assertEqual(rep["figures"]["controls"]["oracle"]["precision"], 1.0)

    def test_story_22_20_the_cost_arithmetic(self):
        c = cost.cost(100, 6, 2.0)
        self.assertEqual(c["payments"], 600)
        self.assertAlmostEqual(c["seconds"], 1200.0)
        self.assertAlmostEqual(cost.cost(1000, 6, 2.0, parallel=4)["seconds"], 3000.0)
        p = cost.plan(2.0, parallel=1, epochs=6, budget_hours=4.0)
        fits = [r["fits_budget_cumulative"] for r in p["rows"]]
        self.assertEqual(fits, [True, True, False])  # 0.33 h + 3.3 h fit 4 h; 33 h does not
        self.assertAlmostEqual(p["rows"][2]["hours"], 10000 * 6 * 2.0 / 3600)
        for bad in ((0, 6, 2.0), (100, 0, 2.0), (100, 6, 0.0)):
            with self.assertRaises(ValueError):
                cost.cost(*bad)

    def test_story_22_20_a_profile_with_a_broken_parameter_is_refused(self):
        with self.assertRaises(ValueError):
            PeopleProfile(100, miner_style="sometimes")
        with self.assertRaises(ValueError):
            PeopleProfile(0)


def _wire(root, nullifier, out0, out1, epoch, city, fee, owed):
    # A one-input repeat payment in the wire of Story 24.7a (751 B, flag byte 0 at 150, no age on the wire): the layout of
    # `bench/linkage_observer/model.py` `parse_payment_wire`. It was the 778 B Story 14.8 layout until the owed run of 2026-12-10.
    b = bytearray(model.SIZE_ONE_INPUT)
    b[0:32] = root
    b[32:64] = nullifier
    b[64:96], b[96:128] = out0, out1
    b[128:132] = epoch.to_bytes(4, "little")
    b[132:134] = city.to_bytes(2, "little")
    b[134:142] = fee.to_bytes(8, "little")
    b[142:150] = owed.to_bytes(8, "little")
    b[150] = 0
    return bytes(b)


class Story2220Driver(unittest.TestCase):
    def setUp(self):
        import sys
        sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "testnet", "scripts"))
        import agc_traffic
        self.at = agc_traffic
        self.tmp = tempfile.TemporaryDirectory()
        self.kept = os.path.join(self.tmp.name, "kept")
        os.makedirs(self.kept)

    def tearDown(self):
        self.tmp.cleanup()

    def block_file(self, h, root, missing=False):
        if missing:
            return
        with open(os.path.join(self.kept, f"{h:020}.agcblock"), "wb") as f:
            f.write(b"\x00" * 50 + root + b"\x00" * 40)

    def test_story_22_20_export_chain_places_roots_epochs_notes_and_payments(self):
        from pathlib import Path
        import hashlib
        roots = {h: bytes([h]) * 32 for h in range(1, 5)}
        for h, r in roots.items():
            self.block_file(h, r)
        wire = _wire(roots[1], b"\x11" * 32, b"\x22" * 32, b"\x33" * 32, 0, 7, 695532, 5)
        pfile = os.path.join(self.tmp.name, "p.agcpay")
        with open(pfile, "wb") as f:
            f.write(wire)
        chain = self.at.export_chain([dict(file=pfile, included_height=3)], [dict(height=1, commitment="cc", amount=42)], 4, 2, Path(self.kept))
        self.assertEqual([b["height"] for b in chain["blocks"]], [0, 1, 2, 3, 4])
        for b in chain["blocks"]:
            self.assertEqual(b["epoch"], b["height"] // 2)
            if b["height"] > 0:
                self.assertEqual(b["note_root"], roots[b["height"]].hex(), "note_root is bytes 50..82 of the block file")
        self.assertEqual(chain["blocks"][1]["public_notes"], [dict(kind="coinbase", commitment="cc", amount=42, stamp=0)])
        self.assertEqual(len(chain["blocks"][3]["payments"]), 1)
        pay = chain["blocks"][3]["payments"][0]
        self.assertEqual(pay["epoch"], 1)
        self.assertEqual(pay["id"], model.parse_payment_wire(wire)["id"])
        self.assertEqual(pay["id"], hashlib.sha256(Path(pfile).read_bytes()).hexdigest(), "the driver's truth id is sha256 of the file")
        self.assertEqual(pay["root"], roots[1].hex())
        # the whole chain is valid for the observer's statement
        import statement
        statement.validate_chain(chain)

    def test_story_22_20_export_chain_refuses_a_missing_block_file_and_a_stray_height(self):
        from pathlib import Path
        for h in (1, 3):
            self.block_file(h, bytes([h]) * 32)       # height 2 has no file
        with self.assertRaises(ValueError):
            self.at.export_chain([], [], 3, 10, Path(self.kept))
        self.block_file(2, b"\x02" * 32)
        with self.assertRaises(ValueError):
            self.at.export_chain([], [dict(height=9, commitment="x", amount=1)], 3, 10, Path(self.kept))
        with self.assertRaises(ValueError):
            self.at.export_chain([dict(file="nofile", included_height=9)], [], 3, 10, Path(self.kept))

    def test_story_22_20_truth_writer_refuses_a_bad_index_and_a_bad_commitment(self):
        tw = TruthWriter()
        for args in (("fresh-a", 2, "aa"), ("fresh-b", 0, ""), ("fresh-c", 0, 123), ("fresh-d", 0, None)):
            with self.assertRaises(ValueError):
                tw.record(*args)
        self.assertEqual(tw.document()["spends"], [])

    def test_story_22_20_constructor_parameters_are_validated(self):
        for kw in (dict(mix=(0, 0, 1)), dict(fast_share=1.5), dict(fast_mean=0.5), dict(slow_mean=0), dict(sweep_share=-0.1), dict(pay_median_agc=0)):
            with self.assertRaises(ValueError, msg=str(kw)):
                PeopleProfile(100, **kw)
        with self.assertRaises(ValueError):
            hold_hazard(0, 0.7, 1.5, 8.0)
        with self.assertRaises(ValueError):
            profiles.population_cumulative([0, 0])


if __name__ == "__main__":
    unittest.main()
