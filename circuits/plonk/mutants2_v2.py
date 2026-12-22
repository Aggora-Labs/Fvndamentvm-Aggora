#!/usr/bin/env python3
"""Mutation test for the two-input payment circuit (`payment2`; Story 17.26a wrote it as payment2_v2, Story 24.7a made it the running circuit).

    python3 circuits/plonk/mutants2_v2.py [name-substring]    # needs the pinned Go and the vendored modules
    python3 circuits/plonk/mutants2_v2.py --check-table       # no Go, no mutant run: is the wire table complete?
    python3 circuits/plonk/mutants2_v2.py --check-census      # no Go, no mutant run: the census of assertions (Story 18.20; writes assertions-two.tsv)

The rules and the shared mutants are mutants_v2.py's; the shared sponge, walks and per-input function (`payment`) are broken again and run against
the TWO-input tests. Its own: the two distinctness constraints, conservation over both inputs and both slots, and the CROSS-WIRING class
(a tuple applied to the wrong input), the permissive forms included: the second input's nullifier over the first's r, and the second
input's lookup fed the first's age and k (DW-1882). Evidence about the TESTS, not about soundness (I-9). `[CANDIDATE]`.
"""
import sys

import mutants as base
import mutants_v2 as v2

SPEND, P2 = v2.SPEND, "payment2/circuit.go"
CASES, ORDER = v2.CASES, v2.ORDER
SECOND_R = "TestStory1726aTheSecondInputCannotUseTheFirstsR"


def build():
    m, k, attack, freed, install = v2.runner("payment2")

    def unmul(var, n):
        return ("lit", f"bits(a, c.{var}, {n})", f"a.Mul(c.{var}, c.{var})")

    # ---- range checks ----
    k(CASES + "epoch_above_u32", "range check on Epoch removed", P2, unmul("Epoch", 32))
    for side in "AB":
        s = side.lower()
        m(f"range check on K{side} removed", P2, unmul(f"K{side}", 128))
        k(CASES + f"city_{s}_65536", f"range check on City{side} removed", P2, unmul(f"City{side}", "CityBits"))
        m(f"range check on Owed{side} removed", P2, unmul(f"Owed{side}", 64))
        k(CASES + f"amount_{s}_2_pow_64_consistent", f"range check on Amount{side} removed", P2, unmul(f"Amount{side}", 64))
        k(CASES + f"stamp_{s}_wraps_modulo_p", f"range check on Stamp{side} removed", P2, unmul(f"Stamp{side}", 32))
    k("TestStory1726aTheOwedSplitIsRefused", "range checks on OwedA and OwedB both removed", P2, unmul("OwedA", 64), unmul("OwedB", 64))
    k(CASES + "fee_wraps_modulo_p", "range check on Fee removed", P2, unmul("Fee", 64))
    k(CASES + "v0_wraps_modulo_p", "range check on V0 removed", P2, unmul("V0", 64))
    k(CASES + "v1_wraps_modulo_p", "range check on V1 removed", P2, unmul("V1", 64))
    for name in ("Cipher0", "Tag0", "Cipher1", "Tag1"):
        k("TestStory1726aByteRange", f"range check on the {name} bytes removed", P2, ("lit", f"bits(a, c.{name}[i], 8)", f"a.Mul(c.{name}[i], c.{name}[i])"))
    k("TestStory1726aTheRemainderIsEnforcedByTheCircuit", "range check on the remainder removed", SPEND, ("lit", "bits(a, rem[0], 64)", "a.Mul(rem[0], rem[0])"))
    m("k <= 2^64 removed", SPEND, ("lit", "bits(a, deficit, 65)", "a.Mul(deficit, deficit)"))
    m("k <= 2^65 (the bound weakened)", SPEND, ("lit", "bits(a, deficit, 65)", "bits(a, deficit, 66)"))

    # ---- the two inputs are two notes ----
    k(CASES + "equal_commitments_at_different_indices", "nullifiers may be equal (distinctness removed)", P2,
      ("lit", "a.AssertIsDifferent(c.NfA, c.NfB)", "a.Mul(c.NfA, c.NfB)"))
    m("leaf indices may be equal (distinctness removed)", P2, ("lit", "a.AssertIsDifferent(c.IndexA, c.IndexB)", "a.Mul(c.IndexA, c.IndexB)"))

    # ---- conservation over both inputs and both slots ----
    left, right = "a.Add(c.AmountA, c.AmountB)", "a.Add(c.V0, c.V1, c.OwedA, c.OwedB, c.Fee)"
    cons = f"a.AssertIsEqual({left}, {right})"
    k(CASES + "value_created", "conservation removed", P2, ("lit", cons, f"a.Mul({left}, {right})"))
    for what, new in [("input A's amount", f"a.AssertIsEqual(c.AmountB, {right})"), ("input B's amount", f"a.AssertIsEqual(c.AmountA, {right})"),
                      ("owed A", f"a.AssertIsEqual({left}, a.Add(c.V0, c.V1, c.OwedB, c.Fee))"), ("owed B", f"a.AssertIsEqual({left}, a.Add(c.V0, c.V1, c.OwedA, c.Fee))"),
                      ("the fee", f"a.AssertIsEqual({left}, a.Add(c.V0, c.V1, c.OwedA, c.OwedB))"),
                      ("slot 0's value", f"a.AssertIsEqual({left}, a.Add(c.V1, c.OwedA, c.OwedB, c.Fee))"),
                      ("slot 1's value", f"a.AssertIsEqual({left}, a.Add(c.V0, c.OwedA, c.OwedB, c.Fee))")]:
        m(f"conservation without {what}", P2, ("lit", cons, new))

    # ---- outputs and digests ----
    for what, expr, public, case in [("out0", "payment.HashNote(a, c.Pk0, c.V0, c.R0, c.Epoch)", "c.Out0", "wrong_out0"),
                                     ("out1", "payment.HashNote(a, c.Pk1, c.V1, c.R1, c.Epoch)", "c.Out1", "wrong_out1"),
                                     ("digest0", "payment.HashCiphertext0(a, c.Cipher0[:], c.Tag0[:], c.TrailerHash)", "c.Ct0", "digest0_plus_1"),
                                     ("digest1", "payment.HashCiphertext1(a, c.Cipher1[:], c.Tag1[:])", "c.Ct1", "digest1_plus_1")]:
        k(CASES + case, f"{what} assertion removed", P2, ("lit", f"a.AssertIsEqual({expr}, {public})", f"a.Mul({expr}, {public})"))
    m("slot 1 bound to the spender's key", P2, ("lit", "payment.HashNote(a, c.Pk1, c.V1, c.R1, c.Epoch)", "payment.HashNote(a, pk, c.V1, c.R1, c.Epoch)"),
      ("lit", "pk := payment.HashPK(a, c.Sk)", "pk := payment.HashPK(a, c.Sk)\n\ta.Mul(c.Pk1, c.Pk1)", P2))
    m("slot 1's digest over slot 0's bytes", P2, ("lit", "payment.HashCiphertext1(a, c.Cipher1[:], c.Tag1[:])", "payment.HashCiphertext1(a, c.Cipher0[:], c.Tag0[:])"))

    # ---- cross-wiring: each tuple is bound to ITS input ----
    def used(*wires):
        """Keeps a wire the cross-wiring leaves unread in some constraint, so the mutant dies by a case and not at compile."""
        if not wires:
            return []
        extra = "".join(f"\n\tfor _, w := range c.{w}[:] {{\n\t\ta.Mul(w, w)\n\t}}" if "Path" in w else f"\n\ta.Mul(c.{w}, c.{w})" for w in wires)
        return [("lit", "pk := payment.HashPK(a, c.Sk)", "pk := payment.HashPK(a, c.Sk)" + extra, P2)]

    for what, old, new, unread in [
        ("input B uses input A's amount", "Amount: c.AmountB,", "Amount: c.AmountA,", ()),
        ("input B uses input A's randomness", "RIn: c.RInB,", "RIn: c.RInA,", ("RInB",)),
        ("input B uses input A's stamp", "Stamp: c.StampB,", "Stamp: c.StampA,", ()),
        ("input B uses input A's index", "Index: c.IndexB,", "Index: c.IndexA,", ()),
        ("input B uses input A's path", "Path: c.PathB[:],", "Path: c.PathA[:],", ("PathB",)),
        ("input B uses input A's nullifier", "Nullifier: c.NfB,", "Nullifier: c.NfA,", ()),
        ("input B uses input A's age", "Age: c.AgeB,", "Age: c.AgeA,", ("AgeB",)),
        ("input B uses input A's k", "K: c.KB,", "K: c.KA,", ()),
        ("input B uses input A's k path", "KPath: &c.KPathB,", "KPath: &c.KPathA,", ("KPathB",)),
        ("input B uses input A's owed", "Owed: c.OwedB,", "Owed: c.OwedA,", ()),
        ("input A uses input B's owed", "Owed: c.OwedA,", "Owed: c.OwedB,", ()),
        ("input A uses input B's age", "Age: c.AgeA,", "Age: c.AgeB,", ("AgeA",)),
        ("input B's note is under another key", "Pk: pk, Sk: c.Sk, Amount: c.AmountB", "Pk: payment.HashPK(a, 7), Sk: c.Sk, Amount: c.AmountB", ()),
    ]:
        m(what, P2, ("lit", old, new), *used(*unread))

    # ---- the public inputs ----
    k(ORDER, "public inputs: the two nullifiers swapped", P2, ("lit", "\tNfA   frontend.Variable `gnark:\",public\"`\n\tNfB   frontend.Variable `gnark:\",public\"`\n",
                                                             "\tNfB   frontend.Variable `gnark:\",public\"`\n\tNfA   frontend.Variable `gnark:\",public\"`\n"))
    k(ORDER, "public inputs: owed A and city B swapped", P2, ("lit", "\tOwedA frontend.Variable `gnark:\",public\"`\n\tCityB frontend.Variable `gnark:\",public\"`\n",
                                                            "\tCityB frontend.Variable `gnark:\",public\"`\n\tOwedA frontend.Variable `gnark:\",public\"`\n"))
    k(ORDER, "a public input made private (owed B)", P2, ("lit", "OwedB frontend.Variable `gnark:\",public\"`", "OwedB frontend.Variable"))

    # ---- the shared per-input function and the copies, against THESE tests ----
    v2.copied_mutants(m, k, {"tree": "note_outside_the_tree", "nullifier": "wrong_nullifier_a", "age": "age_a_one_below", "k_lookup": "k_a_of_another_age",
                             "owed": "owed_a_plus_1", "index": "index_a_aliasing_a_real_leaf_modulo_2_pow_40"})

    # ---- the permissive attacks ----
    tests = {"free_r": (v2.FREE_R, [v2.FREE_R, SECOND_R]), "age": (v2.AGE_TEST, [v2.AGE_TEST]), "k": (v2.AGE_TEST, [v2.AGE_TEST])}
    v2.freed_wire_mutants(lambda name, kind, *edits: attack(*tests[kind], name, SPEND, *edits))
    # the second input's nullifier may be over the first's r (and the first's over the second's); red in its own two subtests and no other
    # (Story 24.7c, the table's row 17)
    crossed = "attack: a nullifier's r may be the other input's (crossed r)"
    attack(SECOND_R, [SECOND_R], crossed, SPEND, *v2.other_r_edits(),
           ("lit", "Owed: c.OwedA,", "Owed: c.OwedA, Other: c.RInB,", P2), ("lit", "Owed: c.OwedB,", "Owed: c.OwedB, Other: c.RInA,", P2))
    # (iii) the second input's lookup may be fed the first's age and k
    attack(v2.AGE_TEST, [v2.AGE_TEST], "attack: input B's lookup may be fed input A's age and k", SPEND,
           ("lit", "Epoch, Owed     frontend.Variable\n", "Epoch, Owed     frontend.Variable\n\tOtherAge, OtherK frontend.Variable\n", SPEND),
           ("lit", v2.HINT_INIT, v2.HINT, SPEND),
           ("lit", v2.LOOKUP, "la, lk := freed(a, in.Age), freed(a, in.K)\n\ta.AssertIsEqual(a.Mul(a.Sub(la, in.Age), a.Sub(la, in.OtherAge)), 0)\n\t"
            "a.AssertIsEqual(a.Mul(a.Sub(lk, in.K), a.Sub(lk, in.OtherK)), 0)\n\tKLookup(a, la, lk, in.KPath)", SPEND),
           ("lit", "Owed: c.OwedA,", "Owed: c.OwedA, OtherAge: c.AgeA, OtherK: c.KA,", P2), ("lit", "Owed: c.OwedB,", "Owed: c.OwedB, OtherAge: c.AgeA, OtherK: c.KA,", P2))

    # ---- Story 24.7c: one freed read per mutant, red in its own cases and nowhere else ----
    v2.freed_site_mutants(lambda wire, at, *edits: freed(f"attack: {wire} free at {at}", SPEND, *edits), skip={("sk", "nullifier"), ("epoch", "age")})
    helper = ("lit", v2.HINT_INIT, v2.HINT, SPEND)
    # two reads the one-input circuit does not repeat: each input's nullifier assertion and the index its tree walk reads
    freed("attack: nf free at assertion", SPEND, helper, ("lit", v2.NULLIFIER, v2.NULLIFIER.replace("in.Nullifier", "freed(a, in.Nullifier)"), SPEND))
    freed("attack: index free at walk", SPEND, helper,
          ("lit", "merkleRoot(a, cIn, in.Index, in.Path)", "merkleRoot(a, cIn, freed(a, in.Index), in.Path)", SPEND))

    # the sites in this circuit's own Define: its package registers its own copy of the helper
    own = [("lit", '\t"github.com/consensys/gnark/frontend"\n', '\t"math/big"\n\n\t"github.com/consensys/gnark/constraint/solver"\n\t"github.com/consensys/gnark/frontend"\n', P2),
           ("lit", "// Define is the constraint system.", v2.HINT_ONLY + "\n\n// Define is the constraint system.", P2)]
    key = "pk := payment.HashPK(a, c.Sk)"
    out0, out1 = "payment.HashNote(a, c.Pk0, c.V0, c.R0, c.Epoch)", "payment.HashNote(a, c.Pk1, c.V1, c.R1, c.Epoch)"
    nf_diff, index_diff = "a.AssertIsDifferent(c.NfA, c.NfB)", "a.AssertIsDifferent(c.IndexA, c.IndexB)"
    sites = [("sk", "key", [(key, "pk := payment.HashPK(a, freed(a, c.Sk))")]),
             ("fee", "conservation", [(cons, cons.replace("c.Fee", "freed(a, c.Fee)"))]),
             ("v0", "conservation", [(cons, cons.replace("c.V0", "freed(a, c.V0)"))]),
             ("v1", "conservation", [(cons, cons.replace("c.V1", "freed(a, c.V1)"))]),
             ("epoch", "out0", [(out0, out0.replace("c.Epoch", "freed(a, c.Epoch)"))]),
             ("epoch", "out1", [(out1, out1.replace("c.Epoch", "freed(a, c.Epoch)"))]),
             ("v0", "out0", [(out0, out0.replace("c.V0", "freed(a, c.V0)"))]),
             ("v1", "out1", [(out1, out1.replace("c.V1", "freed(a, c.V1)"))]),
             ("nf_a", "distinctness", [(nf_diff, "a.AssertIsDifferent(freed(a, c.NfA), c.NfB)")]),
             ("nf_b", "distinctness", [(nf_diff, "a.AssertIsDifferent(c.NfA, freed(a, c.NfB))")])]
    for side in "AB":
        x = side.lower()
        call = f"Pk: pk, Sk: c.Sk, Amount: c.Amount{side}"
        epoch_call = f"Nullifier: c.Nf{side}, Epoch: c.Epoch"
        sites += [(f"pk_{x}", "commitment", [(call, call.replace("Pk: pk,", "Pk: freed(a, pk),"))]),
                  # DW-2134: sk and epoch at THIS input's call only
                  (f"sk_{x}", "nullifier", [(call, call.replace("Sk: c.Sk,", "Sk: freed(a, c.Sk),"))]),
                  (f"epoch_{x}", "age", [(epoch_call, epoch_call.replace("Epoch: c.Epoch", "Epoch: freed(a, c.Epoch)"))]),
                  (f"amount_{x}", "conservation", [(cons, cons.replace(f"c.Amount{side}", f"freed(a, c.Amount{side})"))]),
                  (f"owed_{x}", "conservation", [(cons, cons.replace(f"c.Owed{side}", f"freed(a, c.Owed{side})"))]),
                  (f"root_{x}", "walk", [(f"Root: c.Root, Nullifier: c.Nf{side},", f"Root: freed(a, c.Root), Nullifier: c.Nf{side},")])]
    for wire, at, edits in sites:
        freed(f"attack: {wire} free at {at}", P2, *own, *[("lit", old, replaced, P2) for old, replaced in edits])
    freed("attack: both distinctness assertions freed", P2, *own, ("lit", nf_diff, "a.AssertIsDifferent(freed(a, c.NfA), c.NfB)", P2),
          ("lit", index_diff, "a.AssertIsDifferent(freed(a, c.IndexA), c.IndexB)", P2))

    # ---- Story 18.20 criterion 1b: the survivors' pairs (the owed pair is 'range checks on OwedA and OwedB both removed' above, DW-1023) ----
    for side in "AB":
        # k_x = p - 1 on input x's zero note: the lookup refuses it, the 128-bit check refuses it, the deficit 2^64 + 1 passes the 65-bit bound
        k(CASES + f"k_{side.lower()}_is_p_minus_1", v2.k_pair_name("K" + side), P2, unmul("K" + side, 128), v2.LOOKUP_REMOVED)
    # k_a = 2^64 + 1 on input A's zero note: the lookup refuses it, the 65-bit bound refuses it (a deficit of -1); the 128-bit check does not
    pair_64 = "pair: k <= 2^64 removed, with the k lookup removed"
    k(CASES + "k_a_above_the_scale_zero_note", pair_64, SPEND, ("lit", "bits(a, deficit, 65)", "a.Mul(deficit, deficit)"), v2.LOOKUP_REMOVED)
    k(v2.WIDE_PAIR_TEST, v2.wide_pair_name("KA"), SPEND, v2.DEFICIT_66, ("lit", "bits(a, c.KA, 128)", "a.Mul(c.KA, c.KA)", P2), v2.LOOKUP_REMOVED)

    # ---- Story 18.20 T7: the census mutants (R3), each red in its new test by name ----
    env = v2.census_mutants(k, "payment2")

    k("TestStory1726aNoCommitments", v2.RANGECHECK, P2, *v2.rangecheck_edits(P2))
    m(v2.NOOP, P2, ("lit", "// Define is the constraint system.", "// Define is the constraint system. no-op"))

    alone = ("EQUIVALENT BY CONSERVATION taken alone, as in the removed mutants2.py (Story 14.7): with the other owed still range-checked the demurrage equation cannot wrap; removing BOTH "
             "is unsound and killed (TestStory1726aTheOwedSplitIsRefused, DW-1023)")
    # Story 18.20 criterion 1b: the survivors are settled by their pairs above; the control and the one inseparable entry stay
    install({
        v2.NOOP: "changes nothing; it must survive",
    }, {v2.RANGECHECK}, paired={
        "range check on KA removed": (v2.k_pair_name("KA"), v2.K_SURVIVOR),
        "range check on KB removed": (v2.k_pair_name("KB"), v2.K_SURVIVOR),
        "range check on OwedA removed": ("range checks on OwedA and OwedB both removed", alone),
        "range check on OwedB removed": ("range checks on OwedA and OwedB both removed", alone),
        "k <= 2^64 removed": (pair_64, "the lookup pins K in the circuit, so no witness of THIS circuit separates it. The demurrage check is killed alone in mutants_v2.py "
                              "(TestStory1726aTheOwedRuleRefusesAKAboveTheScale)"),
        "k <= 2^65 (the bound weakened)": (v2.wide_pair_name("KA"), v2.WIDE_SURVIVOR + ". " + v2.WIDE_PAIR_WHY),
    }, not_separable={
        "leaf indices may be equal (distinctness removed)": "NOT SEPARABLE BY ANY WITNESS, as in the removed mutants2.py (Story 14.7): one root, so equal indices mean one leaf, one commitment and "
        "hence one r and one nullifier, which the nullifier distinctness already refuses. Heiko to confirm",
    }, env=env)
    # its two subtests, and the structural detectors of Story 18.20 its edits bring in (the hint census, the census of assertions: ONLY holds them)
    base.EXACT[crossed] = {f"{SECOND_R}/nullifier_b_over_input_as_r", f"{SECOND_R}/nullifier_a_over_input_bs_r"} | (base.ONLY[crossed] - {SECOND_R})


if __name__ == "__main__":
    build()
    if sys.argv[1:] == ["--check-table"]:
        v2.check_table("payment2")
    elif sys.argv[1:] == ["--check-census"]:
        v2.check_census("payment2")
    else:
        base.main()
