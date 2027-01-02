#!/usr/bin/env python3
"""Story 22.29: every figure of the privacy statement (docs/design.md section 7) is in the result file it cites.

A measured passage starts at `**Measured` and ends at its `[source: <path>:<lines>]` tags (one or more, side by side); a table row that
carries a tag and no such marker is a passage by itself. It fails when:
  - a number in a passage is not, as written, on one of the cited lines;
  - a share with its interval (`62.2 % [60.4, 63.9]`) is not on one cited line as one piece;
  - a tag is malformed, names a file outside the result directories, a missing file or line, or belongs to no passage; a passage has
    no tag or no number;
  - the statement's headings are not found;
  - a percentage or an `N of M` count stands in the statement outside every passage.

WHAT IT CANNOT SHOW: that a number means what its sentence says (the right column, row, profile or volume), that a number swapped for
another one of the same cited lines is wrong, that a figure or passage has been removed (the test pins the launch table's rows only),
or that a sentence claims no more than its figures. Outside a passage it sees only a
percentage or an `N of M`: a bare count there, or after a passage's tag, is not checked. A person reads for those. Its test runs it in CI.

    python3 testnet/scripts/check_privacy_figures.py [--doc docs/design.md] [--root .]
"""
import argparse
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
START = "### The privacy statement"
END = "## 8. Security findings in force"
MARK = "**Measured"
SOURCES = ("testnet/results/", "bench/")  # a figure is never its own source
TAG = re.compile(r"\[source: ([^\]\s:]+):(\d+(?:,\d+)*)\]")
NUMBER = re.compile(r"(?<![\w.])(?<![A-Za-z]-)(?<!\d,)\d+(?:,\d{3})*(?:\.\d+)?(?: ?%)?(?![A-Za-z0-9_]|\.\d|,\d{3})")
SHARE = re.compile(r"\d+(?:\.\d+)? % \[\d+(?:\.\d+)?, \d+(?:\.\d+)?\]")
LOOSE = re.compile(r"\d\s?%|\b\d[\d,]*\s+of\s+\d")  # a count may wrap over two lines


def section(text):
    """The privacy statement: from its heading to section 8."""
    a = text.index(START)
    return text[a:text.index(END, a)]


def passages(sec):
    """-> ([(start, end)], [errors]): the measured passages of the section, as spans."""
    spans, errors = [], []
    marks = [m.start() for m in re.finditer(re.escape(MARK), sec)]
    for i, a in enumerate(marks):
        limit = marks[i + 1] if i + 1 < len(marks) else len(sec)
        tag = TAG.search(sec, a, limit)
        body = sec[a:tag.start()] if tag else ""
        # a passage stays in its paragraph and its table cell
        if not tag or "\n\n" in body or "|" in body:
            errors.append("a measured passage has no source tag: %r" % sec[a:a + 80])
            continue
        end = tag.end()
        while True:
            more = re.compile(r"\s*" + TAG.pattern).match(sec, end)
            if not more:
                break
            end = more.end()
        spans.append((a, end))
    pos = 0
    for line in sec.split("\n"):
        if line.startswith("|") and TAG.search(line) and MARK not in line:
            spans.append((pos, pos + len(line)))
        pos += len(line) + 1
    return sorted(spans), errors


def cited_lines(passage, root, errors):
    """The lines the passage's tags name."""
    out = []
    for path, numbers in TAG.findall(passage):
        if not path.startswith(SOURCES) or ".." in path.split("/"):
            errors.append("not a result file: %s" % path)
            continue
        file = Path(root) / path
        if not file.is_file():
            errors.append("no such source file: %s" % path)
            continue
        lines = file.read_text(encoding="utf-8").removesuffix("\n").split("\n")
        for n in (int(x) for x in numbers.split(",")):
            if 1 <= n <= len(lines):
                out.append(lines[n - 1])
            else:
                errors.append("no line %d in %s" % (n, path))
    return out


def check(text, root=ROOT):
    """-> (number of figures checked, [errors]) for the statement in `text`."""
    try:
        sec = section(text)
    except ValueError:
        return 0, ["the statement's headings are not found"]
    spans, errors = passages(sec)
    count = 0
    rest = list(sec)
    for a, b in spans:
        passage = sec[a:b]
        rest[a:b] = " " * (b - a)
        source = cited_lines(passage, root, errors)
        have = {t for line in source for t in NUMBER.findall(line)}
        words = TAG.sub(" ", passage)
        figures = NUMBER.findall(words)
        count += len(figures)
        if not figures:
            errors.append("a measured passage has no figure: %r" % passage[:80])
        for f in figures:
            if f not in have:
                errors.append("figure %r is not on the cited lines, in: %r" % (f, passage[:80]))
        for share in SHARE.findall(words):
            if not any(share in line for line in source):
                errors.append("share %r is not on one cited line, in: %r" % (share, passage[:80]))
    rest = "".join(rest)
    for m in LOOSE.finditer(rest):
        errors.append("a figure with no source: %r" % rest[max(0, m.start() - 60):m.end() + 20])
    if "[source:" in rest:
        errors.append("a source tag that is malformed or belongs to no measured passage")
    if not spans:
        errors.append("the statement quotes no figure")
    return count, errors


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--doc", default=str(ROOT / "docs" / "design.md"))
    ap.add_argument("--root", default=str(ROOT), help="the directory the tags' paths start from")
    args = ap.parse_args(argv)
    count, errors = check(Path(args.doc).read_text(encoding="utf-8"), args.root)
    for e in errors:
        print("FAIL:", e)
    print("%d figures checked; %d findings" % (count, len(errors)))
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
