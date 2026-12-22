"""Story 22.1 tests: `cd bench/linkage_observer && python3 -m unittest -v -k story_22_1_`. Every test name begins story_22_1_."""
import hashlib
import json
import os
import random
import re
import shutil
import tempfile
import unittest

import model
import observer
import report
import statement
import toy
import linkage_observer
from ktable import (COIN, DEFAULT_TABLE, FEE_ONE_INPUT, FEE_PRICE_PER_BYTE, FEE_TWO_INPUT, FEES_ALL, SCALE, SIZE_ONE_INPUT, SIZE_ONE_INPUT_FIRST,
                    SIZE_TWO_INPUT, SIZE_TWO_INPUT_FIRST, KTableError, amount_interval, load_k_table, owed as owed_of)
from scorer import Scorer, claims_from, pair_scores

KT = load_k_table()
HERE = os.path.dirname(os.path.abspath(__file__))


def pay(pid, epoch, ins, outs, root):
    """ins: [(city, amount, age)] -> a payment whose owed is the exact rule's."""
    inputs = []
    for j, (city, amount, age) in enumerate(ins):
        inputs.append(dict(nullifier=f"{pid}n{j}", city=city, owed=owed_of(amount, KT.k(age)), age=age))
    return dict(id=pid, root=root, epoch=epoch, fee=FEE_ONE_INPUT, inputs=inputs, outputs=outs)


def known_chain():
    """The small chain with a known answer: P (100 AGC, epoch 0) is paid by T1 (30 AGC to a recipient, the rest as change, city 5);
    the recipient's note is spent by U1 (city 9) and the change by U2 (city 5), both at age 1. D1 is a decoy whose outputs never move.
    Story 24.7a: the outputs are SLOTS with no role, and here T1's change is in slot 0 (`c1`) and the recipient's in slot 1 (`r1`): the truth says which."""
    A = 100 * COIN
    A2 = 7 * COIN + 770_000_000
    o1 = owed_of(A, KT.k(1))
    v = 30 * COIN
    chg = A - o1 - FEE_ONE_INPUT - v
    o2 = owed_of(A2, KT.k(1))
    chg2 = A2 - o2 - FEE_ONE_INPUT - COIN
    roots = ["aa" * 32, "bb" * 32, "cc" * 32]
    blocks = [
        dict(height=0, epoch=0, note_root=roots[0], payments=[], public_notes=[
            dict(kind="coinbase", commitment="P", amount=A, stamp=0), dict(kind="foundation", commitment="P2", amount=A2, stamp=0)]),
        dict(height=1, epoch=1, note_root=roots[1], public_notes=[], payments=[
            pay("T1", 1, [(5, A, 1)], ["c1", "r1"], roots[0]), pay("D1", 1, [(8, A2, 1)], ["d1", "d2"], roots[0])]),
        dict(height=2, epoch=2, note_root=roots[2], public_notes=[], payments=[
            pay("U1", 2, [(9, v, 1)], ["x1", "y1"], roots[1]), pay("U2", 2, [(5, chg, 1)], ["x2", "y2"], roots[1])]),
    ]
    truth = dict(format=model.TRUTH_FORMAT, spends=[
        dict(payment="T1", input=0, commitment="P"), dict(payment="D1", input=0, commitment="P2"),
        dict(payment="U1", input=0, commitment="r1"), dict(payment="U2", input=0, commitment="c1")], changes=[
        dict(payment="T1", commitment="c1"), dict(payment="D1", commitment="d2"), dict(payment="U1", commitment="y1"), dict(payment="U2", commitment="y2")])
    return dict(format=statement.FORMAT, source="test", blocks=blocks), truth


def sweep_chain():
    """L2: a release R (50 AGC) swept at age 0 by S, whose two outputs are spent at age 1."""
    A = 50 * COIN
    v = 20 * COIN
    chg = A - FEE_ONE_INPUT - v
    blocks = [
        dict(height=0, epoch=0, note_root="aa" * 32, payments=[], public_notes=[dict(kind="release", commitment="R", amount=A, stamp=0)]),
        dict(height=1, epoch=1, note_root="bb" * 32, public_notes=[], payments=[
            dict(id="S", root="aa" * 32, epoch=1, fee=FEE_ONE_INPUT, inputs=[dict(nullifier="Sn", city=3, owed=0, age=1 - 1)],
                 outputs=["s1", "s2"])]),
        dict(height=2, epoch=2, note_root="cc" * 32, public_notes=[], payments=[
            pay("U1", 2, [(3, v, 1)], ["x1", "y1"], "bb" * 32), pay("U2", 2, [(3, chg, 1)], ["x2", "y2"], "bb" * 32)]),
    ]
    # the sweep is at epoch 1 and its input was created in epoch 1 (age 0): R is stamped 1 for a sweep
    blocks[0]["public_notes"][0]["stamp"] = 1
    blocks[1]["public_notes"] = [dict(kind="release", commitment="R", amount=A, stamp=1)]
    blocks[0]["public_notes"] = []
    truth = dict(format=model.TRUTH_FORMAT, spends=[
        dict(payment="S", input=0, commitment="R"), dict(payment="U1", input=0, commitment="s1"), dict(payment="U2", input=0, commitment="s2")])
    return dict(format=statement.FORMAT, source="test", blocks=blocks), truth


class Story221(unittest.TestCase):
    # ---- the statement -------------------------------------------------------------------------------------------------
    def test_story_22_1_a_forbidden_field_is_refused(self):
        chain, _ = known_chain()
        statement.validate_chain(chain)  # the allowed chain passes
        for path, field in (("payment", "amount"), ("input", "amount"), ("input", "spent_note"), ("block", "keys"), ("public_note", "pk")):
            bad = json.loads(json.dumps(chain))
            tgt = {"payment": bad["blocks"][1]["payments"][0], "input": bad["blocks"][1]["payments"][0]["inputs"][0],
                   "block": bad["blocks"][1], "public_note": bad["blocks"][0]["public_notes"][0]}[path]
            tgt[field] = 1
            with self.assertRaises(statement.ForbiddenField, msg=f"{path}.{field}"):
                statement.validate_chain(bad)

    def test_story_22_1_age_published_for_some_inputs_only_is_refused(self):
        chain, _ = known_chain()
        del chain["blocks"][2]["payments"][0]["inputs"][0]["age"]
        with self.assertRaises(statement.ForbiddenField):
            statement.validate_chain(chain)

    def test_story_22_1_the_public_view_holds_no_private_amount(self):
        w = model.generate(model.RandomProfile(60, epochs=4), KT, 3)
        for publish in (True, False):
            view = model.public_view(w, publish)
            statement.validate_chain(view)
            text = json.dumps(view)
            n_amounts = text.count('"amount"')
            self.assertEqual(n_amounts, sum(len(b["public_notes"]) for b in view["blocks"]))  # only public notes carry one
            self.assertEqual('"age"' in text, publish)
            for b in view["blocks"]:
                for p in b["payments"]:
                    self.assertEqual(set(p), statement.ALLOWED["payment"])

    def test_story_22_1_the_observer_never_touches_the_truth(self):
        with open(os.path.join(HERE, "observer.py")) as f:
            code = "\n".join(ln for ln in f.read().split("\n") if not ln.strip().startswith("#"))
        code = code.split('"""', 2)[2]  # past the module docstring
        for word in ("import scorer", "from scorer", "import model", "from model", "truth_of", "spent_commit", "World", "world"):
            self.assertNotIn(word, code, word)

    # ---- the k table ---------------------------------------------------------------------------------------------------
    def test_story_22_1_a_k_table_that_fails_its_checksum_is_refused(self):
        d = tempfile.mkdtemp()
        try:
            bad = os.path.join(d, "k_table.bin")
            with open(DEFAULT_TABLE, "rb") as f:
                raw = bytearray(f.read())
            raw[40] ^= 1
            with open(bad, "wb") as f:
                f.write(raw)
            shutil.copy(DEFAULT_TABLE + ".sha256", bad + ".sha256")
            with self.assertRaises(KTableError):
                load_k_table(bad)
        finally:
            shutil.rmtree(d)

    def test_story_22_1_the_k_table_is_the_frozen_one(self):
        self.assertEqual(len(KT), 7910)
        self.assertEqual(KT.k(0), SCALE)
        self.assertEqual(KT.k(1), 995 * SCALE // 1000)
        self.assertEqual(KT.k(2), KT.k(1) * 995 // 1000)
        self.assertEqual(KT.k(10**6), 0)

    def test_story_22_1_the_amount_interval_is_exact(self):
        rng = random.Random(5)
        for age in (1, 2, 7, 40):
            k = KT.k(age)
            for _ in range(300):
                A = rng.randrange(10**6, 10**13)
                lo, hi = amount_interval(owed_of(A, k), k)
                self.assertTrue(lo <= A <= hi)
                self.assertEqual(owed_of(lo, k), owed_of(A, k))
                self.assertEqual(owed_of(hi, k), owed_of(A, k))
                self.assertNotEqual(owed_of(lo - 1, k), owed_of(A, k))
                self.assertNotEqual(owed_of(hi + 1, k), owed_of(A, k))
        self.assertIsNone(amount_interval(0, SCALE))  # age 0 carries no amount

    def test_story_22_1_the_fee_floor_is_the_reference_crates(self):
        with open(os.path.join(HERE, "..", "..", "reference", "phase1-math", "src", "lib.rs")) as f:
            lib = f.read()
        self.assertEqual(int(re.search(r"pub const FEE_PRICE_PER_BYTE: u128 = (\d+);", lib).group(1)), FEE_PRICE_PER_BYTE)
        # Story 24.7a (D-907): the sizes are the node's, read from the assertion that pins them in wire_pair.rs (751/1,551 and 793/1,593)
        with open(os.path.join(HERE, "..", "..", "node", "base_layer", "core", "src", "validation", "payment", "wire_pair.rs")) as f:
            wire = f.read()
        one = re.search(r"PAIR_WIRE_LEN == (\d+) && PAIR_FIRST_WIRE_LEN == ([\d_]+)", wire)
        two = re.search(r"PAIR_TWO_INPUT_WIRE_LEN == (\d+) && PAIR_TWO_INPUT_FIRST_WIRE_LEN == ([\d_]+)", wire)
        self.assertEqual((SIZE_ONE_INPUT, SIZE_ONE_INPUT_FIRST), (int(one.group(1)), int(one.group(2).replace("_", ""))))
        self.assertEqual((SIZE_TWO_INPUT, SIZE_TWO_INPUT_FIRST), (int(two.group(1)), int(two.group(2).replace("_", ""))))
        self.assertEqual((SIZE_ONE_INPUT, SIZE_ONE_INPUT_FIRST, SIZE_TWO_INPUT, SIZE_TWO_INPUT_FIRST), (751, 1551, 793, 1593))
        self.assertEqual(FEE_ONE_INPUT, 894 * 751)
        self.assertEqual(FEES_ALL, (894 * 751, 894 * 793, 894 * 1551, 894 * 1593))

    def test_story_22_1_the_k_table_checksum_file_matches_the_bytes(self):
        with open(DEFAULT_TABLE + ".sha256") as f, open(DEFAULT_TABLE, "rb") as g:
            self.assertEqual(hashlib.sha256(g.read()).hexdigest(), f.read().split()[0])

    # ---- the wire ------------------------------------------------------------------------------------------------------
    def test_story_22_1_a_payment_wire_is_read_at_all_four_lengths(self):
        # Story 24.7a (D-907): one input 751 B (flag 0) or 1,551 B (flag 1, the 800 B trailer); two inputs 793 B or 1,593 B. No age, no epk.
        le = lambda n, w: n.to_bytes(w, "little")

        def one(first):
            b = bytearray(SIZE_ONE_INPUT_FIRST if first else SIZE_ONE_INPUT)
            b[0:32], b[32:64], b[64:96], b[96:128] = bytes([1]) * 32, bytes([2]) * 32, bytes([3]) * 32, bytes([4]) * 32
            b[128:132], b[132:134], b[134:142], b[142:150] = le(77, 4), le(1234, 2), le(FEE_ONE_INPUT, 8), le(999, 8)
            b[150] = 1 if first else 0
            return bytes(b)

        def two(first):
            c = bytearray(SIZE_TWO_INPUT_FIRST if first else SIZE_TWO_INPUT)
            c[0:32], c[32:64], c[64:96] = bytes([5]) * 32, bytes([6]) * 32, bytes([7]) * 32
            c[96:128], c[128:160] = bytes([8]) * 32, bytes([9]) * 32
            c[160:164] = le(88, 4)
            c[164:166], c[166:174] = le(2, 2), le(300, 8)       # city_a, owed_a
            c[174:176], c[176:184] = le(4, 2), le(400, 8)       # city_b, owed_b
            c[184:192] = le(FEE_TWO_INPUT, 8)
            c[192] = 1 if first else 0
            return bytes(c)

        for first in (False, True):
            raw = one(first)
            p = model.parse_payment_wire(raw)
            self.assertEqual(len(raw), SIZE_ONE_INPUT_FIRST if first else SIZE_ONE_INPUT)
            self.assertEqual((p["epoch"], p["fee"], p["root"]), (77, FEE_ONE_INPUT, "01" * 32))
            self.assertEqual(p["inputs"], [dict(nullifier="02" * 32, city=1234, owed=999)])   # no age key
            self.assertEqual(p["outputs"], ["03" * 32, "04" * 32])                             # slot 0, slot 1
            self.assertEqual(p["id"], hashlib.sha256(raw).hexdigest())
            raw = two(first)
            q = model.parse_payment_wire(raw)
            self.assertEqual(len(raw), SIZE_TWO_INPUT_FIRST if first else SIZE_TWO_INPUT)
            self.assertEqual(q["epoch"], 88)
            self.assertEqual(q["inputs"], [dict(nullifier="06" * 32, city=2, owed=300), dict(nullifier="07" * 32, city=4, owed=400)])
            self.assertEqual((q["fee"], q["outputs"], q["root"]), (FEE_TWO_INPUT, ["08" * 32, "09" * 32], "05" * 32))
            self.assertTrue(all("age" not in i for i in p["inputs"] + q["inputs"]))
            statement.validate_chain(dict(format=statement.FORMAT, blocks=[dict(height=0, epoch=88, note_root="aa", payments=[dict(q, epoch=88)], public_notes=[])]))
        # the old lengths and any other length are not a payment; a flag that disagrees with the length is refused
        for bad in (b"\0" * 100, b"\0" * 778, b"\0" * 822, b"\0" * (SIZE_ONE_INPUT + 1)):
            with self.assertRaises(ValueError):
                model.parse_payment_wire(bad)
        wrong = bytearray(one(False))
        wrong[150] = 1
        with self.assertRaises(ValueError):
            model.parse_payment_wire(bytes(wrong))
        wrong = bytearray(two(True))
        wrong[192] = 0
        with self.assertRaises(ValueError):
            model.parse_payment_wire(bytes(wrong))

    # ---- a chain with a known answer -----------------------------------------------------------------------------------
    def test_story_22_1_a_known_chain_is_joined_exactly(self):
        chain, truth = known_chain()
        obs = observer.Observer(statement.validate_chain(chain), KT)
        tx = {t.id: t for t in obs.txs}
        u1, u2 = tx["U1"].spends[0].idx, tx["U2"].spends[0].idx
        r = obs.eval_tx(tx["T1"])
        self.assertEqual((r["status"], r["pair"]), ("pinned", tuple(sorted((u1, u2)))))
        self.assertEqual(obs.eval_tx(tx["D1"])["status"], "none")  # its outputs never move
        c = obs.spend_candidates(tx["U1"].spends[0])
        self.assertEqual((c["txs"], c["sound_txs"], c["public"]), ([tx["T1"].idx], [tx["T1"].idx], []))
        self.assertEqual(c["size"], 2)
        fp = obs.follow_public(obs.pub_list[0], (FEE_ONE_INPUT,))
        self.assertEqual(fp["direct"], [tx["T1"].spends[0].idx])  # the public note is followed into its spend
        self.assertEqual(obs.city_hist, {5: 2, 8: 1, 9: 1})
        self.assertEqual(sum(obs.root_age_hist.values()), 4)
        res = observer.analyse(obs, (FEE_ONE_INPUT,), None, None, None)
        sc = Scorer(obs, truth)
        tx_claims, spend_claims = claims_from(res)
        self.assertEqual(sc.score(tx_claims)["precision"], 1.0)
        self.assertEqual(pair_scores(res, sc), dict(pinned_scored=1, right=1, false_positives=0, unscorable=0))
        rep = report.build_report(obs, res, truth, "test", 2, "age published")
        ch = rep["figures"]["change_chain"]
        self.assertEqual((ch["edges_followed"], ch["edges_right"], ch["edges_false_positive"]), (1, 1, 0))  # T1 -> U2, by the payer's city
        self.assertEqual(ch["true_chain_length_histogram_hops_for_the_same_payments"], {0: 3, 1: 1})
        self.assertEqual(rep["figures"]["controls"]["oracle"]["precision"], 1.0)

    def test_story_22_1_the_report_figures_of_a_known_chain_are_exact(self):
        chain, truth = known_chain()
        obs = observer.Observer(statement.validate_chain(chain), KT)
        res = observer.analyse(obs, (FEE_ONE_INPUT,), None, None, None)
        rep = report.build_report(obs, res, truth, "test", 2, "age published")
        rows = rep["figures"]["per_epoch_outputs_matched_to_one_later_spend"]
        pinned = sum(r["pinned"] for r in rows)
        self.assertEqual(pinned, 1)  # only T1 is pinned
        self.assertEqual(sum(r["pairs_right"] for r in rows), 1)
        self.assertEqual(sum(r["pairs_false_positive"] for r in rows), 0)
        for r in rows:
            if r["pinned"]:
                self.assertEqual(r["false_positive_rate"], 0.0)
                self.assertEqual(r["pairs_right"], 1)

    def test_story_22_1_the_sweep_generator_makes_age_zero_spends(self):
        w = model.generate(model.RandomProfile(80, epochs=4, sweep_fraction=0.5), KT, seed=3)
        sweeps = [p for p in w.payments if p["ages"] and 0 in p["ages"]]
        self.assertTrue(sweeps)
        for p in sweeps:
            for a, o in zip(p["ages"], p["owed"]):
                if a == 0:
                    self.assertEqual(o, 0)
        chain = statement.validate_chain(model.public_view(w, True))
        obs = observer.Observer(chain, KT)
        self.assertTrue(any(s.age == 0 for s in obs.spends))

    def test_story_22_1_a_second_pair_that_fits_makes_a_payment_ambiguous(self):
        chain, truth = known_chain()
        # a decoy pair of later spends that also fits T1 outputs total: T1 becomes ambiguous, nothing is pinned
        A = 100 * COIN
        o = owed_of(A, KT.k(1))
        tot = A - o - FEE_ONE_INPUT
        v2 = 11 * COIN
        chain["blocks"][2]["payments"] += [pay("V1", 2, [(1, v2, 1)], ["m1", "m2"], "bb" * 32),
                                           pay("V2", 2, [(1, tot - v2, 1)], ["m3", "m4"], "bb" * 32)]
        truth["spends"] += [dict(payment="V1", input=0, commitment="zz1"), dict(payment="V2", input=0, commitment="zz2")]
        obs = observer.Observer(statement.validate_chain(chain), KT)
        t1 = [t for t in obs.txs if t.id == "T1"][0]
        self.assertEqual(obs.eval_tx(t1)["status"], "ambiguous")

    def test_story_22_1_a_release_is_followed_past_a_sweep(self):
        chain, truth = sweep_chain()
        obs = observer.Observer(statement.validate_chain(chain), KT)
        tx = {t.id: t for t in obs.txs}
        self.assertEqual(obs.eval_tx(tx["S"])["status"], "unconstrained")  # an age-0 spend carries no amount
        f = obs.follow_public(obs.pub_list[0], (FEE_ONE_INPUT,))
        self.assertEqual(f["direct"], [])
        self.assertEqual(f["sweep_pairs"], [tuple(sorted((tx["U1"].spends[0].idx, tx["U2"].spends[0].idx)))])
        res = observer.analyse(obs, (FEE_ONE_INPUT,), None, None, None)
        rep = report.build_report(obs, res, truth, "test", 1, "age published")
        r = rep["figures"]["releases_followed_past_the_sweep"]
        self.assertEqual((r["releases_matched_past_a_sweep"], r["right"], r["false_positives"]), (1, 1, 0))

    def test_story_22_1_without_the_age_the_owed_still_says_age_zero(self):
        chain, truth = sweep_chain()
        for b in chain["blocks"]:
            for p in b["payments"]:
                for i in p["inputs"]:
                    del i["age"]
        obs = observer.Observer(statement.validate_chain(chain), KT)
        self.assertFalse(obs.age_published)
        s = [t for t in obs.txs if t.id == "S"][0].spends[0]
        self.assertEqual([(e, hi) for (e, _lo, hi) in obs.spend_hyps(s)], [(1, observer.INF)])  # owed 0: age 0, stamp = its epoch
        u1 = [t for t in obs.txs if t.id == "U1"][0].spends[0]
        self.assertEqual([e for (e, _l, _h) in obs.spend_hyps(u1)], [1, 0])  # every age is hypothesised (stamp 1 or 0)
        f = obs.follow_public(obs.pub_list[0], (FEE_ONE_INPUT,))
        self.assertEqual(len(f["sweep_pairs"]), 1)

    # ---- the scorer's controls and the model ----------------------------------------------------------------------------
    def _world(self, n=120, epochs=5, seed=2):
        w = model.generate(model.RandomProfile(n, epochs=epochs), KT, seed)
        chain = model.public_view(w, True)
        obs = observer.Observer(chain, KT)
        return w, obs, Scorer(obs, model.truth_of(w))

    def test_story_22_1_the_scorer_controls(self):
        _w, obs, sc = self._world()
        idxs = list(range(len(obs.spends)))
        self.assertEqual(sc.score(sc.oracle_claims(idxs))["precision"], 1.0)  # an oracle is right on every match
        wrong = sc.score(sc.wrong_claims(idxs))
        self.assertEqual(wrong["precision"], 0.0)  # a deliberately wrong set scores zero
        self.assertEqual(wrong["false_positives"], wrong["matches_made"])
        rng = random.Random(1)
        guess = [(i, sc._random_entity(obs.spends[i], rng)) for i in idxs if sc.universe(obs.spends[i]) > 1]
        rnd = sc.score(guess, random.Random(2))
        self.assertLess(rnd["precision"], 0.1)  # a random observer scores about chance
        self.assertLess(abs(rnd["precision"] - rnd["random_guess_precision"]), 0.05)

    def test_story_22_1_a_truth_of_the_wrong_format_is_refused(self):
        _w, obs, _sc = self._world(30, 3)
        with self.assertRaises(Exception):
            Scorer(obs, dict(format="nope", spends=[]))

    def test_story_22_1_the_model_is_exact_and_reproducible(self):
        w1 = model.generate(model.RandomProfile(50, epochs=4), KT, 9)
        w2 = model.generate(model.RandomProfile(50, epochs=4), KT, 9)
        self.assertEqual(model.public_view(w1), model.public_view(w2))
        for p in w1.payments:  # value conservation, byte exact, in base units, with the real fee floor
            ins = sum(w1.notes[i]["amount"] for i in p["inputs"])
            outs = sum(w1.notes[o]["amount"] for o in p["outputs"])
            self.assertEqual(ins, outs + sum(p["owed"]) + p["fee"])
            self.assertEqual(p["fee"], 894 * (751 if len(p["inputs"]) == 1 else 793))
            for i, a, o in zip(p["inputs"], p["ages"], p["owed"]):
                self.assertEqual(o, owed_of(w1.notes[i]["amount"], KT.k(a)))
                self.assertGreaterEqual(a, 1)

    def test_story_22_1_the_model_puts_the_change_in_either_slot_and_the_truth_says_which(self):
        w = model.generate(model.RandomProfile(80, epochs=4), KT, 4, shuffle_slots=True)
        truth = model.truth_of(w)
        by_pay = {c["payment"]: c["commitment"] for c in truth["changes"]}
        self.assertEqual(len(by_pay), len(w.payments))
        slots = set()
        for p in w.payments:
            change_commit = w.notes[p["change"]]["commitment"]
            self.assertEqual(by_pay[p["id"]], change_commit)
            outs = [w.notes[o]["commitment"] for o in p["outputs"]]
            self.assertIn(change_commit, outs)
            slots.add(outs.index(change_commit))
        self.assertEqual(slots, {0, 1}, "the wire gives the change no fixed slot")
        # a world made without the shuffle keeps the change in slot 1 and writes no `changes` (the callers written against that order draw the same worlds)
        plain = model.generate(model.RandomProfile(80, epochs=4), KT, 4)
        self.assertNotIn("changes", model.truth_of(plain))
        self.assertTrue(all(plain.notes[p["outputs"][1]]["commitment"] == plain.notes[p["change"]]["commitment"] for p in plain.payments))
        # the public view shows the outputs in slot order and says nothing else about them
        view = model.public_view(w, False)
        for b in view["blocks"]:
            for p in b["payments"]:
                self.assertEqual(set(p), statement.ALLOWED["payment"])

    def test_story_22_1_a_truth_without_changes_leaves_the_change_chain_not_measured(self):
        chain, truth = known_chain()
        del truth["changes"]
        obs = observer.Observer(statement.validate_chain(chain), KT)
        res = observer.analyse(obs, (FEE_ONE_INPUT,), None, None, None)
        ch = report.build_report(obs, res, truth, "test", 2, "age published")["figures"]["change_chain"]
        self.assertIn("NOT MEASURED", json.dumps(ch))
        self.assertEqual((ch["edges_right"], ch["edges_false_positive"]), (0, 0))

    def test_story_22_1_the_two_readings_run_on_one_world(self):
        w = model.generate(model.RandomProfile(80, epochs=4), KT, 4)
        outs = {}
        for pub in (True, False):
            obs = observer.Observer(model.public_view(w, pub), KT)
            res = observer.analyse(obs, (FEE_ONE_INPUT,), 50, 30, 30)
            rep = report.build_report(obs, res, model.truth_of(w), "model", 80, "x")
            outs[pub] = rep
            self.assertEqual(obs.age_published, pub)
        for rep in outs.values():
            for row in rep["figures"]["per_epoch_outputs_matched_to_one_later_spend"]:
                self.assertIn("false_positive_rate", row)

    def test_story_22_1_a_figure_without_its_false_positive_rate_is_refused(self):
        with self.assertRaises(report.ReportError):
            report.fig(dict(pinned=3), dict(payments=10))
        _w, obs, _sc = self._world(40, 3)
        res = observer.analyse(obs, (FEE_ONE_INPUT,), 20, 20, 20)
        rep = report.build_report(obs, res, None, "export", 40, "age published")  # no ground truth: NOT MEASURED, never silent
        self.assertIn("NOT MEASURED", json.dumps(rep["figures"]["per_epoch_outputs_matched_to_one_later_spend"][0]))
        txt = report.text_report(dict(rep))
        self.assertIn("WHAT THIS DOES NOT SHOW", txt)

    # ---- the toy comparison --------------------------------------------------------------------------------------------
    def test_story_22_1_the_toy_table_is_reproduced_beside_the_exact_model(self):
        res = toy.table(KT, volumes=(100,), fracs=(1.0, 0.5), sample=100)
        full, half = res["rows"]
        self.assertGreater(full["sketch_pinned_share"], 0.9)    # the sketch's own regime: nearly every payment pinned
        self.assertGreater(full["exact_pinned_share"], 0.5)     # the exact model still pins most of them
        self.assertEqual(full["exact_false_positives"], 0)      # with every output spent, a pin is right
        self.assertGreater(half["exact_false_positives"], 0)    # with half unspent, a pin can be wrong: counted
        self.assertLess(half["sketch_pinned_share"], full["sketch_pinned_share"])
        self.assertGreaterEqual(len(res["corrections"]), 4)

    def test_story_22_1_the_toy_exact_model_uses_the_floor_and_the_table(self):
        w = model.generate(model.ToyProfile(30, 1.0), KT, 11)
        e1 = [p for p in w.payments if p["epoch"] == 1]
        self.assertGreater(len(e1), 20)
        for p in e1:
            self.assertEqual(p["fee"], 894 * 751)
            self.assertEqual(p["ages"], [1])
            a = w.notes[p["inputs"][0]]["amount"]
            self.assertEqual(p["owed"][0], owed_of(a, KT.k(1)))

    def test_story_22_1_a_run_on_a_generated_chain_has_a_known_answer(self):
        w = model.generate(model.ToyProfile(40, 1.0), KT, 3)
        obs = observer.Observer(model.public_view(w, True), KT)
        sc = Scorer(obs, model.truth_of(w))
        res = dict(tx=[obs.eval_tx(t) for t in obs.txs_by_epoch[1]])
        ps = pair_scores(res, sc)
        self.assertGreater(ps["right"], 10)
        self.assertEqual(ps["false_positives"], 0)  # every output is spent: every pin is right

    # ---- review patches ------------------------------------------------------------------------------------------------
    def test_story_22_1_validate_chain_refuses_malformed_input_by_name(self):
        def mut(f):
            chain, _ = known_chain()
            f(chain)
            return chain
        cases = {
            "missing payment fee": lambda c: c["blocks"][1]["payments"][0].pop("fee"),
            "missing input owed": lambda c: c["blocks"][1]["payments"][0]["inputs"][0].pop("owed"),
            "missing block epoch": lambda c: c["blocks"][1].pop("epoch"),
            "missing blocks": lambda c: c.pop("blocks"),
            "negative age": lambda c: c["blocks"][1]["payments"][0]["inputs"][0].update(age=-1) or [
                i.update(age=1) for b in c["blocks"] for p in b["payments"] for i in p["inputs"][:] if "age" not in i],
            "negative owed": lambda c: c["blocks"][1]["payments"][0]["inputs"][0].update(owed=-5),
            "negative public amount": lambda c: c["blocks"][0]["public_notes"][0].update(amount=-1),
            "non-int owed": lambda c: c["blocks"][1]["payments"][0]["inputs"][0].update(owed="7"),
            "bool owed": lambda c: c["blocks"][1]["payments"][0]["inputs"][0].update(owed=True),
            "float fee": lambda c: c["blocks"][1]["payments"][0].update(fee=1.5),
            "epoch differs from its block": lambda c: c["blocks"][1]["payments"][0].update(epoch=2),
            "duplicate payment id": lambda c: c["blocks"][2]["payments"][0].update(id="T1"),
            "duplicate output commitment": lambda c: c["blocks"][1]["payments"][1].update(outputs=["r1", "d2"]),
            "output equals a public commitment": lambda c: c["blocks"][1]["payments"][1].update(outputs=["P", "d2"]),
            "duplicate public commitment": lambda c: c["blocks"][0]["public_notes"][1].update(commitment="P"),
        }
        for name, f in cases.items():
            with self.assertRaises(statement.ForbiddenField, msg=name):
                statement.validate_chain(mut(f))
        for empty in (dict(format=statement.FORMAT, blocks=[]), dict(format=statement.FORMAT)):
            with self.assertRaises(statement.ForbiddenField):
                statement.validate_chain(empty)

    def test_story_22_1_a_negative_age_or_owed_is_refused_by_the_k_table_arithmetic(self):
        with self.assertRaises(ValueError):
            KT.k(-1)
        with self.assertRaises(ValueError):
            amount_interval(-1, KT.k(1))
        d = tempfile.mkdtemp()
        try:
            for body in ("", "   \n", "zz", "abc"):
                bad = os.path.join(d, "k_table.bin")
                shutil.copy(DEFAULT_TABLE, bad)
                with open(bad + ".sha256", "w") as f:
                    f.write(body)
                with self.assertRaises(KTableError, msg=repr(body)):
                    load_k_table(bad)
        finally:
            shutil.rmtree(d)

    def test_story_22_1_without_the_age_the_known_chain_gives_the_same_pin(self):
        chain, _ = known_chain()
        with_age = observer.Observer(statement.validate_chain(json.loads(json.dumps(chain))), KT)
        for b in chain["blocks"]:
            for p in b["payments"]:
                for i in p["inputs"]:
                    del i["age"]
        no_age = observer.Observer(statement.validate_chain(chain), KT)
        self.assertFalse(no_age.age_published)
        t1 = lambda o: o.eval_tx([t for t in o.txs if t.id == "T1"][0])
        self.assertEqual(t1(with_age)["status"], "pinned")
        self.assertEqual((t1(no_age)["status"], t1(no_age)["pair"]), (t1(with_age)["status"], t1(with_age)["pair"]))

    def test_story_22_1_a_two_input_payment_is_pinned_with_its_summed_owed(self):
        A1, A2 = 60 * COIN, 40 * COIN
        o1, o2 = owed_of(A1, KT.k(1)), owed_of(A2, KT.k(1))
        v = 30 * COIN
        chg = A1 + A2 - o1 - o2 - FEE_TWO_INPUT - v
        w = dict(id="W", root="aa" * 32, epoch=1, fee=FEE_TWO_INPUT, outputs=["w1", "w2"],
                 inputs=[dict(nullifier="Wn0", city=4, owed=o1, age=1), dict(nullifier="Wn1", city=4, owed=o2, age=1)])
        blocks = [
            dict(height=0, epoch=0, note_root="aa" * 32, payments=[], public_notes=[
                dict(kind="coinbase", commitment="P1", amount=A1, stamp=0), dict(kind="coinbase", commitment="P2", amount=A2, stamp=0)]),
            dict(height=1, epoch=1, note_root="bb" * 32, public_notes=[], payments=[w]),
            dict(height=2, epoch=2, note_root="cc" * 32, public_notes=[], payments=[
                pay("U1", 2, [(9, v, 1)], ["x1", "y1"], "bb" * 32), pay("U2", 2, [(4, chg, 1)], ["x2", "y2"], "bb" * 32)]),
        ]
        truth = dict(format=model.TRUTH_FORMAT, spends=[
            dict(payment="W", input=0, commitment="P1"), dict(payment="W", input=1, commitment="P2"),
            dict(payment="U1", input=0, commitment="w1"), dict(payment="U2", input=0, commitment="w2")])
        obs = observer.Observer(statement.validate_chain(dict(format=statement.FORMAT, blocks=blocks)), KT)
        tx = {t.id: t for t in obs.txs}
        self.assertEqual(len(tx["W"].spends), 2)
        r = obs.eval_tx(tx["W"])
        self.assertEqual((r["status"], r["pair"]), ("pinned", tuple(sorted((tx["U1"].spends[0].idx, tx["U2"].spends[0].idx)))))
        res = dict(tx=[r])
        self.assertEqual(pair_scores(res, Scorer(obs, truth)), dict(pinned_scored=1, right=1, false_positives=0, unscorable=0))
        # the wrong fee (the one-input floor) would not fit: the pair is found only because the two-input floor is used
        tx["W"].fee = FEE_ONE_INPUT + 10_000
        self.assertNotEqual(obs.eval_tx(tx["W"])["status"], "pinned")

    def test_story_22_1_the_command_line_writes_its_files(self):
        chain, truth = known_chain()
        d = tempfile.mkdtemp()
        try:
            cp, tp = os.path.join(d, "chain.json"), os.path.join(d, "truth.json")
            with open(cp, "w") as f:
                json.dump(chain, f)
            with open(tp, "w") as f:
                json.dump(truth, f)
            import contextlib
            import io
            with contextlib.redirect_stdout(io.StringIO()):
                linkage_observer.main(["observe", "--chain", cp, "--truth", tp, "--out", os.path.join(d, "o1"), "--seed", "3"])
                linkage_observer.main(["model", "--payments", "20", "--epochs", "3", "--out", os.path.join(d, "o2")])
            for p in ("o1/observe.json", "o1/observe.txt", "o2/model_20_age.json", "o2/model_20_noage.txt"):
                self.assertTrue(os.path.getsize(os.path.join(d, p)) > 0, p)
            with open(os.path.join(d, "o1", "observe.json")) as f:
                rep = json.load(f)
            self.assertTrue(rep["header"]["inputs"]["reading"].startswith("age published"), rep["header"]["inputs"]["reading"])
            for bad in (["model", "--payments", "0"], ["model", "--epochs", "1"], ["toy", "--volumes", "0"]):
                with self.assertRaises(SystemExit):
                    linkage_observer.main(bad)
            with self.assertRaises(SystemExit):
                linkage_observer.main(["observe", "--chain", os.path.join(d, "missing.json")])
            with open(cp, "w") as f:
                f.write("{not json")
            with self.assertRaises(SystemExit):
                linkage_observer.main(["observe", "--chain", cp])
        finally:
            shutil.rmtree(d)

    def test_story_22_1_payments_left_unconstrained_by_the_cap_are_counted(self):
        chain, truth = known_chain()
        for b in chain["blocks"]:
            for p in b["payments"]:
                for i in p["inputs"]:
                    del i["age"]
        old = observer.HYP_CAP
        observer.HYP_CAP = 0
        try:
            obs = observer.Observer(statement.validate_chain(chain), KT)
            res = observer.analyse(obs, (FEE_ONE_INPUT,), None, None, None)
            rep = report.build_report(obs, res, truth, "test", 2, "age NOT published")
        finally:
            observer.HYP_CAP = old
        self.assertGreater(rep["header"]["inputs"]["evaluated_payments_unconstrained_by_hyp_cap"], 0)
        self.assertIn("hypothesis cap", report.text_report(rep))


if __name__ == "__main__":
    unittest.main()
