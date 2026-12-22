#!/usr/bin/env python3
"""Story 16.23 (N-9, category 19): every third-party action in `.github/workflows/*.yml` is pinned by a full commit hash.

    python3 toolchain/check_ci_pins.py              check the workflows (exit 1 on any `uses:` that is not `owner/repo@<40 hex> # <tag>`)
    python3 toolchain/check_ci_pins.py --self-test  mutate a temp copy of ci.yml (a tag, a branch, a 39-hex ref, an upper-case hash, a missing
                                                    tag comment, a bare `docker://` tag) and require the check to FAIL on each, then to pass the original

A tag is a movable pointer: whoever controls the action's repository can re-point `v4` at other code, and that code runs with the job's secrets.
A 40-hex commit cannot be re-pointed. The tag stays as a COMMENT so a reviewer can see what the hash is. Local actions (`./path`) are in this
repository and need no pin. A `docker://` reference must carry `@sha256:<64 hex>`.
`the maintainers' local CI runner (not published)` skips every `uses:` step (and reads `dtolnay/rust-toolchain`'s `with.toolchain`), so a pin changes no local run.
"""
import re, sys, tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
USES = re.compile(r"^\s*(?:-\s+)?uses:\s*(?P<ref>\S+)(?P<rest>.*)$")
HEX40 = re.compile(r"^[0-9a-f]{40}$")
SHA256 = re.compile(r"^[0-9a-f]{64}$")


def check_text(text, label):
    """The list of "label:line: problem" strings for one workflow's text."""
    bad = []
    for n, line in enumerate(text.splitlines(), 1):
        m = USES.match(line)
        if not m:
            continue
        ref, rest = m.group("ref").strip("'\""), m.group("rest").strip()
        if ref.startswith("./"):
            continue
        if ref.startswith("docker://"):
            digest = ref.rsplit("@sha256:", 1)[1] if "@sha256:" in ref else ""
            if not SHA256.match(digest):
                bad.append(f"{label}:{n}: {ref}: a docker reference must end in @sha256:<64 hex>")
            continue
        if "@" not in ref:
            bad.append(f"{label}:{n}: {ref}: no @<ref> at all")
            continue
        action, at = ref.rsplit("@", 1)
        if not HEX40.match(at):
            bad.append(f"{label}:{n}: {action}@{at}: not a 40-character lowercase commit hash (a tag or branch can move)")
            continue
        if not re.match(r"^#\s*\S", rest):
            bad.append(f"{label}:{n}: {action}@{at[:12]}…: no `# <tag>` comment saying which release the hash is")
    return bad


def check_tree(root):
    files = sorted((root / ".github/workflows").glob("*.y*ml"))
    if not files:
        return ["no workflow files found under .github/workflows"], 0
    bad, count = [], 0
    for f in files:
        text = f.read_text()
        count += sum(1 for l in text.splitlines() if USES.match(l))
        bad += check_text(text, str(f.relative_to(root)))
    return bad, count


def self_test():
    wf = (ROOT / ".github/workflows/ci.yml").read_text()
    real = [l for l in wf.splitlines() if USES.match(l) and re.search(r"actions/checkout@[0-9a-f]{40}\b", l)]
    if not real:
        print("SELF-TEST FAILED: no `actions/checkout@<40 hex>` line in ci.yml to mutate (the check itself, run without --self-test, says which line is unpinned)"); return 1
    line = real[0]
    h = re.search(r"@([0-9a-f]{40})", line).group(1)
    mutants = {
        "a tag (@v4)": line.replace(h, "v4"),
        "a branch (@stable)": line.replace(h, "stable"),
        "a 39-hex ref": line.replace(h, h[:39]),
        "an upper-case hash": line.replace(h, h.upper()),
        "a hash with no tag comment": line.split(" #")[0],
        "a 41-hex ref": line.replace(h, h + "a"),
        "a docker tag": "      - uses: docker://alpine:3.20",
    }
    ok = True
    with tempfile.TemporaryDirectory() as d:
        wfdir = Path(d) / ".github/workflows"; wfdir.mkdir(parents=True)
        for what, new in mutants.items():
            (wfdir / "ci.yml").write_text(wf.replace(line, new, 1) if what != "a docker tag" else wf + "\n" + new + "\n")
            bad, _ = check_tree(Path(d))
            hit = [b for b in bad if b.startswith(".github/workflows/ci.yml:")]
            print(f"self-test: {what:30s} -> {'REFUSED' if hit else 'NOT REFUSED  <-- the check is blind'}" + (f"  [{hit[0]}]" if hit else ""))
            ok &= bool(hit)
        (wfdir / "ci.yml").write_text(wf)
        bad, n = check_tree(Path(d))
        print(f"self-test: the unmutated copy ({n} uses lines) -> {'passes' if not bad else 'FAILS: ' + bad[0]}")
        ok &= not bad
    print("self-test OK" if ok else "SELF-TEST FAILED")
    return 0 if ok else 1


def main():
    if sys.argv[1:] == ["--self-test"]:
        return self_test()
    if sys.argv[1:]:
        print(__doc__); return 2
    bad, n = check_tree(ROOT)
    for b in bad:
        print("UNPINNED:", b)
    print(f"{n} `uses:` lines checked: " + (f"{len(bad)} not pinned by a full commit hash with a tag comment" if bad else "every one is pinned by a 40-hex commit hash with a tag comment"))
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
