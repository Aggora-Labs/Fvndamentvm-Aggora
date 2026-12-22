#!/usr/bin/env python3
"""Story 18.21: re-check every record in this directory against the bars its test enforces, from the files alone (R2). Exit 1 on any shortfall."""
import glob, json, os, re, sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", "..", ".."))
bad = 0


def classes():
    """The generated differential's class names, read from its source (`CLASSES` in plonk-verifier/tests/story_18_21_support/mod.rs), so a class that never ran
    is seen even though a record's per_class holds only the classes that did."""
    src = open(os.path.join(ROOT, "plonk-verifier", "tests", "story_18_21_support", "mod.rs")).read()
    body = src[src.index("pub const CLASSES"):]
    body = body[body.index("[", body.index("=")) + 1:body.index("];")]
    names = re.findall(r'\("([a-z_0-9]+)",\s*(?:true|false)\)', body)
    assert len(names) == 12, f"read {len(names)} classes from CLASSES, want 12"
    return names


def fail(msg):
    global bad
    bad += 1
    print("SHORT:", msg)


for p in sorted(glob.glob(os.path.join(HERE, "differential-*.json"))):
    r = json.load(open(p))
    if r.get("unlisted_differences") != 0: fail(f"{p}: unlisted differences {r.get('unlisted_differences')}")
    if sum(r["per_class"].values()) != r["cases"]: fail(f"{p}: per-class counts do not sum to {r['cases']}")
    # slot_from_same_statement is exempt: it needs two honest proofs of ONE statement, which the committed corpora do not hold, so the generator counts it under
    # "unavailable" instead (the test's own exemption, story_18_21_generated.rs); every other class must have run at least once
    missing = [c for c in classes() if r["per_class"].get(c, 0) == 0 and c != "slot_from_same_statement"]
    if missing: fail(f"{p}: classes never run: {missing}")
    print(f"{os.path.basename(p)}: {r['cases']} cases in {r['seconds_run']} s, seed {r['seed']}")
for p in sorted(glob.glob(os.path.join(HERE, "forgeries-*.tsv"))):
    rows = [l.split("\t") for l in open(p) if l.strip() and not l.startswith("#") and not l.startswith("element\t")]  # the comment and the header row
    if len(rows) != 29 * 3: fail(f"{p}: {len(rows)} forgeries, want 87 (29 rows x 3 seeds)")
    for r in rows:
        want = "AlgebraicRelation" if r[1] == "R" else "OpeningCheck"
        if r[5].strip() != want: fail(f"{p}: {r[0]} {r[1]}-form refused by {r[5].strip()}, want {want}")
    print(f"{os.path.basename(p)}: {len(rows)} forgeries")
for p in sorted(glob.glob(os.path.join(HERE, "reference-*.json"))):
    r = json.load(open(p))
    if r["sample"] < 1000: fail(f"{p}: sample {r['sample']} < 1000")
    if sum(g["cases"] for g in r["groups"].values()) != r["cases"] or r["differences"] != 0: fail(f"{p}: counts or differences")
    print(f"{os.path.basename(p)}: {r['cases']} cases agree")
for p in sorted(glob.glob(os.path.join(HERE, "honest-*.json"))):
    r = json.load(open(p))
    if r["one_input"] < 2000 or r["two_input"] < 500 or r["one_input"] + r["two_input"] < 2500: fail(f"{p}: {r['one_input']} + {r['two_input']} honest proofs")
    if r["refused"] != 0 or any(r["identity_per_slot"].values()): fail(f"{p}: a refusal or an identity")
    print(f"{os.path.basename(p)}: {r['one_input']} + {r['two_input']} honest proofs, none refused")
for p in sorted(glob.glob(os.path.join(HERE, "cost-*.json"))):
    r = json.load(open(p))
    over = [c["case"] for c in r["cases"] if c["median_ms"] >= 10 or c["p99_ms"] >= 10]
    if over: fail(f"{p}: over the 10 ms budget: {over}")
    print(f"{os.path.basename(p)}: {len(r['cases'])} cases within the budget")
found = [p for pat in ("differential-*.json", "forgeries-*.tsv", "reference-*.json", "honest-*.json", "cost-*.json") for p in glob.glob(os.path.join(HERE, pat))]
if not found:
    fail(f"no records found in {HERE}: a recount of nothing is no evidence (R2); write them with AGC_WRITE_RECORDS=1 (see README.md)")
print("recount:", "OK" if not bad else f"{bad} shortfall(s)")
sys.exit(1 if bad else 0)
