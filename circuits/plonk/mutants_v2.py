#!/usr/bin/env python3
"""Mutation test for the one-input payment circuit (`payment`; Story 17.26a wrote it as payment_v2, Story 24.7a made it the running circuit): is every constraint load-bearing?

    python3 circuits/plonk/mutants_v2.py [name-substring]    # needs the pinned Go and the vendored modules
    python3 circuits/plonk/mutants_v2.py --check-table       # no Go, no mutant run: is the wire table complete?
    python3 circuits/plonk/mutants_v2.py --check-census      # no Go, no mutant run: does every why-tagged assertion have its row, mutant and case?
                                                             # (Story 18.20 criterion 1; writes testnet/results/story-18-20/assertions-one.tsv)

The runner is mutants.py's. Three rules beyond it:

  * An assertion is removed by turning it into a plain product (`a.Mul`), so every wire stays used. gnark refuses a circuit with an
    unconstrained input, and a mutant "killed" that way has shown nothing: such a kill is reported as a problem (NOT_A_KILL).
  * A mutant that leaves every honest case green names what must go red (KILLED_BY): its case, or the test written for it. The other
    mutants name nothing and stop at the first failing test (DW-1885). A timeout is never a kill.
  * The freed-wire attacks (the nullifier's r, the lookup's age, the k of the demurrage check) are PERMISSIVE: each adds a registered
    hint that is honest by default, so every honest case stays green, and the attack test plays the prover who answers it otherwise.
    ONLY names the tests that may go red.
  * Story 24.7c (D-909, DW-1886, DW-1896): wire_table() below lists the circuits' wires and the sites that read them, and each site of a wire read
    twice has a freed-wire mutant with its own attack case (a `freed_` case of the vector file). EXACT makes the mutant's red set equal to
    exactly those subtests: no other mutant's case, no old test, no honest case.

Passing this is evidence about the TESTS, not about soundness (I-9). `[CANDIDATE]`.
"""
import collections
import json
import pathlib
import platform
import re
import subprocess
import sys

import mutants as base

HERE = base.HERE
SPEND, HASH, PARAMS, CIRCUIT = "payment/spend.go", "payment/hash.go", "payment/params.go", "payment/circuit.go"
CASES, ORDER = "TestStory1726aCases/", "TestStory1726aPublicInputsOrder"
FREE_R = "TestStory1726aAFreeRInTheNullifierIsRefused"
AGE_TEST = "TestStory1726aTheAgeIsTheStampsAndTheTables"
OWED_PROBE = "TestStory1726aTheOwedRuleRefusesAKAboveTheScale"

HINT_INIT = "func init() { solver.RegisterHint(remainderHint) }"
# A wire a prover chooses: an honest hint by default, registered so that the tests can answer it dishonestly.
HINT = '''func init() { solver.RegisterHint(remainderHint, freeWireHint) }

func freeWireHint(_ *big.Int, in, out []*big.Int) error {
	out[0].Set(in[0])
	return nil
}

func freed(a frontend.API, v frontend.Variable) frontend.Variable {
	o, err := a.Compiler().NewHint(freeWireHint, 1, v)
	if err != nil {
		panic(err)
	}
	return o[0]
}

// freedAtLevel1 frees one level's read of a tree walk, whose levels are one line of source.
func freedAtLevel1(a frontend.API, level int, v frontend.Variable) frontend.Variable {
	if level == 1 {
		return freed(a, v)
	}
	return v
}'''

# The same two helpers for packages that have none of their own: the k tree's walk (payment/klookup.go) and payment2 (the circuit's Define).
HINT_ONLY = HINT.replace("func init() { solver.RegisterHint(remainderHint, freeWireHint) }", "func init() { solver.RegisterHint(freeWireHint) }")
HINT_IMPORTS = 'import (\n\t"math/big"\n\n\t"github.com/consensys/gnark/constraint/solver"\n\t"github.com/consensys/gnark/frontend"\n)\n'
KLOOKUP_HINT = HINT_IMPORTS + "\n" + HINT_ONLY + "\n"

NULLIFIER = "a.AssertIsEqual(hashNullifier(a, in.Sk, cIn, in.RIn), in.Nullifier)"
LOOKUP = "KLookup(a, in.Age, in.K, in.KPath) // why:k_lookup"
OWED_CALL = "owedHolds(a, in.Amount, in.K, in.Owed) // why:owed"


def freed_wire_mutants(m):
    """The permissive attacks that live in the shared per-input function. m(name, test, only, *edits)."""
    m("attack: the nullifier takes a free r", "free_r", ("lit", HINT_INIT, HINT, SPEND),
      ("lit", NULLIFIER, "a.AssertIsEqual(hashNullifier(a, in.Sk, cIn, freed(a, in.RIn)), in.Nullifier)", SPEND))
    m("attack: the lookup takes a free age", "age", ("lit", HINT_INIT, HINT, SPEND),
      ("lit", LOOKUP, "KLookup(a, freed(a, in.Age), in.K, in.KPath)", SPEND))
    m("attack: the demurrage check takes a free k", "k", ("lit", HINT_INIT, HINT, SPEND),
      ("lit", OWED_CALL, "owedHolds(a, in.Amount, freed(a, in.K), in.Owed)", SPEND))


def freed_site_mutants(new, skip=()):
    """Story 24.7c: one freed read per mutant, in the shared per-input function and in the two tree walks. new(wire, at, *edits).
    skip: (wire, at) pairs left out. The two-input circuit leaves out sk at the nullifier and epoch at the age (DW-2134): the shared function's
    mutant frees BOTH calls with one answer and no one forged answer fits both inputs, so it would be red in every case; the circuit's own
    call-site mutants (one per input) replace it."""
    helper = ("lit", HINT_INIT, HINT, SPEND)
    commit = "cIn := hashNote(a, in.Pk, in.Amount, in.RIn, in.Stamp)"
    age_eq = "a.AssertIsEqual(a.Add(in.Stamp, in.Age), in.Epoch)"
    walk = "merkleRoot(a, cIn, in.Index, in.Path)"
    for wire, at, old, replaced in [
        ("sk", "nullifier", NULLIFIER, NULLIFIER.replace("in.Sk", "freed(a, in.Sk)")),
        ("amount", "commitment", commit, commit.replace("in.Amount", "freed(a, in.Amount)")),
        ("amount", "demurrage", OWED_CALL, OWED_CALL.replace("in.Amount", "freed(a, in.Amount)")),
        ("owed", "demurrage", OWED_CALL, OWED_CALL.replace("in.Owed", "freed(a, in.Owed)")),
        ("stamp", "commitment", commit, commit.replace("in.Stamp", "freed(a, in.Stamp)")),
        ("stamp", "age", age_eq, age_eq.replace("in.Stamp", "freed(a, in.Stamp)")),
        ("epoch", "age", age_eq, age_eq.replace("in.Epoch", "freed(a, in.Epoch)")),
        ("r", "commitment", commit, commit.replace("in.RIn", "freed(a, in.RIn)")),
        ("cin", "walk", walk, walk.replace("cIn", "freed(a, cIn)")),
        ("cin", "nullifier", NULLIFIER, NULLIFIER.replace("cIn", "freed(a, cIn)")),
        ("age", "equation", age_eq, age_eq.replace("in.Age", "freed(a, in.Age)")),
        ("k", "lookup", LOOKUP, LOOKUP.replace("in.K,", "freed(a, in.K),")),
    ]:
        if (wire, at) not in skip:
            new(wire, at, helper, ("lit", old, replaced, SPEND))

    # The note tree's walk frees ONE level's read (level 1): freeing it at level 0 would also free the commitment itself, so that mutant would
    # accept `cin`'s case too. The k tree's walk frees the read at every level and lies at level 0, where no other mutant's key stands.
    select, total = "a.Select(idx[i], path[i], cur)", "a.Sub(a.Add(cur, path[i]), left)"
    for tree, file, node_hash, free, prelude in [
        ("walk", SPEND, "hashNode", "freedAtLevel1(a, i, {})", [helper]),
        ("kwalk", KLOOKUP, "hashKNode", "freed(a, {})", [("lit", 'import "github.com/consensys/gnark/frontend"\n', KLOOKUP_HINT, KLOOKUP)]),
    ]:
        prefix = "k" if tree == "kwalk" else ""
        for wire, site, old, new_line in [
            ("path", "select", select, select.replace("path[i]", free.format("path[i]"))),
            ("path", "sum", total, total.replace("path[i]", free.format("path[i]"))),
            ("node", "select", select, select.replace("cur)", free.format("cur") + ")")),
            ("node", "sum", total, total.replace("(cur,", "(" + free.format("cur") + ",")),
            ("left", "sum", total, total.replace("left)", free.format("left") + ")")),
            ("left", "hash", f"cur = {node_hash}(a, left, right)", f"cur = {node_hash}(a, {free.format('left')}, right)"),
        ]:
            new(prefix + wire, f"{tree}_{site}", *prelude, ("lit", old, new_line, file))


def other_r_edits():
    """The edits that let the nullifier's r be EITHER the note's own or SpendInput.Other (set by the caller's circuit)."""
    return [("lit", "Epoch, Owed     frontend.Variable\n", "Epoch, Owed     frontend.Variable\n\tOther           frontend.Variable\n", SPEND),
            ("lit", HINT_INIT, HINT, SPEND),
            ("lit", NULLIFIER, "rN := freed(a, in.RIn)\n\ta.AssertIsEqual(a.Mul(a.Sub(rN, in.RIn), a.Sub(rN, in.Other)), 0)\n\t"
             "a.AssertIsEqual(hashNullifier(a, in.Sk, cIn, rN), in.Nullifier)", SPEND)]


# ---- Story 24.7c: the multi-site wire table, as data, and the check that keeps it complete -------------------------------------------

FREED_TEST = "TestStory247cEveryFreedWireIsRefused"
SHAPE_TEST = "TestStory1726OneDecompositionAndNoSecondIndex"
KLOOKUP = "payment/klookup.go"  # read by both circuits; mutated only in the runner's scratch copy
CIRCUIT2 = "payment2/circuit.go"
VECTORS = {"payment": "testdata/cases.json", "payment2": "testdata/cases2.json"}

# One read of a wire. `anchor` is the source line (or its distinctive part) that reads it. Either `mutant` frees exactly this read and
# `cases` are the attack cases it must accept, or `reason` says why no mutant frees it.
Site = collections.namedtuple("Site", "at file anchor mutant cases reason")


def covered(at, file, anchor, mutant, *cases):
    return Site(at, file, anchor, mutant, cases, None)


def read_only(file, anchor, reason, at="its one site"):
    return Site(at, file, anchor, None, (), reason)


ONE_COMMITMENT = "one commitment reads it: a free copy is only another choice of the same private value"
ONE_ASSERTION = "public, one assertion reads it; the removed-assertion mutant exists"
BYTES = ("a range check and the digest: the digest is the only consumer of the bytes and the node recomputes it from the carried bytes; "
         "the range check is TestStory1726aByteRange's")
ONE_WALK = "one site besides its range check: it is the prover's own witness"

NOTE_WALK = [("path", "select", "left := a.Select(idx[i], path[i], cur)"), ("path", "sum", "right := a.Sub(a.Add(cur, path[i]), left)"),
             ("node", "select", "left := a.Select(idx[i], path[i], cur)"), ("node", "sum", "right := a.Sub(a.Add(cur, path[i]), left)"),
             ("left", "sum", "right := a.Sub(a.Add(cur, path[i]), left)")]


def wire_table(pkg):
    """wire (as wire_uses names it) -> one Site per read the sources make."""
    two = pkg == "payment2"
    pfx = "payment." if two else ""  # the two-input circuit calls the one-input package; the one-input circuit is that package
    circuit = CIRCUIT2 if two else CIRCUIT
    sides = [("A", "a"), ("B", "b")] if two else [("", "")]

    def both(name):
        """The cases of a mutant in the shared per-input function: it frees the read of BOTH inputs of the two-input circuit."""
        return (name + "_a", name + "_b") if two else (name,)

    def shared(at, anchor, wire, site=None):
        site = site or at
        return covered(at, SPEND, anchor, f"attack: {wire} free at {site}", *both(f"freed_{wire}_at_{site}"))

    def shared_value(at, anchor, wire, site=None):
        """A wire whose value is the same on both inputs: one case, which lies for both."""
        site = site or at
        return covered(at, SPEND, anchor, f"attack: {wire} free at {site}", f"freed_{wire}_at_{site}")

    def own(at, anchor, wire, site=None):
        site = site or at
        return covered(at, circuit, anchor, f"attack: {wire} free at {site}", f"freed_{wire}_at_{site}")

    commit = "cIn := hashNote(a, in.Pk, in.Amount, in.RIn, in.Stamp)"
    w = {}
    cons = "a.AssertIsEqual(a.Add(c.AmountA, c.AmountB)" if two else "a.AssertIsEqual(c.Amount, a.Add(c.V0, c.V1, c.Owed, c.Fee))"
    out0, out1 = pfx + "HashNote(a, c.Pk0, c.V0, c.R0, c.Epoch)", pfx + "HashNote(a, c.Pk1, c.V1, c.R1, c.Epoch)"

    age_eq = "a.AssertIsEqual(a.Add(in.Stamp, in.Age), in.Epoch)"
    w["Sk"] = [own("key", "pk := " + pfx + "HashPK(a, c.Sk)", "sk")]
    if two:
        # DW-2134: each CALL of the shared function is a site, and the circuit's call-site mutant frees that one call (as pk_a and pk_b do)
        w["Sk"] += [covered(f"nullifier {x}", circuit, f"Pk: pk, Sk: c.Sk, Amount: c.Amount{side}", f"attack: sk_{x} free at nullifier",
                            f"freed_sk_at_nullifier_{x}") for side, x in sides]
        w["Epoch"] = [covered(f"age {x}", circuit, f"Nullifier: c.Nf{side}, Epoch: c.Epoch", f"attack: epoch_{x} free at age",
                              f"freed_epoch_at_age_{x}") for side, x in sides]
    else:
        w["Sk"] += [shared_value("nullifier", NULLIFIER, "sk") for _ in sides]
        w["Epoch"] = [shared_value("age", age_eq, "epoch") for _ in sides]
    w["Epoch"] += [own("out0", out0, "epoch"), own("out1", out1, "epoch")]
    for slot, out in (("0", out0), ("1", out1)):
        w["V" + slot] = [own("conservation", cons, "v" + slot), own("out" + slot, out, "v" + slot)]
    w["Fee"] = [own("conservation", cons, "fee")]  # the other reader is the node, which credits the miner the public fee

    # pk: derived once, read by each input's commitment
    w["pk"] = []
    for side, x in sides:
        call = f"Pk: pk, Sk: c.Sk, Amount: c.Amount{side}"
        wire = "pk_" + x if two else "pk"
        w["pk"].append(covered("commitment", circuit, call if two else "pk := HashPK(a, c.Sk)",
                               f"attack: {wire} free at commitment", "freed_pk_at_commitment" + ("_" + x if two else "")))

    for side, x in sides:
        suffix = "_" + x if two else ""

        def per_input(at, wire):
            """A site in the circuit's own Define that reads one input's wire."""
            return covered(at, circuit, cons, f"attack: {wire}{suffix} free at {at}", f"freed_{wire}_at_{at}{suffix}")

        w["Amount" + side] = [shared("commitment", commit, "amount"), shared("demurrage", OWED_CALL, "amount"), per_input("conservation", "amount")]
        w["Owed" + side] = [shared("demurrage", OWED_CALL, "owed"), per_input("conservation", "owed")]
        w["Stamp" + side] = [shared("commitment", commit, "stamp"), shared("age", age_eq, "stamp")]
        w["RIn" + side] = [shared("commitment", commit, "r"),
                           covered("nullifier", SPEND, NULLIFIER, "attack: the nullifier takes a free r", "free_r_in_nullifier" + suffix if two else "free_r_in_the_nullifier")]
        w["Age" + side] = [shared("equation", age_eq, "age"),
                           covered("lookup", SPEND, LOOKUP, "attack: the lookup takes a free age", f"free_lookup_age{suffix}_owes_nothing")]
        w["K" + side] = [shared("lookup", LOOKUP, "k"),
                         covered("demurrage", SPEND, OWED_CALL, "attack: the demurrage check takes a free k", f"free_k{suffix}_into_owed_owes_nothing")]
        w["KPath" + side] = [read_only(SPEND, LOOKUP, ONE_WALK)]
        w["Path" + side] = [read_only(SPEND, "merkleRoot(a, cIn, in.Index, in.Path)", ONE_WALK)]
        if two:
            wire = "nf_" + x
            w["Nf" + side] = [
                covered("assertion", SPEND, NULLIFIER, "attack: nf free at assertion", "freed_nf_at_assertion_a", "freed_nf_at_assertion_b"),
                covered("distinctness", circuit, "a.AssertIsDifferent(c.NfA, c.NfB)", f"attack: {wire} free at distinctness", "freed_nf_at_distinctness")]
            w["Index" + side] = [
                covered("walk", SPEND, "merkleRoot(a, cIn, in.Index, in.Path)", "attack: index free at walk", "freed_index_at_walk_a", "freed_index_at_walk_b"),
                # NOT SEPARABLE ALONE (equal indices already mean one leaf and equal nullifiers): the expected survivor of mutants2_v2.py stays, and
                # this JOINT mutant frees both distinctness assertions (it also accepts the nullifier distinctness' own case, which needs one of them)
                covered("distinctness", circuit, "a.AssertIsDifferent(c.IndexA, c.IndexB)", "attack: both distinctness assertions freed",
                        "freed_same_note_twice", "freed_nf_at_distinctness")]
    if two:
        w["Root"] = [covered("walk A", circuit, "Root: c.Root, Nullifier: c.NfA,", "attack: root_a free at walk", "freed_root_at_walk_a"),
                     covered("walk B", circuit, "Root: c.Root, Nullifier: c.NfB,", "attack: root_b free at walk", "freed_root_at_walk_b")]
    else:
        w["Root"] = [read_only(SPEND, "in.Root)", ONE_ASSERTION)]
        w["Index"] = [read_only(SPEND, "merkleRoot(a, cIn, in.Index, in.Path)", ONE_WALK)]
        w["Nullifier"] = [read_only(SPEND, NULLIFIER, ONE_ASSERTION)]

    for name, anchor in (("Pk0", out0), ("R0", out0), ("Pk1", out1), ("R1", out1)):
        w[name] = [read_only(circuit, anchor, ONE_COMMITMENT)]
    for name in ("Out0", "Out1", "Ct0", "Ct1"):
        w[name] = [read_only(circuit, "c." + name + ")", ONE_ASSERTION)]
    for name in ("Cipher0", "Tag0", "Cipher1", "Tag1", "TrailerHash"):
        w[name] = [read_only(circuit, "c." + name, BYTES)]

    # the derived wires of the shared function and of the two tree walks
    w["SpendChecks.cIn"] = [shared("walk", "merkleRoot(a, cIn, in.Index, in.Path)", "cin"), shared("nullifier", NULLIFIER, "cin")]
    for wire, fn_name in (("path", "path"), ("node", "cur"), ("left", "left")):
        rows, krows = [], []
        for _, site, anchor in [t for t in NOTE_WALK if t[0] == wire]:
            rows.append(shared("walk_" + site, anchor, wire, "walk_" + site))
            krows.append(covered("kwalk_" + site, KLOOKUP, anchor, f"attack: k{wire} free at kwalk_{site}", *both(f"freed_k{wire}_at_kwalk_{site}")))
        if wire == "left":
            rows.append(shared("walk_hash", "cur = hashNode(a, left, right)", wire, "walk_hash"))
            krows.append(covered("kwalk_hash", KLOOKUP, "cur = hashKNode(a, left, right)", "attack: kleft free at kwalk_hash", *both("freed_kleft_at_kwalk_hash")))
        w["merkleRoot." + fn_name], w["kRootFrom." + fn_name] = rows, krows
    not_separable = ("NOT SEPARABLE BY ANY WITNESS: leaf i of the k tree commits to i, so the leaf of one age does not authenticate at another's "
                     "position. The joint form (both reads free) is 'attack: the lookup takes a free age'. Heiko to confirm")
    w["kRootFrom.age"] = [read_only(KLOOKUP, "idx := bits(a, age, KTreeDepth)", not_separable, "position"),
                          read_only(KLOOKUP, "cur := hashKLeaf(a, age, k)", not_separable, "leaf")]
    return w


# DW-2135: owedHolds' two locals are each read at TWO sites, a range check (a `Bits(` line, which wire_uses leaves out) and the demurrage
# equation. They have no freed-wire mutant: each row names the anchors of its two reads and why the removal mutants stand in. Listed by
# --check-table; table_problems checks that every anchor is still in the source.
COVERED_IN_EFFECT = {
    "owedHolds.rem": (SPEND, ("bits(a, rem[0], 64)", "a.Add(a.Mul(owed, scale), rem[0])"),
                      "a freed rem at the range check is killed in effect by 'range check on the remainder removed' (the remainder is then unbounded and the "
                      "remainder test goes red), and at the equation it is the prover's own remainder witness, pinned "
                      "uniquely by the equation and the 64-bit check"),
    "owedHolds.deficit": (SPEND, ("bits(a, deficit, 65)", "a.Mul(amount, deficit)"),
                          "a freed deficit at the 65-bit check is killed in effect by 'k <= 2^64 removed' (TestStory1726aTheOwedRuleRefusesAKAboveTheScale), and "
                          "at the equation it gives no more power than the free-k mutant 'attack: the demurrage check takes a free k', which is killed by its own case"),
}


# wires nothing but their range check reads
RANGE_ONLY = {"payment": {"City": "published; the node judges it"}, "payment2": {"CityA": "published; the node judges it", "CityB": "published; the node judges it"}}

NOT_WIRES = {"a", "i", "in", "err", "nil", "payment", "frontend", "scale", "scaleM1", "TreeDepth", "KTreeDepth", "CtLen", "TagLen"}


def go_body(text, header):
    """The body of one Go function, comments removed."""
    found = re.search(r"^func " + header + r".*?^}\n", re.sub(r"//[^\n]*", "", text), re.M | re.S)
    if not found:
        sys.exit(f"the wire table's check cannot find `func {header}`: the sources changed")
    return found.group(0).split("\n", 1)[1]


def reading_lines(body):
    """The lines that read wires into constraints: not the bare range checks, hint calls, returns or loop headers."""
    for line in body.splitlines():
        text = line.strip()
        if text and not text.startswith(("bits(", "payment.Bits(", "bits :=", "return", "for ", "if err", "panic(")) and "NewHint(" not in text:
            yield text


def wire_uses(pkg, root=HERE):
    """Plain text counts: how many places read each wire. The circuit's own fields (c.X), and the two derived-wire names pk and cIn, are
    counted over Define and SpendChecks (a field bound into SpendChecks counts its reads there, once per call); the tree walks' locals
    that are read twice are counted in their own functions."""
    circuit = (root / pkg / "circuit.go").read_text()
    spend = (root / SPEND).read_text()
    klookup = (root / KLOOKUP).read_text()
    define = go_body(circuit, r"\(c \*Circuit\) Define")
    call = r"(?:payment\.)?SpendChecks\(a, &(?:payment\.)?SpendInput\{(.*?)\}\)"
    calls = re.findall(call, define, re.S)
    rest = "\n".join(reading_lines(re.sub(call, "", define, flags=re.S)))
    uses = collections.Counter(re.findall(r"\bc\.(\w+)", rest))
    uses["pk"] += len(re.findall(r"(?<![.\w])pk(?!\w)(?!\s*:=)", rest))
    shared_body = "\n".join(reading_lines(go_body(spend, r"SpendChecks\(")))
    inside = collections.Counter(re.findall(r"\bin\.(\w+)", shared_body))
    for literal in calls:
        for field, wire in re.findall(r"(\w+):\s*&?(?:c\.)?(\w+)", literal):
            uses[wire] += inside[field]
    for fn, text in (("SpendChecks", spend), ("merkleRoot", spend), ("owedHolds", spend), ("kRootFrom", klookup)):
        local = collections.Counter()
        for line in reading_lines(go_body(text, fn + r"\(")):
            right = re.split(r":=|(?<![=!<>])=(?!=)", line, maxsplit=1)[-1]
            local.update(n for n in re.findall(r"(?<![.\w])([A-Za-z_]\w*)(?![\w(.])", right) if n not in NOT_WIRES)
        uses.update({f"{fn}.{n}": c for n, c in local.items() if c >= 2})
    return {wire: n for wire, n in uses.items() if n}


def fields_of(pkg, root=HERE):
    struct = re.search(r"^type Circuit struct \{\n(.*?)^}", re.sub(r"//[^\n]*", "", (root / pkg / "circuit.go").read_text()), re.M | re.S).group(1)
    names = []
    for line in struct.splitlines():
        found = re.match(r"\s*([A-Z]\w*(?:\s*,\s*[A-Z]\w*)*)\s", line)
        if found:
            names += [n.strip() for n in found.group(1).split(",")]
    return names


def table_problems(pkg, mutant_names, root=HERE, table=None, cases=None):
    """Every way the table can be incomplete or stale. An empty list is a pass."""
    table = wire_table(pkg) if table is None else table
    if cases is None:
        cases = [c["name"] for c in json.loads((root / VECTORS[pkg]).read_text())["cases"]]
    bad = []
    uses = wire_uses(pkg, root)
    for wire, n in sorted(uses.items()):
        if wire not in table:
            bad.append(f"{pkg}: the wire {wire} is read at {n} place(s) and the table has no row for it")
        elif len(table[wire]) != n:
            bad.append(f"{pkg}: the wire {wire} is read at {n} place(s) and the table lists {len(table[wire])}")
    bad += [f"{pkg}: the table lists {wire}, which the sources no longer read" for wire in sorted(set(table) - set(uses))]
    for wire, (file, anchors, reason) in COVERED_IN_EFFECT.items():
        bad += [f"{pkg}: {wire} is listed as covered in effect and {file} no longer has the line `{a}`" for a in anchors if a not in (root / file).read_text()]
        if not reason:
            bad.append(f"{pkg}: {wire} is listed as covered in effect without a reason")
    for field in fields_of(pkg, root):
        if field not in table and field not in RANGE_ONLY[pkg]:
            bad.append(f"{pkg}: the circuit's wire {field} is neither in the table nor listed as range-checked only")
    claimed = set()
    for wire, sites in table.items():
        for site in sites:
            where = f"{pkg}: {wire} at {site.at}"
            if site.anchor not in (root / site.file).read_text():
                bad.append(f"{where}: {site.file} no longer has the line `{site.anchor}`")
            if site.mutant is None:
                if not site.reason:
                    bad.append(f"{where}: no mutant and no reason")
                continue
            if site.mutant not in mutant_names:
                bad.append(f"{where}: the suite has no mutant `{site.mutant}`")
            if not site.cases:
                bad.append(f"{where}: no attack case")
            bad += [f"{where}: the vector file has no case `{c}`" for c in site.cases if c not in cases]
            claimed.update(site.cases)
    bad += [f"{pkg}: the case `{c}` of the vector file is in no row of the table" for c in cases if c.startswith("freed_") and c not in claimed]
    return bad


def red_set_of(pkg, mutant):
    """The subtests a new attack mutant must turn red, and nothing else."""
    return {f"{FREED_TEST}/{c}" for sites in wire_table(pkg).values() for site in sites if site.mutant == mutant for c in site.cases if c.startswith("freed_")}


def check_table(pkg):
    bad = table_problems(pkg, {name for name, _, _ in base.M})
    if bad:
        print("\n".join(bad))
        sys.exit(1)
    table = wire_table(pkg)
    sites = [s for rows in table.values() for s in rows]
    print(f"{pkg}: the wire table is complete: {len(table)} wires, {len(sites)} reads, "
          f"{len({s.mutant for s in sites if s.mutant})} freed-wire mutants, {sum(1 for s in sites if s.mutant is None)} reads with a reason instead")
    print(f"{pkg}: covered in effect by removal mutants, with no freed-wire mutant (DW-2135): " + ", ".join(f"{w} ({len(a)} reads)" for w, (_, a, _) in COVERED_IN_EFFECT.items()))


# ---- Story 18.20 criterion 1: the census of assertions, as data (testdata/assertions.json), and the check that ties it to the sources ------
#
# An ASSERTION CALL is a source line (comment stripped, not a `func` header) that calls one of ASSERTION_CALLS: the constraint-making
# assertions of gnark's API, the decomposition that is the module's range check (`bits`, `Bits`, `ToBinary`), and the two helpers whose
# whole body is assertions (`KLookup`, `owedHolds`). Every such line carries a `// why:<class>` tag; every tagged line has ONE row of the
# table; every row names a mutant of this suite that removes (or, where noted, weakens) it and what that mutant turns red. TestStory1820-
# TheAssertionCensus (payment/ and payment2/) makes the same checks in Go, except the two that need this suite (the mutant and its killer).
# A text census, with its limits: a call through an alias other than these names (payment2's `bits := payment.Bits` is covered by name)
# is not seen, and `IsZero`, `Select` and the hash gadgets are not assertions here.

CENSUS = "testdata/assertions.json"
ASSERTION_CALLS = ("AssertIsEqual", "AssertIsDifferent", "AssertIsBoolean", "AssertIsCrumb", "AssertIsLessOrEqual", "ToBinary", "bits", "Bits",
                   "KLookup", "owedHolds")
CALL_RE = re.compile(r"\b(?:" + "|".join(ASSERTION_CALLS) + r")\(")
TAG_RE = re.compile(r"//\s*why:(\w+)")
CIRCUIT_OF = {"payment": "one", "payment2": "two"}
# The sources each circuit's census reads: its own package, and for two inputs also the one-input package's shared files (not its circuit).
SCAN = {"payment": (("payment",), ()), "payment2": (("payment2", "payment"), ("payment/circuit.go",))}
CENSUS_TEST = "TestStory1820TheAssertionCensus"

# Set by install() (criterion 1b): the survivors SETTLED by a pair mutant (survivor -> (pair mutant, the argument it rests on)), and the one
# kind that may stay, NOT SEPARABLE BY ANY WITNESS (survivor -> the argument, for Heiko). Every other expected survivor is the no-op control.
PAIRED = {}
NOT_SEPARABLE = {}

Line = collections.namedtuple("Line", "file line text tag call")


def source_lines(pkg, root=HERE, texts=None):
    """Every line of the census's sources: (file, line number, text, its why tag or None, whether it holds an assertion call). texts: a
    file's text to read instead of the file's own (a mutant's, for census_red)."""
    dirs, skip = SCAN[pkg]
    texts = texts or {}
    out = []
    for d in dirs:
        for path in sorted((root / d).glob("*.go")):
            rel = f"{d}/{path.name}"
            if path.name.endswith("_test.go") or rel in skip:
                continue
            for n, text in enumerate((texts[rel] if rel in texts else path.read_text()).splitlines(), 1):
                code = text.split("//", 1)[0]
                tag = TAG_RE.search(text)
                call = bool(CALL_RE.search(code)) and not code.lstrip().startswith("func ")
                out.append(Line(rel, n, text, tag.group(1) if tag else None, call))
    return out


def assertion_sites(pkg, root=HERE):
    """The tagged lines of the census: the assertions the sources say they hold, found by reading them."""
    return [s for s in source_lines(pkg, root) if s.tag]


def census_table(root=HERE):
    return json.loads((root / CENSUS).read_text())


def test_names(pkg, root=HERE):
    """The top-level tests of a package's _test.go files."""
    names = set()
    for path in (root / pkg).glob("*_test.go"):
        names.update(re.findall(r"^func (Test\w+)\(\w+ \*testing\.T\)", path.read_text(), re.M))
    return names


def site_problems(pkg, table, lines):
    """The census's checks of the sources against the table's rows: what TestStory1820TheAssertionCensus checks of the lines (an assertion
    call without a tag, a tag without a call or a row, a row without its line or with another tag, a line two rows claim)."""
    bad = []
    if table.get("assertion_calls") != list(ASSERTION_CALLS):
        bad.append(f"{pkg}: the table's assertion_calls {table.get('assertion_calls')} differ from this checker's {list(ASSERTION_CALLS)}")
    by_file = collections.defaultdict(list)
    for s in lines:
        by_file[s.file].append(s)
        if s.call and not s.tag:
            bad.append(f"{pkg}: {s.file}:{s.line}: an assertion call without a `// why:` tag: {s.text.strip()}")
        if s.tag and not s.call:
            bad.append(f"{pkg}: {s.file}:{s.line}: a `// why:{s.tag}` tag on a line that holds no assertion call")
    claimed = collections.Counter()
    for r in table.get(CIRCUIT_OF[pkg], {}).get("rows", []):
        where = f"{pkg}: the row of {r.get('file')} `{r.get('anchor')}`"
        hits = [s for s in by_file.get(r.get("file"), []) if r.get("anchor") and r["anchor"] in s.text]
        if len(hits) != 1:
            bad.append(f"{where}: finds {len(hits)} lines of the census's sources, not one" + (" (a row without a line)" if not hits else ""))
        else:
            claimed[(hits[0].file, hits[0].line)] += 1
            if hits[0].tag != r.get("tag"):
                bad.append(f"{where}: its tag is {r.get('tag')!r}, the line's ({hits[0].file}:{hits[0].line}) is {hits[0].tag!r}")
    for s in lines:
        if s.tag and claimed[(s.file, s.line)] == 0:
            bad.append(f"{pkg}: {s.file}:{s.line}: `// why:{s.tag}` has no row in {CENSUS}")
        elif claimed[(s.file, s.line)] > 1:
            bad.append(f"{pkg}: {s.file}:{s.line}: {claimed[(s.file, s.line)]} rows claim the line")
    return bad


def edited_texts(file, edits, root=HERE):
    """The texts a mutant's edits give the files they touch, as base.prepare applies them (without a scratch tree)."""
    default = file if "/" in file else "payment/" + file
    texts = {}
    for edit in edits:
        kind, a, b = edit[:3]
        rel = (edit[3] if "/" in edit[3] else "payment/" + edit[3]) if len(edit) == 4 else default
        text = texts[rel] if rel in texts else (root / rel).read_text()
        texts[rel] = re.sub(a, lambda _m: b, text, count=1, flags=re.S) if kind == "re" else text.replace(a, b, 1)
    return texts


def census_red(pkg, file, edits, root=HERE):
    """Whether TestStory1820TheAssertionCensus goes red under a mutant: its rules applied to the mutated text (a structural detector: a mutant
    that rewrites a tagged line, or adds an assertion without a tag, is noticed there besides wherever its case is)."""
    texts = edited_texts(file, edits, root)
    try:
        table = json.loads(texts[CENSUS]) if CENSUS in texts else census_table(root)
    except (FileNotFoundError, ValueError):
        return True
    return bool(site_problems(pkg, table, source_lines(pkg, root, texts)))


def adds_hint(edits):
    """Whether a mutant brings a hint into the circuit (TestStory1820TheHintCensus pins the kinds and their counts: a second, named detector)."""
    return any("NewHint(" in edit[2] for edit in edits)


def census_problems(pkg, root=HERE, table=None, mutant_names=None, killed_by=None, cases=None, tests=None, survivors=None):
    """Every way the census is incomplete or stale for one circuit. An empty list is a pass. The defaults are the installed suite's."""
    try:
        table = census_table(root) if table is None else table
    except FileNotFoundError:
        return [f"{pkg}: the census table {CENSUS} is missing"]
    mutant_names = {name for name, _, _ in base.M} if mutant_names is None else mutant_names
    killed_by = base.KILLED_BY if killed_by is None else killed_by
    survivors = base.EXPECTED_SURVIVORS if survivors is None else survivors
    if cases is None:
        cases = {c["name"]: c["expect"] for c in json.loads((root / VECTORS[pkg]).read_text())["cases"]}
    tests = test_names(pkg, root) if tests is None else tests
    rows = table.get(CIRCUIT_OF[pkg], {}).get("rows", [])
    bad = site_problems(pkg, table, source_lines(pkg, root))
    for r in rows:
        where = f"{pkg}: the row of {r.get('file')} `{r.get('anchor')}`"
        if r.get("mutant") not in mutant_names:
            bad.append(f"{where}: the suite has no mutant `{r.get('mutant')}`")
        for c in r.get("cases", []):
            if c not in cases:
                bad.append(f"{where}: the vector file has no case `{c}`")
            elif cases[c] != "refuse":
                bad.append(f"{where}: the case `{c}` is `{cases[c]}`, not `refuse`")
        bad += [f"{where}: the package's tests have no `{t}`" for t in r.get("tests", []) if t not in tests]
        if r.get("not_separable"):
            if r.get("mutant") not in NOT_SEPARABLE:
                bad.append(f"{where}: says not separable, and its mutant is not the suite's not-separable survivor")
            continue
        if not r.get("cases") and not r.get("tests"):
            bad.append(f"{where}: names no case and no test that its mutant turns red")
        killer = killed_by.get(r.get("mutant"))
        if killer not in {CASES + c for c in r.get("cases", [])} | set(r.get("tests", [])):
            bad.append(f"{where}: the suite does not require its mutant to be killed by the row's case or test (KILLED_BY is {killer!r})")
    # every killer the suite names exists (a renamed test would make its mutant's verdict unreachable)
    for name, killer in sorted(killed_by.items()):
        top, _, sub = killer.partition("/")
        if top not in tests:
            bad.append(f"{pkg}: the mutant `{name}` must be killed by {top}, which the package's tests do not have")
        elif top + "/" == CASES and sub not in cases:
            bad.append(f"{pkg}: the mutant `{name}` must be killed by the case `{sub}`, which the vector file does not have")
    # criterion 1b: a survivor is the control, or a mutant no witness kills alone that is settled by a pair (killed by name) or is the one
    # permitted kind (not separable); a settled one either survives or dies by name in the census of assertions, never quietly elsewhere
    for name in sorted(survivors):
        if name != NOOP and name not in PAIRED and name not in NOT_SEPARABLE:
            bad.append(f"{pkg}: the survivor `{name}` is neither settled by a pair mutant nor listed as not separable by any witness")
    for name, (pair, why) in sorted(PAIRED.items()):
        if pair not in mutant_names or pair not in killed_by:
            bad.append(f"{pkg}: the survivor `{name}` is settled by `{pair}`, which the suite does not have or does not require killed by name")
        if not why:
            bad.append(f"{pkg}: the survivor `{name}` is settled without its argument")
    for name in sorted(set(PAIRED) | set(NOT_SEPARABLE)):
        if name not in mutant_names:
            bad.append(f"{pkg}: `{name}` is listed as settled and the suite has no such mutant")
        elif name not in survivors and killed_by.get(name) != CENSUS_TEST:
            bad.append(f"{pkg}: `{name}` is listed as settled and is neither a survivor nor killed by {CENSUS_TEST}")
    return bad


def check_census(pkg):
    """--check-census: print the problems and exit 1, or write the table of the sites and exit 0."""
    bad = census_problems(pkg)
    if bad:
        print("\n".join(bad))
        sys.exit(1)
    key = CIRCUIT_OF[pkg]
    rows = census_table()[key]["rows"]
    by_site = {}
    for s in assertion_sites(pkg):
        by_site[(s.file, s.line)] = s
    out = []
    for r in rows:
        s = next(s for s in by_site.values() if s.file == r["file"] and r["anchor"] in s.text)
        out.append("\t".join([s.file, str(s.line), s.tag, r["mutant"], ",".join(r.get("cases", [])), ",".join(r.get("tests", []))]))
    try:
        commit = subprocess.run(["git", "rev-parse", "HEAD"], cwd=HERE, capture_output=True, text=True, check=True).stdout.strip()
    except (OSError, subprocess.CalledProcessError):
        commit = "unknown"
    dest = base.ROOT / "testnet" / "results" / "story-18-20" / f"assertions-{key}.tsv"
    dest.parent.mkdir(parents=True, exist_ok=True)
    dest.write_text(f"# written by {pathlib.Path(sys.argv[0]).name} --check-census at {commit} on {platform.node()}, {len(out)} sites\n"
                    "file\tline\ttag\tmutant\tcases\ttests\n" + "\n".join(out) + "\n")
    print(f"{pkg}: the census is complete: {len(out)} tagged assertions, each with its row, its mutant and what kills it; "
          f"{len(PAIRED)} survivor(s) settled by a pair mutant, {len(NOT_SEPARABLE)} not separable; written {dest.relative_to(base.ROOT)}")


def copied_mutants(m, k, cases):
    """The mutants of the shared per-input function, the sponge and the walks (the module has one copy of each), for either circuit's tests.
    m(name, file, *edits) names no test; k(test, name, file, *edits) names what must go red. cases: the case of each assertion."""
    # the per-input assertions, one at a time
    k(CASES + cases["tree"], "membership removed", SPEND,
      ("lit", "a.AssertIsEqual(merkleRoot(a, cIn, in.Index, in.Path), in.Root)", "a.Mul(merkleRoot(a, cIn, in.Index, in.Path), in.Root)"))
    k(CASES + cases["nullifier"], "nullifier assertion removed", SPEND, ("lit", NULLIFIER, "a.Mul(hashNullifier(a, in.Sk, cIn, in.RIn), in.Nullifier)"))
    k(CASES + cases["age"], "age assertion removed", SPEND, ("lit", "a.AssertIsEqual(a.Add(in.Stamp, in.Age), in.Epoch)", "a.Mul(a.Add(in.Stamp, in.Age), in.Epoch)"))
    k(CASES + cases["k_lookup"], "k lookup removed", SPEND, ("lit", LOOKUP, "for _, sibling := range in.KPath {\n\t\ta.Mul(sibling, sibling)\n\t}"))
    k(CASES + cases["owed"], "owed check removed", SPEND, ("lit", OWED_CALL, "a.Mul(in.K, in.Owed)"))
    k(CASES + cases["owed"], "owed equation assertion removed", SPEND,
      ("lit", "a.AssertIsEqual(num, a.Add(a.Mul(owed, scale), rem[0]))", "a.Mul(num, a.Add(a.Mul(owed, scale), rem[0]))"))
    k(CASES + cases["index"], "index range weakened to 41 bits", SPEND, ("lit", "bits(a, index, TreeDepth)", "bits(a, index, TreeDepth+1)"))
    # the nullifier's preimage and the note opened
    m("nullifier without r (the old statement's)", HASH, ("lit", "return sponge(a, tagNullifier, sk, commitment, r)", "return sponge(a, tagNullifier, sk, commitment)"))
    m("nullifier hashed without its tag", HASH, ("lit", "return sponge(a, tagNullifier, sk, commitment, r)", "return sponge(a, sk, commitment, r)"))
    m("nullifier from pk, not sk", SPEND, ("lit", "hashNullifier(a, in.Sk, cIn, in.RIn)", "hashNullifier(a, in.Pk, cIn, in.RIn)"))
    m("input note without its stamp", SPEND, ("lit", "hashNote(a, in.Pk, in.Amount, in.RIn, in.Stamp)", "hashNote(a, in.Pk, in.Amount, in.RIn, 0)"))
    m("input note without its amount", SPEND, ("lit", "hashNote(a, in.Pk, in.Amount, in.RIn, in.Stamp)", "hashNote(a, in.Pk, 0, in.RIn, in.Stamp)"))
    # the demurrage check
    m("owed rounded down", SPEND, ("lit", "num := a.Add(a.Mul(amount, deficit), scaleM1)", "num := a.Mul(amount, deficit)"),
      ("lit", "n.Mul(n, amount).Add(n, scaleM1)", "n.Mul(n, amount)", SPEND))
    m("no remainder in the owed equation", SPEND, ("lit", "a.Add(a.Mul(owed, scale), rem[0])", "a.Mul(owed, scale)"))
    m("deficit ignores k", SPEND, ("lit", "deficit := a.Sub(scale, k)", "deficit := a.Sub(scale, 0)"))
    m("owed equation drops the amount", SPEND, ("lit", "num := a.Add(a.Mul(amount, deficit), scaleM1)", "num := a.Add(deficit, scaleM1)"))
    m("remainder hint rounds down", SPEND, ("lit", "n.Mul(n, amount).Add(n, scaleM1)", "n.Mul(n, amount)"))
    m("demurrage scale 2^63", PARAMS, ("lit", "scale   = new(big.Int).Lsh(big.NewInt(1), 64)", "scale   = new(big.Int).Lsh(big.NewInt(1), 63)"))
    # the tree walk
    m("merkle path ignores the index", SPEND, ("lit", "a.Select(idx[i], path[i], cur)", "a.Select(a.Mul(idx[i], 0), path[i], cur)"))
    m("merkle path bit convention inverted", SPEND, ("lit", "a.Select(idx[i], path[i], cur)", "a.Select(idx[i], cur, path[i])"))
    m("merkle path reads the index most significant bit first", SPEND, ("lit", "a.Select(idx[i], path[i], cur)", "a.Select(idx[TreeDepth-1-i], path[i], cur)"))
    m("tree walk stops one level early", SPEND,
      ("lit", "for i := 0; i < TreeDepth; i++ {", "a.Mul(path[TreeDepth-1], path[TreeDepth-1])\n\tfor i := 0; i < TreeDepth-1; i++ {"))
    # the sponge, the tags, the digests
    m("digest ignores the view tag", HASH, ("lit", "blob = append(blob, tag...)", "_ = tag"))
    m("digest ignores the ciphertext", HASH, ("lit", "blob = append(blob, ct...)", "_ = ct"))
    head = "in := []frontend.Variable{tagCiphertext, BlobLen}\n\tin = append(in, blobWords(a, ct, tag)...)\n\t"
    slot0, slot1 = head + "in = append(in, trailerHash)", head + "return"
    m("slot 0's digest ignores the trailer hash", HASH, ("lit", slot0, head + "a.Mul(trailerHash, trailerHash)"))
    m("slot 0's digest ignores the blob length", HASH, ("lit", slot0, slot0.replace("BlobLen}", "0}")))
    m("slot 1's digest ignores the blob length", HASH, ("lit", slot1, slot1.replace("BlobLen}", "0}")))
    m("slot 0's digest with another tag", HASH, ("lit", slot0, slot0.replace("{tagCiphertext", "{tagNode")))
    m("slot 1's digest with another tag", HASH, ("lit", slot1, slot1.replace("{tagCiphertext", "{tagNode")))
    m("packing words of 30 bytes", PARAMS, ("lit", "WordBytes = 31", "WordBytes = 30"))
    m("node hash with the nullifier tag", HASH, ("lit", "sponge(a, tagNode, left, right)", "sponge(a, tagNullifier, left, right)"))
    m("the node tag changed", PARAMS, ("lit", 'hexInt("4147432f76312f6e6f6465")', 'hexInt("4147432f76312f6e6f7465")'))
    m("the nullifier tag changed", PARAMS, ("lit", 'hexInt("4147432f76312f6e756c6c6966696572")', 'hexInt("4147432f76312f6e756c6c6966696573")'))
    m("the ciphertext tag changed", PARAMS, ("lit", 'hexInt("4147432f76312f63697068657274657874")', 'hexInt("4147432f76312f63697068657274657875")'))
    m("sponge without its length in the capacity", HASH, ("lit", "new(big.Int).Mul(big.NewInt(int64(len(in))), two64)", "0"))
    m("sponge skips a rate lane", HASH, ("lit", "for l := 0; l < 3; l++ {", "for l := 0; l < 2; l++ {"))
    m("sponge takes the wrong output lane", HASH, ("lit", "\treturn s[0]\n}\n\n// The roles. Each", "\treturn s[1]\n}\n\n// The roles. Each"))
    m("s-box x^4", HASH, ("lit", "return a.Mul(x4, x)", "return x4"))
    m("one fewer full round at the end", HASH, ("lit", "r < 4 || r >= 60", "r < 4 || r >= 61"))
    m("a round constant changed where it is read", HASH, ("lit", "rcB[r][i] = hexInt(h)", "rcB[r][i] = hexInt(h)\n\t\t\tif r == 30 && i == 0 {\n\t\t\t\trcB[r][i] = new(big.Int).Add(rcB[r][i], big.NewInt(1))\n\t\t\t}"))
    m("the diagonal changed", HASH, ("lit", "diagB[i] = hexInt(h)", "diagB[i] = hexInt(h)\n\t\tif i == 2 {\n\t\t\tdiagB[i] = new(big.Int).Add(diagB[i], big.NewInt(1))\n\t\t}"))
    m("M_E changed", HASH, ("lit", "t5 := a.Add(a.Mul(t0, 4), t2)", "t5 := a.Add(a.Mul(t0, 3), t2)"))
    first = re.search(r'"([0-9a-f]{64})"', (HERE / "payment" / "constants_gen.go").read_text()).group(1)
    m("a digit of the constants file changed", "payment/constants_gen.go", ("lit", f'"{first}"', f'"{first[:-1]}{(int(first[-1], 16) + 1) % 16:x}"'))


def runner(pkg):
    """Fresh lists, and the four functions that fill them."""
    M, killed_by, only, exact = [], {}, {}, {}

    def m(name, file, *edits):
        M.append((name, file, list(edits)))

    def k(test, name, file, *edits):
        m(name, file, *edits)
        killed_by[name] = test

    def detectors(file, edits):
        """Story 18.20's structural tests that a mutant turns red besides its case, each a second, NAMED detector (as the shape test is for the
        k walk below): the hint census when it brings a hint in, the assertion census when it rewrites a tagged line or adds an untagged one."""
        return ({HINT_CENSUS} if adds_hint(edits) else set()) | ({CENSUS_TEST} if census_red(pkg, file, edits) else set())

    def attack(test, allowed, name, file, *edits):
        k(test, name, file, *edits)
        only[name] = set(allowed) | detectors(file, edits)

    def freed(name, file, *edits):
        """A Story 24.7c attack: red in exactly the subtests the wire table gives it."""
        red = red_set_of(pkg, name)
        if not red:
            sys.exit(f"{pkg}: the wire table gives the mutant `{name}` no attack case")
        allowed, killer = [FREED_TEST], sorted(red)[0]
        if pkg == "payment" and "kwalk" in name:
            # A freed wire inside the k lookup's walk adds a hint to the gadget, and the gadget's own shape test (klookup_test.go, in this package since
            # Story 24.7a folded the lookup into it) refuses a gadget with any hint but the one decomposition: a second, named detector, not an honest case.
            red = red | {SHAPE_TEST}
            allowed.append(SHAPE_TEST)
        red = red | detectors(file, edits)
        attack(killer, allowed, name, file, *edits)
        exact[name] = red

    def install(survivors, setup_may_fail, paired=None, not_separable=None, env=None):
        """survivors: the no-op control (and nothing else since Story 18.20). paired: survivor -> (pair mutant, the argument), each a mutant
        that survives alone because another assertion masks it, SETTLED by a pair mutant that removes both and is killed by name (criterion 1b).
        not_separable: survivor -> the argument, the one kind that may stay. env: mutant -> extra environment of its test run."""
        paired, not_separable = paired or {}, not_separable or {}
        allowed = dict(survivors)
        # No witness kills one of these alone (the argument says why; the pair shows it). Since Story 18.20 the census of assertions notices the
        # removed or weakened line itself, so such a mutant dies there, by name and structurally; one the census does not notice stays a survivor.
        settled = {name: f"SETTLED by the pair mutant '{pair}': {why}" for name, (pair, why) in paired.items()}
        settled.update(not_separable)
        for name, file, edits in M:
            if name in settled:
                if census_red(pkg, file, edits):
                    killed_by[name] = CENSUS_TEST
                    # Story 18.20 review (second pass): red in the two censuses ALONE. Every witness test must stay green under a settled survivor,
                    # which is the machine check of its argument (another assertion masks it); before the census it was the survivor list that held this.
                    only[name] = {CENSUS_TEST, HINT_CENSUS}
                    if (pkg, name) in VANISHED_WIDTH:
                        # D-918 (the room, 2026-12-11; DW-2061): this mutant removes the ONLY nBits call of its width (the census pins one each), so
                        # TestStory1820EveryHintKindRefusesADishonestAnswer goes red STRUCTURALLY ("no nBits call of width W"), not on a witness. Its top-level
                        # name joins ONLY, and EXACT pins the red LEAVES, so a later witness red anywhere else in that test (another width's lie, the
                        # remainder) is still a problem: the leaf-level pin is the guard, ONLY alone compares top-level names.
                        only[name] = only[name] | {HINT_KINDS}
                        exact[name] = set(VANISHED_WIDTH[(pkg, name)])
                else:
                    allowed[name] = settled[name]
        base.PKG = pkg
        base.M[:] = M
        base.NOT_A_KILL = r"_test\.go:\d+: setup: |^panic: "
        for target, new in [(base.KILLED_BY, killed_by), (base.ONLY, only), (base.EXACT, exact), (base.EXPECTED_SURVIVORS, allowed),
                            (base.ENV, env or {}), (PAIRED, paired), (NOT_SEPARABLE, not_separable)]:
            target.clear()
            target.update(new)
        base.SETUP_MAY_FAIL.clear()
        base.SETUP_MAY_FAIL.update(setup_may_fail)
        # Story 18.20 review P7: the two censuses are structural detectors, and one alone is not a kill. A mutant without a named killer (every
        # m() mutant) must be red in a witness test; the census kills by name only the settled survivors above (KILLED_BY = CENSUS_TEST: no
        # witness can separate them alone, their pair is killed by a witness) and the census mutants (k(), by name), which the runner leaves be.
        base.STRUCTURAL.clear()
        base.STRUCTURAL.update({CENSUS_TEST, HINT_CENSUS})

    return m, k, attack, freed, install


HINT_KINDS = "TestStory1820EveryHintKindRefusesADishonestAnswer"
# D-918 (DW-2061): a settled survivor that removes the one nBits call of a width; its exact red leaves (the censuses and the vanished width), read
# from the re-run of 2026-12-11 (each mutant alone, `python3 mutants_v2.py <name>`): inside the hint test only the vanished width's subtest is red.
VANISHED_WIDTH = {  # (package, mutant) -> its exact red leaves
    ("payment", "range check on K removed"): {f"{HINT_KINDS}/nbits_width_128", "TestStory1820TheAssertionCensus", "TestStory1820TheHintCensus"},
    ("payment", "k <= 2^65 (the bound weakened)"): {f"{HINT_KINDS}/nbits_width_65", "TestStory1820TheAssertionCensus", "TestStory1820TheHintCensus"},
    # the two-input circuit: both deficits go through the one `bits(a, deficit, 65)` line of spend.go, so editing that line removes BOTH width-65
    # calls (check.sh --all of 2026-12-11, the second run, the same mechanism as above)
    ("payment2", "k <= 2^64 removed"): {f"{HINT_KINDS}/nbits_width_65", "TestStory1820TheAssertionCensus", "TestStory1820TheHintCensus"},
    ("payment2", "k <= 2^65 (the bound weakened)"): {f"{HINT_KINDS}/nbits_width_65", "TestStory1820TheAssertionCensus", "TestStory1820TheHintCensus"},
}
RANGECHECK = "range checks through std/rangecheck (adds a commitment)"
NOOP = "no-op edit (the runner's own control)"
K_SURVIVOR = ("the lookup pins K to an entry of the frozen table (at most 2^64), and the demurrage check's deficit bound holds K's UPPER bound, K <= 2^64, by "
              "constraints too (not K >= 0: a 'negative' K, p - x, fits 65 bits; the lookup excludes it, and so do conservation and the 64-bit check on owed). "
              "Kept: it is what lets the bound be argued without the table (spend.go, WHY K IS BOUNDED). Confirmed by Heiko in D-918 (2026-12-11), wording corrected")
WIDE_SURVIVOR = ("an EQUIVALENT mutant: 2^64 - k for a k above the scale is a negative, a field element above 2^253 whenever K is below 2^128, and fits neither "
                 "65 bits nor 66")


def rangecheck_edits(circuit):
    """Add std/rangecheck (a commitment). The one-input circuit's `bits` is the package's own function (spend.go); the two-input circuit takes it as a local."""
    if circuit == CIRCUIT2:
        return [("lit", "bits := payment.Bits\n",
                 "bits := func(a frontend.API, v frontend.Variable, n int) []frontend.Variable {\n\t\trangecheck.New(a).Check(v, n)\n\t\treturn payment.Bits(a, v, n)\n\t}\n", circuit),
                ("lit", '"github.com/consensys/gnark/frontend"\n', '"github.com/consensys/gnark/frontend"\n\t"github.com/consensys/gnark/std/rangecheck"\n', circuit)]
    return [("lit", "func bits(a frontend.API, v frontend.Variable, n int) []frontend.Variable { return a.ToBinary(v, n) }",
             "func bits(a frontend.API, v frontend.Variable, n int) []frontend.Variable {\n\trangecheck.New(a).Check(v, n)\n\treturn a.ToBinary(v, n)\n}", SPEND),
            ("lit", '\t"github.com/consensys/gnark/frontend"\n', '\t"github.com/consensys/gnark/frontend"\n\t"github.com/consensys/gnark/std/rangecheck"\n', SPEND)]


# ---- Story 18.20 criterion 1b: the pair mutants. A survivor is a check another assertion masks; the pair removes BOTH, and its case (or test)
# is refused by each half alone and accepted by the pair, so the redundancy is exactly the argued one. ---------------------------------------
LOOKUP_REMOVED = ("lit", LOOKUP, "for _, sibling := range in.KPath {\n\t\ta.Mul(sibling, sibling)\n\t}", SPEND)  # as 'k lookup removed'
DEFICIT_66 = ("lit", "bits(a, deficit, 65)", "bits(a, deficit, 66)", SPEND)  # as 'k <= 2^65 (the bound weakened)'
# The pair tests (story_18_20_pairs_test.go of each package): no vector case can carry them (a dishonest remainder; a k of p - 2^64 - 1).
OWED_PAIR_TEST = "TestStory1820AnOwedOfAnotherRemainderIsRefused"
WIDE_PAIR_TEST = "TestStory1820ADeficitAbove2To65IsRefused"
WIDE_PAIR_WHY = ("the 66-bit bound differs from the 65-bit one only for a deficit in [2^65, 2^66), a k of p - 2^66 to p - 2^65 - 1, which the 128-bit "
                 "check on k refuses, and that check is itself masked by the lookup: the pair removes all three, and its test's k = p - 2^64 - 1 "
                 "(a deficit of 2^65 + 1) on a zero note is refused by the 65-bit bound alone")


def k_pair_name(k):
    return f"pair: range check on {k} removed, with the k lookup removed"


def wide_pair_name(k):
    return f"pair: the deficit bound weakened to 66 bits, with the range check on {k} and the k lookup removed"


# ---- Story 18.20 T7 (R3): a mutant per new test of Part A, each red in that test BY NAME (KILLED_BY) ------------------------------------
HINT_CENSUS = "TestStory1820TheHintCensus"
HINT_KINDS = "TestStory1820EveryHintKindRefusesADishonestAnswer"
SWEEP = "TestStory1820TheSingleWireSweepOnTheEdgeCases"
JOINT = "TestStory1820TheJointFreedomIsTheCommittedList"
NO_CALLER = "TestStory1820SubstituteRemainderHintHasNoProductionCaller"
COMPLETENESS = "TestStory1820CompletenessOverTheDomainThroughTheSolver"
# The completeness test skips (DW-2236) without the built generator: its mutant's run gets it, edges only (base.ENV; the runner refuses to
# start that mutant if the binary is missing). Build it: (cd circuits/plonk/vectors && cargo build --release --locked)
GEN_BIN = HERE / "vectors" / "target" / "release" / "agc-plonk-vectors"
COMPLETENESS_ENV = {"AGC_GEN_BIN": str(GEN_BIN), "AGC_COMPLETENESS_EDGES_ONLY": "1"}
UNCHECKED_BITS = '''// uncheckedBits asks gnark's decomposition hint for n bits and checks none of them (a Story 18.20 census mutant).
func uncheckedBits(a frontend.API, v frontend.Variable, n int) []frontend.Variable {
	out, err := a.Compiler().NewHint(stdbits.GetHints()[1], n, v)
	if err != nil {
		panic(err)
	}
	return out
}'''


def census_mutants(k, pkg):
    """The census mutants of one suite. k(test, name, file, *edits). Returns the environment of the mutants that need one (for install)."""
    two = pkg == "payment2"
    circuit, pfx = (CIRCUIT2, "payment.") if two else (CIRCUIT, "")
    # (a) a why tag removed: an assertion call without its tag
    k(CENSUS_TEST, "census: a why tag removed (the epoch's range check)", circuit, ("re", r"bits\(a, c\.Epoch, 32\)[ \t]*// why:range", "bits(a, c.Epoch, 32)"))
    # (b) a row of the table deleted: a tag without a row (the runner edits the scratch copy's testdata as it edits a source)
    start = f'      {{"file": "{circuit}", "anchor": "bits(a, c.Fee, 64)"'
    row = next((line for line in (HERE / CENSUS).read_text().splitlines(keepends=True) if line.startswith(start)), None)
    if row is None:
        sys.exit(f"{pkg}: {CENSUS} has no row of {circuit} for the fee's range check, which the census mutant deletes")
    k(CENSUS_TEST, "census: the fee's row deleted from the table", CENSUS, ("lit", row, ""))
    # (c) a third hint kind, honest for every witness (IsZero's inverse): only the hint census sees it
    key = f"pk := {pfx}HashPK(a, c.Sk)"
    k(HINT_CENSUS, "census: an InvZeroHint brought in (IsZero of the fee, a value nothing reads)", circuit, ("lit", key, f"a.IsZero(c.Fee)\n\t{key}"))
    # (d) a second decomposition of a value already in range, on the line that has its tag and its row: only the hint count moves
    k(HINT_CENSUS, "census: a second decomposition of the fee (one more nBits, the line's tag and row kept)", circuit,
      ("re", r"bits\(a, c\.Fee, 64\)", "bits(a, c.Fee, 64); bits(a, c.Fee, 64)"))
    # (e) the city's decomposition asked of the hint and never checked (no boolean, no recomposition): a dishonest answer at the width-16 site
    # is accepted. Every city of the circuit (one width-16 site, two in the two-input circuit), so the lie at each site, one at a time, finds it unchecked.
    imports = (('\t"github.com/consensys/gnark/frontend"\n)', '\t"github.com/consensys/gnark/frontend"\n\tstdbits "github.com/consensys/gnark/std/math/bits"\n)')
               if two else ('import "github.com/consensys/gnark/frontend"',
                            'import (\n\t"github.com/consensys/gnark/frontend"\n\tstdbits "github.com/consensys/gnark/std/math/bits"\n)'))
    edits = [("lit", *imports), ("lit", "// Define is the constraint system.", UNCHECKED_BITS + "\n\n// Define is the constraint system.")]
    for city in (("CityA", "CityB") if two else ("City",)):
        edits.append(("re", rf"bits\(a, c\.{city}, CityBits\)[ \t]*// why:city",
                       f"for _, b := range uncheckedBits(a, c.{city}, CityBits) {{\n\t\ta.Mul(b, b)\n\t}}\n\ta.Mul(c.{city}, c.{city})"))
    k(HINT_KINDS, "census: the city's bits asked of the hint and never checked", circuit, *edits)
    # (f) a caller of the test hook outside a _test.go file (it restores the honest hint at once, so every other test stays green)
    call = "payment.SubstituteRemainderHint(nil)()" if two else "SubstituteRemainderHint(remainderFn)()"
    k(NO_CALLER, "census: a production caller of SubstituteRemainderHint", f"{pkg}/compile.go",
      ("lit", "// Compile builds the constraint system", f"func init() {{ {call} }}\n\n// Compile builds the constraint system"))
    # (g) a wire pinned today, freed: slot 1's note hash bound by nothing (Pk1 and R1 private and free, Out1 public and free). The same edit
    # as 'out1 assertion removed', once per test that must notice it, since a mutant names one killer.
    out1 = f"a.AssertIsEqual({pfx}HashNote(a, c.Pk1, c.V1, c.R1, c.Epoch), c.Out1)"
    freed = ("lit", out1, out1.replace("a.AssertIsEqual(", "a.Mul(", 1))
    k(SWEEP, "census: slot 1's note bound by nothing (Pk1, R1 and Out1 free), for the single-wire sweep", circuit, freed)
    k(JOINT, "census: slot 1's note bound by nothing (Pk1, R1 and Out1 free), for the joint freedom search", circuit, freed)
    # (h) an over-constraint that refuses honest statements no vector case holds (ages 2,048 to 6,143: no case of cases.json or cases2.json
    # has one; the generator's edges age_4095, age_4096 and age_bit_11 do), on the tagged line itself, so the census stays green
    over = "census: an over-constraint, bit 11 of the age equal to bit 12 (refuses the honest ages 2,048 to 6,143)"
    k(COMPLETENESS, over, KLOOKUP, ("lit", "idx := bits(a, age, KTreeDepth) // why:k_age", "idx := bits(a, age, KTreeDepth); a.AssertIsEqual(idx[11], idx[12]) // why:k_age"))
    return {over: dict(COMPLETENESS_ENV)}


def build():
    m, k, attack, freed, install = runner("payment")

    def unmul(var, n):
        return ("lit", f"bits(a, c.{var}, {n})", f"a.Mul(c.{var}, c.{var})")

    # ---- the typed integers ----
    k(CASES + "epoch_above_u32", "range check on Epoch removed", CIRCUIT, unmul("Epoch", 32))
    m("range check on K removed", CIRCUIT, unmul("K", 128))
    k(CASES + "city_65536", "range check on City removed", CIRCUIT, unmul("City", "CityBits"))
    k(CASES + "city_65536", "city bound 2^17", CIRCUIT, ("lit", "bits(a, c.City, CityBits)", "bits(a, c.City, CityBits+1)"))
    m("city bound 2^15", CIRCUIT, ("lit", "bits(a, c.City, CityBits)", "bits(a, c.City, CityBits-1)"))
    k(CASES + "fee_wraps_modulo_p", "range check on Fee removed", CIRCUIT, unmul("Fee", 64))
    m("range check on Owed removed", CIRCUIT, unmul("Owed", 64))
    k(CASES + "amount_2_pow_64_consistent", "range check on Amount removed", CIRCUIT, unmul("Amount", 64))
    k(CASES + "v0_wraps_modulo_p", "range check on V0 removed", CIRCUIT, unmul("V0", 64))
    k(CASES + "v1_wraps_modulo_p", "range check on V1 removed", CIRCUIT, unmul("V1", 64))
    k(CASES + "stamp_wraps_modulo_p", "range check on Stamp removed", CIRCUIT, unmul("Stamp", 32))
    for name in ("Cipher0", "Tag0", "Cipher1", "Tag1"):
        k("TestStory1726aByteRange", f"range check on the {name} bytes removed", CIRCUIT, ("lit", f"bits(a, c.{name}[i], 8)", f"a.Mul(c.{name}[i], c.{name}[i])"))
    k("TestStory1726aRemainderIsEnforcedByTheCircuitNotTheHint", "range check on the remainder removed", SPEND, ("lit", "bits(a, rem[0], 64)", "a.Mul(rem[0], rem[0])"))
    k(OWED_PROBE, "k <= 2^64 removed", SPEND, ("lit", "bits(a, deficit, 65)", "a.Mul(deficit, deficit)"))
    m("k <= 2^65 (the bound weakened)", SPEND, ("lit", "bits(a, deficit, 65)", "bits(a, deficit, 66)"))

    # ---- the circuit's assertions, one at a time ----
    cons = "a.Add(c.V0, c.V1, c.Owed, c.Fee)"
    k(CASES + "value_created", "conservation removed", CIRCUIT, ("lit", "a.AssertIsEqual(c.Amount, " + cons + ")", "a.Mul(c.Amount, " + cons + ")"))
    for what, new in [("the fee", "a.Add(c.V0, c.V1, c.Owed)"), ("owed", "a.Add(c.V0, c.V1, c.Fee)"), ("slot 0's value", "a.Add(c.V1, c.Owed, c.Fee)"),
                      ("slot 1's value", "a.Add(c.V0, c.Owed, c.Fee)")]:
        m(f"conservation without {what}", CIRCUIT, ("lit", cons, new))
    for what, expr, public in [("out0", "HashNote(a, c.Pk0, c.V0, c.R0, c.Epoch)", "c.Out0"), ("out1", "HashNote(a, c.Pk1, c.V1, c.R1, c.Epoch)", "c.Out1"),
                               ("digest0", "HashCiphertext0(a, c.Cipher0[:], c.Tag0[:], c.TrailerHash)", "c.Ct0"), ("digest1", "HashCiphertext1(a, c.Cipher1[:], c.Tag1[:])", "c.Ct1")]:
        case = {"out0": "wrong_out0", "out1": "wrong_out1", "digest0": "digest0_plus_1", "digest1": "digest1_plus_1"}[what]
        k(CASES + case, f"{what} assertion removed", CIRCUIT, ("lit", f"a.AssertIsEqual({expr}, {public})", f"a.Mul({expr}, {public})"))
    # the old rule back: slot 1 bound to the spender's key
    m("slot 1 bound to the spender's key", CIRCUIT, ("lit", "HashNote(a, c.Pk1, c.V1, c.R1, c.Epoch)", "HashNote(a, a.Add(pk, a.Mul(c.Pk1, 0)), c.V1, c.R1, c.Epoch)"),
      ("lit", "pk := HashPK(a, c.Sk)", "pk := HashPK(a, c.Sk)\n\ta.Mul(c.Pk1, c.Pk1)", CIRCUIT))
    m("out0 stamped with the input's stamp", CIRCUIT, ("lit", "HashNote(a, c.Pk0, c.V0, c.R0, c.Epoch)", "HashNote(a, c.Pk0, c.V0, c.R0, c.Stamp)"))
    m("slot 1's digest over slot 0's bytes", CIRCUIT, ("lit", "HashCiphertext1(a, c.Cipher1[:], c.Tag1[:])", "HashCiphertext1(a, c.Cipher0[:], c.Tag0[:])"))

    # ---- the public inputs ----
    k(ORDER, "the public inputs in another order", CIRCUIT, ("lit", "\tNullifier frontend.Variable `gnark:\",public\"`\n\tOut0      frontend.Variable `gnark:\",public\"`\n",
                                                          "\tOut0      frontend.Variable `gnark:\",public\"`\n\tNullifier frontend.Variable `gnark:\",public\"`\n"))
    k(ORDER, "a public input made private", CIRCUIT, ("lit", "Fee       frontend.Variable `gnark:\",public\"`", "Fee       frontend.Variable"))

    # ---- the shared per-input function and the copies ----
    copied_mutants(m, k, {"tree": "note_outside_the_tree", "nullifier": "wrong_nullifier", "age": "age_one_below", "k_lookup": "k_of_another_age",
                          "owed": "overpaid_owed", "index": "index_aliasing_a_real_leaf_modulo_2_pow_40"})

    # ---- the permissive attacks: every honest case stays green, only the attack case dies ----
    freed_wire_mutants(lambda name, kind, *edits: attack({"free_r": FREE_R, "age": AGE_TEST, "k": AGE_TEST}[kind],
                                                         [{"free_r": FREE_R, "age": AGE_TEST, "k": AGE_TEST}[kind]], name, SPEND, *edits))
    attack(FREE_R, [FREE_R], "attack: the nullifier's r may be slot 0's (crossed r)", SPEND, *other_r_edits(),
           ("lit", "Epoch: c.Epoch, Owed: c.Owed,", "Epoch: c.Epoch, Owed: c.Owed, Other: c.R0,", CIRCUIT))

    # ---- Story 24.7c: one freed read per mutant, red in its own cases and nowhere else ----
    freed_site_mutants(lambda wire, at, *edits: freed(f"attack: {wire} free at {at}", SPEND, *edits))
    key = "pk := HashPK(a, c.Sk)"
    out0, out1 = "HashNote(a, c.Pk0, c.V0, c.R0, c.Epoch)", "HashNote(a, c.Pk1, c.V1, c.R1, c.Epoch)"
    equation = "a.AssertIsEqual(c.Amount, " + cons + ")"
    for wire, at, old, replaced in [
        ("sk", "key", key, "pk := HashPK(a, freed(a, c.Sk))"),
        ("pk", "commitment", key, "pk := freed(a, HashPK(a, c.Sk))"),
        ("amount", "conservation", equation, equation.replace("(c.Amount,", "(freed(a, c.Amount),")),
        ("owed", "conservation", equation, equation.replace("c.Owed", "freed(a, c.Owed)")),
        ("v0", "conservation", equation, equation.replace("c.V0", "freed(a, c.V0)")),
        ("v1", "conservation", equation, equation.replace("c.V1", "freed(a, c.V1)")),
        ("fee", "conservation", equation, equation.replace("c.Fee", "freed(a, c.Fee)")),
        ("epoch", "out0", out0, out0.replace("c.Epoch", "freed(a, c.Epoch)")),
        ("epoch", "out1", out1, out1.replace("c.Epoch", "freed(a, c.Epoch)")),
        ("v0", "out0", out0, out0.replace("c.V0", "freed(a, c.V0)")),
        ("v1", "out1", out1, out1.replace("c.V1", "freed(a, c.V1)")),
    ]:
        freed(f"attack: {wire} free at {at}", CIRCUIT, ("lit", HINT_INIT, HINT, SPEND), ("lit", old, replaced, CIRCUIT))

    # ---- Story 17.26: the k lookup gadget (klookup.go, klookup_hash.go), each killed by the test of the gadget. These nine were the removed
    # mutants.py suite's (Story 24.7a moved them here: the gadget is called by both circuits and its tests are this package's) ----
    root_test, entry_test = "TestStory1726RootFromTheTableThroughTheGadget", "TestStory1726LookupAcceptsOnlyTheTablesEntry"
    width_test, shape_test = "TestStory1726AgeWiderThan13BitsIsRefused", "TestStory1726OneDecompositionAndNoSecondIndex"
    k(entry_test, "k lookup removed (no equality with the root)", KLOOKUP,
      ("lit", "a.AssertIsEqual(kRootFrom(a, age, k, path), hexInt(kRootHex)) // why:k_root", "_ = kRootFrom(a, age, k, path)"))
    k(width_test, "k lookup: the age's 13-bit check removed", KLOOKUP, ("lit", "idx := bits(a, age, KTreeDepth)", "idx := a.ToBinary(age)"))
    k(width_test, "k lookup: the age's check weakened to 14 bits", KLOOKUP, ("lit", "idx := bits(a, age, KTreeDepth)", "idx := bits(a, age, KTreeDepth+1)"))
    # The path from a SECOND free index: the age is still bounded, and the sides come from a prover's value (here an honest hint, registered, so that only the
    # shape differs). No witness short of a Poseidon2 collision can show it (a leaf binds its age), so the shape test is what must go red.
    k(shape_test, "k lookup: the path taken from a second free index", KLOOKUP,
      ("lit", 'import "github.com/consensys/gnark/frontend"',
       'import (\n\t"math/big"\n\n\t"github.com/consensys/gnark/constraint/solver"\n\t"github.com/consensys/gnark/frontend"\n)\n\n'
       'func init() { solver.RegisterHint(freeIndexHint) }\n\nfunc freeIndexHint(_ *big.Int, in, out []*big.Int) error {\n\tout[0].Set(in[0])\n\treturn nil\n}'),
      ("lit", "idx := bits(a, age, KTreeDepth) // why:k_age  exactly 13 bits: the range check of the age AND the path",
       "bits(a, age, KTreeDepth)\n\tfree, err := a.Compiler().NewHint(freeIndexHint, 1, age)\n\tif err != nil {\n\t\tpanic(err)\n\t}\n\tidx := bits(a, free[0], KTreeDepth)"))
    k(root_test, "k lookup: the tree's node hash with TAG_NODE", "payment/klookup_hash.go", ("lit", "sponge(a, hexInt(tagKNodeHex), left, right)", "sponge(a, tagNode, left, right)"))
    k(root_test, "k lookup: the tree's leaf hash with TAG_NODE", "payment/klookup_hash.go", ("lit", "sponge(a, hexInt(tagKLeafHex), age, k)", "sponge(a, tagNode, age, k)"))
    k(root_test, "k lookup: the leaf does not bind the age", "payment/klookup_hash.go", ("lit", "sponge(a, hexInt(tagKLeafHex), age, k)", "sponge(a, hexInt(tagKLeafHex), 0, k)"))
    k(entry_test, "k lookup: the leaf does not bind k", "payment/klookup_hash.go", ("lit", "sponge(a, hexInt(tagKLeafHex), age, k)", "sponge(a, hexInt(tagKLeafHex), age, 0)"))
    k(entry_test, "k lookup: path bit convention inverted", KLOOKUP, ("lit", "a.Select(idx[i], path[i], cur)", "a.Select(idx[i], cur, path[i])"))

    # ---- Story 18.20 criterion 1b: the survivors' pairs ----
    k_unmul = ("lit", "bits(a, c.K, 128)", "a.Mul(c.K, c.K)", CIRCUIT)
    # K = p - 1 on a zero note: the lookup refuses it, the 128-bit check refuses it, the deficit 2^64 + 1 passes the 65-bit bound
    k(CASES + "k_is_p_minus_1_zero_note", k_pair_name("K"), CIRCUIT, k_unmul, LOOKUP_REMOVED)
    # a remainder of r + 1 makes owed a huge field element: the 64-bit check refuses it, and so does conservation (amount = v0 + v1 + owed + fee)
    k(OWED_PAIR_TEST, "pair: range check on Owed removed, with conservation removed", CIRCUIT, unmul("Owed", 64),
      ("lit", "a.AssertIsEqual(c.Amount, " + cons + ")", "a.Mul(c.Amount, " + cons + ")"))
    k(WIDE_PAIR_TEST, wide_pair_name("K"), SPEND, DEFICIT_66, k_unmul, LOOKUP_REMOVED)

    # ---- Story 18.20 T7: the census mutants (R3), each red in its new test by name ----
    env = census_mutants(k, "payment")

    k("TestStory1726aNoCommitments", RANGECHECK, CIRCUIT, *rangecheck_edits(CIRCUIT))
    m(NOOP, CIRCUIT, ("lit", "// Define is the constraint system.", "// Define is the constraint system. no-op"))

    # Story 18.20 criterion 1b: the survivors are settled by their pairs above; only the control survives unexplained by a kill
    install({
        NOOP: "changes nothing; it must survive",
    }, {RANGECHECK}, paired={
        "range check on K removed": (k_pair_name("K"), K_SURVIVOR),
        "range check on Owed removed": ("pair: range check on Owed removed, with conservation removed",
                                        "EQUIVALENT BY CONSERVATION in the one-input circuit, as in mutants.py: amount = v0 + v1 + owed + fee with every other term a u64 puts "
                                        "owed in (-2^128, 2^64], where the demurrage equation cannot wrap and forces it non-negative"),
        "k <= 2^65 (the bound weakened)": (wide_pair_name("K"), WIDE_SURVIVOR + ". " + WIDE_PAIR_WHY),
    }, env=env)


if __name__ == "__main__":
    build()
    if sys.argv[1:] == ["--check-table"]:
        check_table("payment")
    elif sys.argv[1:] == ["--check-census"]:
        check_census("payment")
    else:
        base.main()
