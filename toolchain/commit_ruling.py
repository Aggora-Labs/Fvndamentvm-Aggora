#!/usr/bin/env python3
"""Story 17.5 (D-828, AGC-31): a commit that moves a consensus file names its ruling.

    python3 toolchain/commit_ruling.py --commit-msg FILE      # the commit-msg hook: staged files vs the message in FILE
    python3 toolchain/commit_ruling.py --range BASE..HEAD     # every non-merge commit in the range; non-zero naming each unnamed one
    python3 toolchain/commit_ruling.py --ci [--base SHA]      # the `rulings` job: since the last pass (or --base); with neither, the last 50 commits, REPORTED, never failed

The paths are `toolchain/consensus_paths.txt`. A ruling is `AIP-nnnn` (an improvement proposal), or `D-nnn` / `DW-nnn` (the pre-publication decision
record and ledger), word-bounded (`AD-5` is not one), anywhere in the message. Merge commits are not checked (the commits they bring were checked where made). Override: AGC_COMMIT_OVERRIDE='<reason>' (a blank reason is none),
printed and logged to `ci-local/commit-overrides.log`. Signed commits are a recorded candidate (epic-17-context.md), not required.
"""
import json, os, re, subprocess, sys
from datetime import datetime, timezone
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
PATHS_FILE = HERE / "consensus_paths.txt"
RULING = re.compile(r"\b(?:D|DW|AIP)-\d{1,4}\b")
FIRST_RUN_COMMITS = 50


def load_paths(text):
    """(includes, exemptions) from the text of consensus_paths.txt."""
    inc, exe = [], []
    for line in text.splitlines():
        line = line.split("#", 1)[0].strip()
        if not line: continue
        (exe if line.startswith("!") else inc).append(line.lstrip("!").strip())
    return inc, exe


def _hit(path, pre): return path == pre or (pre.endswith("/") and path.startswith(pre))


def triggering(files, includes, exemptions):
    """The files that fall under an include and no exemption."""
    return [f for f in files if any(_hit(f, p) for p in includes) and not any(_hit(f, p) for p in exemptions)]


SCISSORS = "# ------------------------ >8 ------------------------"


def strip_comments(msg):
    out = []
    for l in msg.splitlines():
        if l.startswith(SCISSORS): break               # `git commit -v`: everything after the scissors line is the diff, not the message
        if not l.startswith("#"): out.append(l)
    return "\n".join(out)


def names_ruling(msg): return bool(RULING.search(msg))


def judge(files, msg, includes, exemptions, root=ROOT, is_merge=False):
    """(ok, triggering files, why). Pure."""
    if is_merge: return True, [], "merge commit"
    hit = triggering(files, includes, exemptions)
    if not hit: return True, [], "no consensus path"
    msg = strip_comments(msg)
    if names_ruling(msg): return True, hit, "names a ruling"
    return False, hit, "no ruling named"


def git(*args, cwd=ROOT):
    return subprocess.run(["git", *args], cwd=cwd, capture_output=True, text=True)


def commits_in(rng, cwd=ROOT, limit=None):
    """[(sha, subject, message, files)] for every non-merge commit in `rng` (a rev-list argument; `rng` "" with `limit` = the last N)."""
    args = ["-c", "core.quotepath=off", "log", "--no-merges", "--no-renames", "--name-only", "--format=%x00%H%x01%B%x02"] + ([f"-{limit}"] if limit else []) + ([rng] if rng else [])
    p = git(*args, cwd=cwd)
    if p.returncode != 0: raise SystemExit("commit_ruling: git log failed: " + p.stderr.strip())
    out = []
    for chunk in p.stdout.split("\0")[1:]:
        sha, rest = chunk.split("\x01", 1); msg, files = rest.split("\x02", 1)
        out.append((sha, msg.strip().splitlines()[0] if msg.strip() else "", msg, [f for f in files.split("\n") if f]))
    return out


def check_range(rng, includes, exemptions, root=ROOT):
    """[(sha, subject, triggering files, why)] for each commit in `rng` that is refused."""
    bad = []
    for sha, subj, msg, files in commits_in(rng, cwd=root):
        ok, hit, why = judge(files, msg, includes, exemptions, root)
        if not ok: bad.append((sha, subj, hit, why))
    return bad


def say_bad(bad, label="UNNAMED"):
    for sha, subj, hit, why in bad:
        print(f"  {label} {sha[:10]} {subj!r}: {why}; paths: {', '.join(hit[:6])}" + (f" (+{len(hit) - 6} more)" if len(hit) > 6 else ""))


def log_override(reason, root=ROOT):
    try:
        log = Path(root) / "ci-local/commit-overrides.log"; log.parent.mkdir(parents=True, exist_ok=True)
        with open(log, "a") as f: f.write(f"{datetime.now(timezone.utc).strftime('%Y%m%dT%H%M%SZ')} {reason}\n")
    except OSError as e: print(f"commit ruling: could not write commit-overrides.log: {e}", file=sys.stderr)


def hook(msg_file, environ=os.environ, root=ROOT, err=sys.stderr):
    """The commit-msg hook. 0 allowed, 1 refused."""
    includes, exemptions = load_paths((Path(root) / "toolchain/consensus_paths.txt").read_text())
    is_merge = git("rev-parse", "-q", "--verify", "MERGE_HEAD", cwd=root).returncode == 0
    files = [f for f in git("-c", "core.quotepath=off", "diff", "--cached", "--name-only", "--no-renames", cwd=root).stdout.split("\n") if f]
    ok, hit, why = judge(files, Path(msg_file).read_text(), includes, exemptions, root, is_merge)
    if ok: return 0
    reason = " ".join((environ.get("AGC_COMMIT_OVERRIDE") or "").split())
    lines = ["commit ruling: this commit touches consensus paths and " + why + ":"] + ["  " + f for f in hit[:20]] + (["  ..."] if len(hit) > 20 else [])
    if reason:
        print("commit ruling: OVERRIDDEN (AGC_COMMIT_OVERRIDE): " + reason, file=err); print("\n".join(lines), file=err); log_override(reason, root); return 0
    print("\n".join(lines + ["name the ruling: add AIP-nnnn, D-nnn or DW-nnn to the message", "(an override needs a reason: AGC_COMMIT_OVERRIDE='<why>' git commit ...)"]), file=err)
    return 1


def ci(base, root=ROOT):
    includes, exemptions = load_paths((Path(root) / "toolchain/consensus_paths.txt").read_text())
    head = git("rev-parse", "HEAD", cwd=root).stdout.strip()
    if base and git("rev-parse", "-q", "--verify", base + "^{commit}", cwd=root).returncode != 0: base = ""     # a missing or all-zero `before` (a new branch)
    if not base:
        try: rec = json.loads((Path(root) / "ci-local/state.json").read_text()).get("rulings") or {}
        except Exception: rec = {}
        h = rec.get("head") if rec.get("dirty") is False else None
        if h and git("rev-parse", "-q", "--verify", h + "^{commit}", cwd=root).returncode == 0: base = h
    if base:
        bad = check_range(f"{base}..{head}", includes, exemptions, root)
        print(f"commit ruling: {base[:10]}..{head[:10]}: " + (f"{len(bad)} unnamed consensus commit(s)" if bad else "every consensus commit names a ruling"))
        say_bad(bad); return 1 if bad else 0
    bad = check_range_last(FIRST_RUN_COMMITS, includes, exemptions, root)
    print(f"commit ruling: first run, the last {FIRST_RUN_COMMITS} commits: {len(bad)} older unnamed consensus commit(s) REPORTED, not failed (history is not rewritten)")
    say_bad(bad, "OLD"); return 0


def check_range_last(n, includes, exemptions, root=ROOT):
    bad = []
    for sha, subj, msg, files in commits_in("", cwd=root, limit=n):
        ok, hit, why = judge(files, msg, includes, exemptions, root)
        if not ok: bad.append((sha, subj, hit, why))
    return bad


def main(argv=None):
    import argparse
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    g = ap.add_mutually_exclusive_group(required=True)
    g.add_argument("--commit-msg", metavar="FILE"); g.add_argument("--range", metavar="BASE..HEAD"); g.add_argument("--ci", action="store_true")
    ap.add_argument("--base", default="")
    a = ap.parse_args(argv)
    if a.commit_msg: return hook(a.commit_msg)
    if a.range:
        includes, exemptions = load_paths(PATHS_FILE.read_text())
        bad = check_range(a.range, includes, exemptions)
        if bad: print(f"commit ruling: {len(bad)} commit(s) in {a.range} touch consensus paths without naming a ruling:"); say_bad(bad); return 1
        print(f"commit ruling: {a.range}: every consensus commit names a ruling"); return 0
    return ci(a.base.strip())


if __name__ == "__main__":
    sys.exit(main())
