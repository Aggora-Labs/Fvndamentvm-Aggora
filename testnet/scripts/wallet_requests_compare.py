#!/usr/bin/env python3
"""Story 22.21 (D-836, AGC-17 report M-3 and R-2): the comparer of what two wallets ASK a node, read from the recording node's own file.

Pure: no network, no binary. The input is `lying_node_requests.jsonl` of a node built with `--features localnet-lying-node` (Story 21.13, docs/operations/private-testnet.md
7f): one JSON object a line with `seq`, `method`, `mono_us`, `wall_unix_ms`, `request_bytes`, `request_sha256`, `reply_bytes`, `code`. The request hash and size are of
the decoded request encoded again, so two requests with the same fields compare equal. The node keeps no sender, so the leg (`wallet_requests_leg.py`) runs one wallet at a
time and reads a node's lines by `seq` between runs.

What is compared (spec, Boundaries): for a command run by a wallet from a COPY of its file, the node's lines since the command began: `method`, `request_bytes`,
`request_sha256` and `mono_us`. The reply is not compared. `code` is kept (a refusal is a fact of the run).

PASS LINES (written before the first live run; `test_story_22_21.py` holds them as tests):
  P1  wallets A and B in ONE bucket, different keys, notes, cities and heights: the method sequences are equal; every SAME request is equal in `request_bytes` and
      `request_sha256`; every OWN request is equal in `request_bytes`.
  P2  the control: wallet A run again from the same copy (A') satisfies P1 against A. A comparer that cannot tell two runs of one wallet apart is noise-limited.
  P3  wallet C in another bucket (below A's): see `compare_other_bucket` for the operational reading of "equal from the first request that names a window both read".
  P4  under each of the seven lies of 7f armed on the node, P1 holds again between A and B.
TIME is MEASURED, never a pass line (`timing`): the node can read time, Story 22.10 decides what is done about it (DW-1358, L15). A control that separates voids the
command's timing figure.

Loopback is one operator's machine: this says what a node CAN read in the measured cases, never that a wallet hides anything. `[CANDIDATE]`; nothing clears I-9.
"""
from __future__ import annotations

import difflib
import json
import statistics
import sys
from pathlib import Path

#: The node records at most this many lines (`MAX_RECORDED_REQUESTS`, node/applications/agc_node/src/lying_node.rs); a file with this many is cut.
MAX_RECORDED_REQUESTS = 65_536

SAME, OWN, SIZE = "SAME", "OWN", "SIZE"

#: Every method the leg expects to see, with its class and the reason (a file:line by symbol; paths from the repository root).
#: SAME: the request must be byte for byte equal for two wallets in one bucket. OWN: the request carries the wallet's own payment, payment id or chosen city by design, so
#: the bytes may differ and the SIZE and the METHOD SEQUENCE must not. A method the node records and this table does not list FAILS the report by name (`unlisted method`).
#: Not listed on purpose: GetAgcFoundation, GetAgcCityKey, GetAgcRange, GetViewTags, SubmitAgcItem, GetAgcChainHealth: no wallet command calls them (grep of
#: wallet/src/grpc.rs: the wallet's constants are SUBMIT, STATUS, CITY_PAGES, TERM, PUBLIC_NOTES, ENCRYPTED_OUTPUTS, CIPHERTEXTS, HEADER_RANGE, and since Story 21.31
#: FOUNDER_CHECKPOINT); if one appears it is a finding.
REQUEST_CLASSES: dict[str, tuple[str, str]] = {
    "GetAgcPublicNotes": (SAME, "wallet/src/grpc.rs GrpcChainSource::load and tip: a window aligned by window_start (Story 22.9) or the tip read (0, 0); a function of the chain, the tip and the bucket"),
    "GetAgcEncryptedOutputs": (SAME, "wallet/src/grpc.rs GrpcChainSource::load_encrypted: the pass-1 window aligned by window_start, with a cursor that depends on the chain only"),
    "GetAgcCiphertexts": (SAME, "wallet/src/grpc.rs fetch_whole_block: EVERY encrypted output of a block that has one, in chunks (Story 16.9), so the positions are a function of the block"),
    "GetAgcHeaderRange": (SAME, "wallet/src/grpc.rs GrpcChainSource::block_header and wallet/src/chain.rs tip_age_line: an aligned window, or the tip's own header"),
    "GetAgcCityCounters": (SAME, "wallet/src/grpc.rs read_every_city: the paged read of every city (Story 16.9); the wallet's commands do not call it today (every_city_counter has no caller in main.rs or route.rs), so it is listed and not expected"),
    "GetAgcFounderCheckpoint": (SAME, "wallet/src/route.rs scan_node_founder (scan and rescan ask once, before the tip read) and wallet/src/main.rs scan_cmd (the second node, once): an EMPTY request, the same for every wallet (Story 21.31, D-915 Q4)"),
    "GetAgcTerm": (SAME, "wallet/src/main.rs fetch_term and wallet/src/grpc.rs term(None): the question names no city (Story 21.5)"),
    "GetAgcPaymentStatus": (OWN, "wallet/src/route.rs offer and wallet/src/status.rs: carries the payment's nullifier and bytes"),
    "SubmitAgcPayment": (OWN, "wallet/src/route.rs offer: carries the payment's bytes"),
    "GetAgcCityCounter": (OWN, "names a city by design; the wallet never calls it (tests/queries.rs greps its source for it); if it appears it is a finding"),
}

#: What each command is expected to ask, in order, as far as reading the code gives (T1; the pattern, since a scan's windows depend on the chain). Written BEFORE the first
#: live run; the record shows it against what was seen. "(windows)" is the scan's pattern: the tip read, then for each block range the public-note window, the pass-1
#: window and the whole-block ciphertext read, with a header window while the scan follows parents.
SCAN_PATTERN = "GetAgcPublicNotes(tip 0,0), then per window: GetAgcPublicNotes, GetAgcEncryptedOutputs, GetAgcCiphertexts (blocks with encrypted outputs), GetAgcHeaderRange"
EXPECTED_BY_COMMAND: dict[str, str] = {
    "scan": "GetAgcFounderCheckpoint (empty, Story 21.31), then " + SCAN_PATTERN + " (wallet/src/main.rs scan_cmd, route.rs scan_node_founder)",
    "scan --second-node": "the first node: as scan; the second node: the same pattern on its own record (main.rs scan_cmd scans a COPY of the file against it, with no founder checkpoint read), then GetAgcFounderCheckpoint once, empty (Story 21.31)",
    "rescan": "GetAgcFounderCheckpoint (empty, Story 21.31), then " + SCAN_PATTERN + ", from the start of the bucket that holds the resume height (rescan_cmd, store.rescan(0)); a rescan from 0 is the whole chain",
    "rescan --from H": "GetAgcFounderCheckpoint (empty, Story 21.31), then " + SCAN_PATTERN + ", from the bucket that holds H",
    "status": "GetAgcPublicNotes(0,0) and GetAgcHeaderRange(tip, tip+1) (chain.rs tip_age_line), then at most ONE GetAgcPaymentStatus for a payment the scan cannot decide (Story 22.11)",
    "status --second-node": "as status on the first node; the second node is asked the tip read and the tip's header only, never a payment (Story 22.11)",
    "city show --node": "GetAgcTerm once (main.rs city_cmd, say_default_city, fetch_term); no scan",
    "city set --node": "GetAgcTerm once (main.rs city_cmd 'set' arm, say_default_city); no scan",
    "send": "GetAgcTerm (fetch_term), then a scan as `scan` WITHOUT its GetAgcFounderCheckpoint (route.rs scan_node_with asks no route, Story 21.31), then GetAgcPaymentStatus, then SubmitAgcPayment (main.rs send, route.rs send_through_node, offer)",
    "sweep": "GetAgcTerm (fetch_term), then a scan as `scan` WITHOUT its GetAgcFounderCheckpoint; a wallet with no award note stops there (route.rs sweep_through_node_checked_removing: plan_sweep_with fails) and sends no status or submit",
}

def opening_length(run: list) -> int:
    """How many requests open every scan of `run` the same way, whatever the wallet's height: the founder checkpoint read (Story 21.31, `scan` and `rescan`
    only), then the tip read."""
    return 2 if run and run[0].get("method") == "GetAgcFounderCheckpoint" else 1


#: The methods that a scan makes (reads of the chain): the only ones a cover read of another bucket may add (P3).
READ_METHODS = ("GetAgcPublicNotes", "GetAgcEncryptedOutputs", "GetAgcCiphertexts", "GetAgcHeaderRange")


class RecordError(Exception):
    """A record file that cannot be read as the node writes it."""


class Record(list):
    """The lines of a record at and after `since_seq`, in file order. `total` is the number of lines in the file; `truncated` says the file holds the node's cap."""

    total: int = 0
    truncated: bool = False
    partial_tail: bool = False


def read_record(path: str | Path, since_seq: int = 0) -> Record:
    """Reads `lying_node_requests.jsonl`. Refuses a file whose `seq` is not 0, 1, 2, ... in file order (a gap or a step back). A file with `MAX_RECORDED_REQUESTS` lines is
    `truncated`: later requests were served and not recorded, so a comparison over it is incomplete and the caller must say so. A last line with no newline is a request being
    written; it is left out (`partial_tail`). Returns the lines with `seq >= since_seq`."""
    text = Path(path).read_text()
    lines = text.split("\n")
    partial = lines[-1] != ""
    lines = lines[:-1]      # the empty text after the last newline, or the line still being written
    out = Record()
    out.partial_tail = partial
    expect = 0
    for n, raw in enumerate(lines):
        if not raw.strip():
            raise RecordError(f"{path}: line {n + 1} is empty")
        try:
            row = json.loads(raw)
        except ValueError as e:
            raise RecordError(f"{path}: line {n + 1} is not JSON: {e}") from e
        for key in ("seq", "method", "mono_us", "request_bytes", "request_sha256"):
            if key not in row:
                raise RecordError(f"{path}: line {n + 1} has no {key!r}")
        if row["seq"] != expect:
            raise RecordError(f"{path}: line {n + 1} has seq {row['seq']}, expected {expect} (a gap or a step back)")
        expect += 1
        if row["seq"] >= since_seq:
            out.append(row)
    if since_seq > expect:
        raise RecordError(f"{path}: the record holds {expect} lines but the mark is {since_seq}: the node was restarted or the file replaced between the mark and the read")
    out.total = expect
    out.truncated = expect >= MAX_RECORDED_REQUESTS
    return out


def signature(row: dict, classes: dict = REQUEST_CLASSES) -> tuple:
    """What two requests are compared by: the method and, for a SAME request, its size and hash; for an OWN request, its size alone."""
    cls = classes.get(row["method"], (None, ""))[0]
    if cls == SAME:
        return (row["method"], row["request_bytes"], row["request_sha256"])
    return (row["method"], row["request_bytes"], None)


def unlisted(rows: list[dict], classes: dict = REQUEST_CLASSES) -> list[str]:
    return sorted({r["method"] for r in rows if r["method"] not in classes})


def compare(a: list[dict], b: list[dict], classes: dict = REQUEST_CLASSES) -> dict:
    """P1 between two runs. `problems` is empty when it holds. Every problem names its index and method."""
    problems: list[str] = []
    for name in unlisted(a + b, classes):
        problems.append(f"unlisted method {name}")
    if not a or not b:
        problems.append(f"empty run: {len(a)} requests against {len(b)}, so nothing was compared (the wallet may have failed before it reached the node)")
    n = min(len(a), len(b))
    first_seq_difference = None
    for i in range(n):
        ra, rb = a[i], b[i]
        if ra["method"] != rb["method"]:
            problems.append(f"method sequence differs at index {i}: {ra['method']} against {rb['method']}")
            first_seq_difference = first_seq_difference if first_seq_difference is not None else i
            break      # past the first different method the indices no longer pair the same request
        cls = classes.get(ra["method"], (None, ""))[0]
        if cls == SAME and (ra["request_bytes"] != rb["request_bytes"] or ra["request_sha256"] != rb["request_sha256"]):
            problems.append(
                f"SAME request differs at index {i} ({ra['method']}): {ra['request_bytes']} B {ra['request_sha256'][:16]} against {rb['request_bytes']} B {rb['request_sha256'][:16]}")
        elif cls == OWN and ra["request_bytes"] != rb["request_bytes"]:
            problems.append(f"OWN request differs in SIZE at index {i} ({ra['method']}): {ra['request_bytes']} B against {rb['request_bytes']} B")
    if len(a) != len(b) and first_seq_difference is None:
        problems.append(f"method sequence differs in length: {len(a)} requests against {len(b)} (the longer run goes on with {(a if len(a) > len(b) else b)[n]['method']} at index {n})")
    return {"ok": not problems, "problems": problems, "requests": [len(a), len(b)]}


def compare_other_bucket(a: list[dict], c: list[dict], classes: dict = REQUEST_CLASSES) -> dict:
    """P3: wallet C stopped in ANOTHER bucket (below A's), so its scan reads the cover and the windows of the buckets between. The stated residual of Story 22.9 is that the
    requests of wallets in different buckets differ by those windows. The operational reading of "the requests are equal to A's from the first request that names a window both
    read, and the differences before it are exactly the windows' starts of C's bucket" (the node's record has no window numbers, only hashes, so it is stated on the sequences):

      * the runs are aligned as sequences (difflib, on the (method, size, hash) signatures of `signature`);
      * until the first equal block, requests may differ: `replace` (C's first windows start elsewhere);
      * after the first equal block, a `replace` is a FAILURE (a request that differs after both runs read a common window);
      * every request of A must also be made by C, in the same order: a `delete` (a request A makes and C does not) is a FAILURE, except in the lead zone before the first equal
        block, where it is a window start;
      * a request C makes and A does not (`insert`) must be a read request (`READ_METHODS`): an extra OWN or other request is a FAILURE.

    `first_difference` is the index in A of the first request that is not equal (or None)."""
    problems: list[str] = []
    for name in unlisted(a + c, classes):
        problems.append(f"unlisted method {name}")
    sa, sc = [signature(r, classes) for r in a], [signature(r, classes) for r in c]
    ops = difflib.SequenceMatcher(None, sa, sc, autojunk=False).get_opcodes()
    seen_equal = False
    any_equal = False
    first_diff = None
    extra = 0
    if not a or not c:
        problems.append("empty run: a run with no request proves nothing")
    for tag, i1, i2, j1, j2 in ops:
        if tag == "equal":
            any_equal = True
            # Every scan opens with the same tip read (GetAgcPublicNotes(0,0)), whatever the wallet's height, and since Story 21.31 a `scan` or `rescan` asks
            # GetAgcFounderCheckpoint (an empty request) before it: that equal opening at the very start is not a common window, so it does not end the lead zone.
            if not (i1 == 0 and i2 - i1 == opening_length(a) and len(sa) > i2 - i1):
                seen_equal = True
            continue
        if first_diff is None:
            first_diff = i1
        if not seen_equal:
            # The lead zone: C's first windows start elsewhere. Extra requests of C in it must still be reads.
            for j in range(j1, j2):
                if c[j]["method"] not in READ_METHODS:
                    problems.append(f"C's extra request before the first common window is not a read: {c[j]['method']} at its index {j}")
            extra += (j2 - j1)
            continue
        if tag == "replace":
            problems.append(f"differs after the first common window: A index {i1}..{i2} ({a[i1]['method']}) against C index {j1}..{j2} ({c[j1]['method']})")
        elif tag == "delete":
            problems.append(f"a request A makes and C does not, after the first common window: A index {i1} ({a[i1]['method']})")
        elif tag == "insert":
            extra += (j2 - j1)
            for j in range(j1, j2):
                if c[j]["method"] not in READ_METHODS:
                    problems.append(f"C's extra request is not a read: {c[j]['method']} at its index {j}")
    if not any_equal and (sa or sc):
        problems.append("the runs share no request at all")
    return {"ok": not problems, "problems": problems, "requests": [len(a), len(c)], "first_difference": first_diff, "extra_requests_of_c": extra}


# ---- time ---------------------------------------------------------------------------------------------------------------

def gaps(run: list[dict]) -> list[int]:
    """`gap_i = mono_us[i] - mono_us[i-1]` for i >= 1: the time before request i since request i-1 arrived."""
    return [run[i]["mono_us"] - run[i - 1]["mono_us"] for i in range(1, len(run))]


def _ranges(runs: list[list[dict]], n: int) -> list[tuple[int, int]]:
    g = [gaps(r) for r in runs]
    return [(min(x[i] for x in g), max(x[i] for x in g)) for i in range(n)]


def _overlap(p: tuple[int, int], q: tuple[int, int]) -> bool:
    return p[0] <= q[1] and q[0] <= p[1]


def separates(runs_a: list[list[dict]], runs_b: list[list[dict]], runs_ctrl: list[list[dict]]) -> dict:
    """At gap index `i` the timing SEPARATES A from B when the [min, max] ranges of `gap_i` over the runs of A and of B do not overlap AND the control's range (A against A')
    overlaps A's there. Where the control does not overlap A's, the index is `control_separates`: the node's clock is too noisy there to say anything, and it is not counted."""
    n = min(len(r) for r in runs_a + runs_b + runs_ctrl) - 1
    n = max(n, 0)
    ra, rb, rc = _ranges(runs_a, n), _ranges(runs_b, n), _ranges(runs_ctrl, n)
    sep, ctrl = [], []
    for i in range(n):
        if not _overlap(ra[i], rc[i]):
            ctrl.append(i)
        elif not _overlap(ra[i], rb[i]):
            sep.append(i)
    return {"indices": n, "separating": sep, "control_separates": ctrl}


def elapsed(run: list[dict]) -> int:
    return run[-1]["mono_us"] - run[0]["mono_us"] if run else 0


def timing(runs_a: list[list[dict]], runs_b: list[list[dict]], runs_ctrl: list[list[dict]]) -> dict:
    """The record's timing figures for one command: the number of gap indices, the number that separate, the ratio of the mean elapsed times of A to B, and whether the
    command's figure is VOID (a control that separates anywhere voids it, P2 for time). Length mismatches between runs are said and the shortest run decides `indices`."""
    s = separates(runs_a, runs_b, runs_ctrl)
    mean = lambda runs: statistics.fmean(elapsed(r) for r in runs) if runs else 0.0
    ea, eb = mean(runs_a), mean(runs_b)
    lengths = sorted({len(r) for r in runs_a + runs_b + runs_ctrl})
    return {
        "indices": s["indices"],
        "separating_count": len(s["separating"]),
        "separating": s["separating"],
        "control_separates": s["control_separates"],
        "void": bool(s["control_separates"]),
        "elapsed_ratio_a_to_b": (ea / eb) if eb else None,
        "run_lengths": lengths,
        "figure": None if s["control_separates"] else f"{len(s['separating'])} of {s['indices']} gap indices separate A from B",
    }


# ---- one command, all its runs --------------------------------------------------------------------------------------------

def analyze(runs: dict[str, list[list[dict]]], classes: dict = REQUEST_CLASSES) -> dict:
    """`runs`: {"A": [run, ...], "B": [...], "Aprime": [...], "C": [run]} for ONE command (a run is the node's lines of that command's run). P1: every A run against every B run.
    P2: every A run against every A' run. P3: the first A run against the first C run, when C was run. Timing: A, B and A'."""
    out: dict = {"p1": {"ok": True, "problems": []}, "p2": {"ok": True, "problems": []}, "p3": None}
    if not runs.get("A") or not runs.get("B"):
        out["p1"] = {"ok": False, "problems": ["no runs of A or of B for this command: P1 compares nothing"]}
    for i, ra in enumerate(runs["A"]):
        for j, rb in enumerate(runs["B"]):
            r = compare(ra, rb, classes)
            if not r["ok"]:
                out["p1"]["ok"] = False
                out["p1"]["problems"] += [f"A run {i} against B run {j}: {p}" for p in r["problems"]]
        for j, rp in enumerate(runs.get("Aprime", [])):
            r = compare(ra, rp, classes)
            if not r["ok"]:
                out["p2"]["ok"] = False
                out["p2"]["problems"] += [f"A run {i} against A' run {j}: {p}" for p in r["problems"]]
    if runs.get("C") and runs["A"]:
        out["p3"] = compare_other_bucket(runs["A"][0], runs["C"][0], classes)
    if runs.get("Aprime") and len(runs["A"]) > 0 and len(runs["B"]) > 0:
        out["timing"] = timing(runs["A"], runs["B"], runs["Aprime"])
    # A noise-limited comparer: if the control fails, P1's verdict says little (spec P2).
    out["comparer_noise_limited"] = not out["p2"]["ok"]
    out["methods"] = sorted({r["method"] for rs in runs.values() for run in rs for r in run})
    out["unlisted"] = unlisted([r for rs in runs.values() for run in rs for r in run], classes)
    return out


def render_classes(classes: dict = REQUEST_CLASSES) -> str:
    rows = ["| method | class | why (file by symbol) |", "|---|---|---|"]
    rows += [f"| {m} | {c} | {why} |" for m, (c, why) in classes.items()]
    return "\n".join(rows)


def render_expected(expected: dict = EXPECTED_BY_COMMAND) -> str:
    rows = ["| command | the methods it is expected to make, in order (by reading, before the first run) |", "|---|---|"]
    rows += [f"| `{c}` | {e} |" for c, e in expected.items()]
    return "\n".join(rows)


def main(argv: list[str]) -> int:
    if argv[1:2] == ["--classes"]:
        print(render_classes())
        print()
        print(render_expected())
        return 0
    if len(argv) == 3:
        a, b = read_record(argv[1]), read_record(argv[2])
        r = compare(list(a), list(b))
        print(json.dumps(r, indent=1))
        return 0 if r["ok"] else 1
    print("usage: wallet_requests_compare.py --classes | RECORD_A.jsonl RECORD_B.jsonl", file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv))
