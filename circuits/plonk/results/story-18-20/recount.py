#!/usr/bin/env python3
"""Story 18.20 criterion 9 (D-831): recompute every figure of testnet/results/story-18-20/ from the files the runs wrote. `[CANDIDATE]`;
nothing here clears I-9.

    python3 circuits/plonk/results/story-18-20/recount.py                       # recount every record; exit 1 on any disagreement, 2 if any is owed
    python3 circuits/plonk/results/story-18-20/recount.py --collect-cheat DIR   # copy the cheating prover's table and run record from DIR
                                                                                #   (the AGC_CHEAT_DIR that results/cheating-prover.sh printed)

Nothing in the records directory is typed by hand: each file is written by the command its README names, and a file still holding its
template (`"template": true`, or a TSV with no row) is reported as OWED, not as a pass. A count a criterion fixes is read back from the
record and held to the criterion's own constant here (R2), so a record that was edited to a smaller requirement still fails.
"""
import json
import pathlib
import shutil
import sys

HERE = pathlib.Path(__file__).resolve().parent
ROOT = HERE.parents[3]
RECORDS = ROOT / "testnet" / "results" / "story-18-20"
CHEAT_TABLE = ROOT / "circuits" / "plonk" / "testdata" / "cheat_expect.json"

# The criteria's own counts (the spec's criterion 5 and T9, T10; criterion 1's 29 and 36 tagged lines). Never lowered (R4).
COMPLETENESS_MIN = {"one": 100_000, "two": 100_000}
HONEST_MIN = {"one": 2_000, "two": 500}
WALLET_MIN = {"one": 200, "two": 50}
SITES = {"one": 29, "two": 36}
EDGES = {"one": 90, "two": 175}   # circuits/plonk/vectors/src/gen.rs EDGES_ONE, EDGES_TWO
KEY_REFUSALS = {"AlgebraicRelation", "OpeningCheck"}

problems, owed, held = [], [], []


def load_json(name):
    path = RECORDS / name
    if not path.exists():
        owed.append(f"{name}: missing (the run that writes it is owed)")
        return None
    try:
        rec = json.loads(path.read_text())
    except (OSError, ValueError) as e:
        problems.append(f"{name}: not readable JSON ({e})")
        return None
    if not isinstance(rec, dict):
        problems.append(f"{name}: not a JSON object")
        return None
    if rec.get("template"):
        owed.append(f"{name}: template only (written by: {rec.get('written_by', 'see README.md')})")
        return None
    return rec


def need(cond, msg):
    (held if cond else problems).append(msg)


def completeness(c):
    r = load_json(f"completeness-{c}.json")
    if r is None:
        return
    n = f"completeness-{c}.json"
    need(r["count"] == r["edges"] + r["random"], f"{n}: count {r['count']} = edges {r['edges']} + random {r['random']}")
    need(r["solved"] + r["refused"] == r["count"], f"{n}: solved {r['solved']} + refused {r['refused']} = count {r['count']}")
    need(r["refused"] == 0 and not r.get("refused_names"), f"{n}: no honest statement refused (refused {r['refused']})")
    need(r["required"] >= COMPLETENESS_MIN[c], f"{n}: the record's requirement {r['required']} is the criterion's {COMPLETENESS_MIN[c]} or more")
    need(r["solved"] >= COMPLETENESS_MIN[c], f"{n}: solved {r['solved']} >= {COMPLETENESS_MIN[c]} (R2)")
    need(r["edges"] == EDGES[c], f"{n}: every edge statement of the generator came first ({r['edges']}, gen.rs lists {EDGES[c]})")
    need(bool(r.get("commit")) and bool(r.get("machine")), f"{n}: names its commit and machine")


def honest(c):
    r = load_json(f"honest-{c}.json")
    if r is None:
        return
    n = f"honest-{c}.json"
    need(r["count"] >= HONEST_MIN[c], f"{n}: count {r['count']} >= {HONEST_MIN[c]} (R2)")
    need(r["proved"] == r["count"], f"{n}: proved {r['proved']} = count {r['count']}")
    need(r["accepted_rust"] == r["count"], f"{n}: the Rust verifier accepted {r['accepted_rust']} of {r['count']}")
    need(r["accepted_gnark"] == r["count"], f"{n}: gnark's Verify accepted {r['accepted_gnark']} of {r['count']}")
    need(r["accepted"] == r["count"], f"{n}: accepted {r['accepted']} = count {r['count']}")
    tsv = pathlib.Path(r["honest_tsv"]) if r.get("honest_tsv") else None
    if tsv and tsv.exists():
        lines = [l for l in tsv.read_text().splitlines() if l and not l.startswith("#")]
        need(len(lines) == r["accepted"], f"{n}: {tsv} holds {len(lines)} proofs, the record says {r['accepted']}")
        need(all(len(l.split("\t")) == 3 and len(l.split("\t")[1]) == 1024 for l in lines), f"{n}: every line of {tsv} is name, 512 B proof, words")
    else:
        owed.append(f"{n}: the honest corpus {tsv} is not on this machine (never committed); its line count was not recounted")


def wallet(c):
    r = load_json(f"wallet-{c}.json")
    if r is None:
        return
    n = f"wallet-{c}.json"
    need(r["count"] >= WALLET_MIN[c], f"{n}: count {r['count']} >= {WALLET_MIN[c]} (R2)")
    need(r["accepted"] >= WALLET_MIN[c], f"{n}: accepted {r['accepted']} >= {WALLET_MIN[c]} (R2)")
    need(len(r.get("fee_at_floor", [])) == 2, f"{n}: one fee-at-floor payment of each trailer flag ({len(r.get('fee_at_floor', []))})")


def assertions(c):
    name = f"assertions-{c}.tsv"
    path = RECORDS / name
    if not path.exists():
        owed.append(f"{name}: missing (written by mutants{'' if c == 'one' else '2'}_v2.py --check-census)")
        return
    text = path.read_text().splitlines()
    # The writer (mutants_v2.py census) puts a column header under its `# written by` line; it is not a site (owed run, 2026-12-10).
    rows = [l for l in text if l and not l.startswith("#") and not l.startswith("file\tline\t")]
    if not rows:
        owed.append(f"{name}: template only (written by mutants{'' if c == 'one' else '2'}_v2.py --check-census)")
        return
    need(len(rows) == SITES[c], f"{name}: {len(rows)} sites, criterion 1 counts {SITES[c]}")
    head = [l for l in text if l.startswith("# written by")]
    need(bool(head) and head[0].rstrip().endswith(f"{len(rows)} sites"), f"{name}: its header's count equals its rows")
    short = [r for r in rows if len(r.split("\t")) < 6]
    if short:
        problems.append(f"{name}: {len(short)} rows have fewer than 6 columns (first: {short[0]!r})")
        return
    need(all(r.split("\t")[3] for r in rows), f"{name}: every site names its removal mutant")
    # A site with neither is allowed only where the census table lists it as the suite's survivor "not separable by any witness" (criterion 1, C1-c): the
    # writer keeps that reason in testdata/assertions.json, not in the TSV (owed run, 2026-12-10).
    table = json.loads((ROOT / "circuits" / "plonk" / "testdata" / "assertions.json").read_text())[c]["rows"]
    not_separable = {(t["file"], t["tag"]) for t in table if t.get("not_separable")}
    need(all(r.split("\t")[4] or r.split("\t")[5] or (r.split("\t")[0], r.split("\t")[2]) in not_separable for r in rows), f"{name}: every site names a case or a test, or is the census's not-separable survivor")


def forced():
    name = "forced-proofs.tsv"
    path = RECORDS / name
    rows = [l.split("\t") for l in path.read_text().splitlines()[1:] if l] if path.exists() else []
    short = [r for r in rows if len(r) < 5]
    if short:
        problems.append(f"{name}: {len(short)} rows have fewer than 5 columns (first: {short[0]!r})")
        return
    if not rows:
        owed.append(f"{name}: {'template only' if path.exists() else 'missing'} (results/cheating-prover.sh, then recount.py --collect-cheat DIR)")
        return
    table = json.loads(CHEAT_TABLE.read_text())["rows"]
    want = {(r["circuit"], r["case"]): r["expect"] for r in table}
    got = {(r[0], r[3]): r[4] for r in rows}
    need(len(rows) == len(table), f"{name}: {len(rows)} rows, cheat_expect.json has {len(table)}")
    need(got == want, f"{name}: every gnark verdict is the table's ({sum(got.get(k) != v for k, v in want.items())} differ)")
    forced_ok = [k for k, v in got.items() if v == "accept" and want.get(k) != "accept"]
    need(not forced_ok, f"{name}: no forced proof verified ({len(forced_ok)} did: a FINDING, R6)")
    # R1: the Rust refusal names are fixed by the recording run; a null is owed, any other name disagrees
    nulls = [f"{r['circuit']}/{r['case']}" for r in table if r["tag"] != "control" and r.get("rust") is None]
    if nulls:
        owed.append(f"cheat_expect.json: {len(nulls)} forced rows have no Rust refusal name yet (AGC_CHEAT_RECORD=1 cargo test --test story_18_20_cheating)")
    bad = [f"{r['circuit']}/{r['case']}={r['rust']}" for r in table if r["tag"] != "control" and r.get("rust") is not None and r["rust"] not in KEY_REFUSALS]
    need(not bad, f"cheat_expect.json: every recorded Rust refusal is one of {sorted(KEY_REFUSALS)} ({bad[:3]})")
    ctl = [r for r in table if r["tag"] == "control" and r.get("rust") != "Ok"]
    need(not ctl, f"cheat_expect.json: every control's rust is Ok ({len(ctl)} is not)")


def collect_cheat(src):
    src = pathlib.Path(src)
    for f, to in (("forced-proofs.tsv", "forced-proofs.tsv"), ("run.txt", "forced-proofs-run.txt")):
        if not (src / f).exists():
            sys.exit(f"recount.py: {src / f} is missing: run circuits/plonk/results/cheating-prover.sh first")
        shutil.copyfile(src / f, RECORDS / to)
        print(f"copied {src / f} -> {RECORDS / to}")


def guarded(name, check, *args):
    """A malformed record (a missing field, a short TSV row, a wrong type) DISAGREES, naming its file; never a traceback."""
    try:
        check(*args)
    except (KeyError, IndexError, TypeError, ValueError, AttributeError) as e:
        problems.append(f"{name}: malformed ({type(e).__name__}: {e})")


def main():
    if sys.argv[1:2] == ["--collect-cheat"] and len(sys.argv) == 3:
        collect_cheat(sys.argv[2])
    elif sys.argv[1:]:
        sys.exit(__doc__)
    for c in ("one", "two"):
        guarded(f"completeness-{c}.json", completeness, c)
        guarded(f"honest-{c}.json", honest, c)
        guarded(f"wallet-{c}.json", wallet, c)
        guarded(f"assertions-{c}.tsv", assertions, c)
    guarded("forced-proofs.tsv", forced)
    for h in held:
        print("held:", h)
    for o in owed:
        print("OWED:", o)
    for p in problems:
        print("DISAGREES:", p)
    print(f"recount: {len(held)} figures held, {len(problems)} disagree, {len(owed)} owed")
    # exit 1 on a disagreement, 2 when nothing disagrees but a record is still owed (a template, a missing file): never 0 until every run happened
    sys.exit(1 if problems else 2 if owed else 0)


if __name__ == "__main__":
    main()
