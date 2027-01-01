#!/usr/bin/env python3
"""The reachability guards of tari_core, without a build: which file under node/ names a module it must not.

    python3 toolchain/check_reachability.py     exit 1 on an offending line, a stale entry, or a guard it cannot read

The Rust tests are the one truth. Each needle, allowlist entry and exempt item is read out of their source here, never copied.
They walk all of node/ but belong to tari_core, so a quick CI run that changes only another crate does not run them and a pull
request could merge green and break main. This runs on every change instead. It must never pass by guessing: a source that
does not look as expected is a failure.
"""
import os
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SRC = "base_layer/core/src/"

# (the Rust file under tari_core's src, the test, the line that opens its allowlist)
GUARDS = (
    ("chain_storage/agc_state/tests.rs", "agc_state_is_reachable_from_no_live_path",
     "pub(crate) const STATE_REACHABILITY_ALLOWED: &[&str] = &["),
    ("blocks/agc_block/tests.rs", "agc_block_types_are_reachable_from_no_live_path",
     "pub(crate) const BLOCK_REACHABILITY_ALLOWED: &[&str] = &["),
    ("chain_storage/agc_state/tests/story_2_6c.rs", "agc_service_is_reachable_from_no_live_path", "    let allowed = ["),
)

# The rules this file mirrors. A test that stops saying one of them has changed, and this file must be changed with it.
RULES = (
    'concat!(env!("CARGO_MANIFEST_DIR"), "/../..")',
    'name != "target" && !name.starts_with(\'.\')',
    'e == "rs"',
    'line.trim_start().starts_with("//")',
    'line.contains(needle)',
    'rel.starts_with(',
    'stale.is_empty()',
    'offenders.is_empty()',
)

COMMENT = re.compile(r"(\s*//.*)?")
ENTRY = re.compile(r'"([^"\\]+)",' + COMMENT.pattern)
NEEDLE = re.compile(r'concat!\("([^"\\]*)", "([^"\\]*)"\),' + COMMENT.pattern)
SPAN = re.compile(r'span\("([^"\\]+)", "([^"\\]+)"\),' + COMMENT.pattern)


class Unreadable(Exception):
    pass


def rust_lines(text):
    """Lines as Rust's `str::lines` counts them; `splitlines` also breaks on characters Rust does not."""
    return [line[:-1] if line.endswith("\r") else line for line in text.split("\n")]


def only(found, what, where):
    if len(found) != 1:
        raise Unreadable(f"{where}: expected exactly one {what}, found {len(found)}")
    return found[0]


def block(lines, first, closing, where):
    """The lines after `lines[first]` up to the line `closing`."""
    for n in range(first + 1, len(lines)):
        if lines[n] == closing:
            return lines[first + 1:n]
    raise Unreadable(f"{where}: no `{closing.strip()}` closes `{lines[first].strip()}`")


def items(body, pattern, what, where):
    """Every line of `body` is blank, a comment or one item; anything else means the list is no longer what this reads."""
    found = []
    for line in body:
        line = line.strip()
        if not line or line.startswith("//"):
            continue
        m = pattern.fullmatch(line)
        if not m:
            raise Unreadable(f"{where}: cannot read this line of {what}: {line}")
        found.append(m)
    if not found:
        raise Unreadable(f"{where}: {what} is empty")
    return found


def function(lines, name, where):
    """The body of the top-level function `name`."""
    start = only([n for n, l in enumerate(lines) if re.match(rf"(pub(\(crate\))? )?fn {name}\b", l)], f"`fn {name}`", where)
    return block(lines, start, "}", where)


def read_guard(source, path, test, opening):
    where = f"node/{SRC}{path}"
    lines = rust_lines(source)
    body = function(lines, test, where)
    code = "\n".join(l for l in body if not l.lstrip().startswith("//"))
    for rule in RULES:
        if rule not in code:
            raise Unreadable(f"{where}: {test} no longer says `{rule}`")

    first = only([n for n, l in enumerate(lines) if l == opening], f"line `{opening.strip()}`", where)
    closing = opening[: len(opening) - len(opening.lstrip())] + "];"
    allowed = [m.group(1) for m in items(block(lines, first, closing, where), ENTRY, "the allowlist", where)]

    first = only([n for n, l in enumerate(body) if l == "    let needles = ["], "`let needles = [`", where)
    needles = [m.group(1) + m.group(2) for m in items(block(body, first, "    ];", where), NEEDLE, "the needles", where)]

    m = re.search(r"assert!\(scanned > ([0-9_]+),", code)
    if not m:
        raise Unreadable(f"{where}: {test} no longer says how many files it must scan")
    guard = {"test": test, "allowed": allowed, "needles": needles, "floor": int(m.group(1)), "seam": None, "exempt": None}

    # Two exemptions by line exist. Missing one only makes this stricter than the test, so each is read when the test names it.
    if "is_the_seam" in code:
        m = re.search(r'let is_the_seam = line\.contains\("([^"\\]+)"\);', code)
        if not m or "!is_the_seam" not in code:
            raise Unreadable(f"{where}: {test} uses `is_the_seam` in a way this does not read")
        guard["seam"] = m.group(1)
    if "GENESIS_FILE" in code:
        if "agc_genesis_lines(&text)" not in code:
            raise Unreadable(f"{where}: {test} treats GENESIS_FILE in a way this does not read")
        file = only(re.findall(r'^const GENESIS_FILE: &str = "([^"\\]+)";$', source, re.M), "`const GENESIS_FILE`", where)
        helper = function(lines, "agc_genesis_lines", where)
        first = only([n for n, l in enumerate(helper) if l == "    vec!["], "`vec![` in agc_genesis_lines", where)
        spans = [m.groups()[:2] for m in items(block(helper, first, "    ]", where), SPAN, "the exempt items", where)]
        guard["exempt"] = (file, spans)
    return guard


def exempt_lines(lines, spans, file):
    """The numbers (from 0) of the exempt lines, found as `agc_genesis_lines` finds them."""
    skip = set()
    for start, end in spans:
        first = next((n for n, l in enumerate(lines) if l.startswith(start)), None)
        if first is None:
            raise Unreadable(f"node/{file}: no line starts with `{start}`")
        if lines[first].rstrip().endswith(end):
            skip.add(first)
            continue
        last = next((n for n in range(first, len(lines)) if lines[n] == end), None)
        if last is None:
            raise Unreadable(f"node/{file}: no `{end}` line ends `{start}`")
        skip.update(range(first, last + 1))
    return skip


def judge(guard, files):
    """The problems of one guard over `files`, a dict of path from node/ to text."""
    test, allowed = guard["test"], guard["allowed"]
    used = [False] * len(allowed)
    offenders = []
    for rel, text in sorted(files.items()):
        if not any(needle in text for needle in guard["needles"]):
            continue
        lines = rust_lines(text)
        hits = [n for n, line in enumerate(lines)
                if not line.lstrip().startswith("//") and not (guard["seam"] and guard["seam"] in line)
                and any(needle in line for needle in guard["needles"])]
        if not hits:
            continue
        covering = [i for i, entry in enumerate(allowed) if rel.startswith(entry)]
        for i in covering:
            used[i] = True
        if covering:
            continue
        if guard["exempt"] and rel == guard["exempt"][0]:
            skip = exempt_lines(lines, guard["exempt"][1], rel)
            hits = [n for n in hits if n not in skip]
        offenders += [f"{test}: node/{rel}:{n + 1} names a module that is not to be reached from there" for n in hits]
    stale = [f"{test}: stale allowlist entry `{entry}` exempts no offending line" for entry, u in zip(allowed, used) if not u]
    if len(files) <= guard["floor"]:
        offenders.append(f"{test}: only {len(files)} .rs files were scanned, so this proves nothing")
    return offenders + stale


def check(files):
    """All problems over `files`; the guards themselves are read from the same dict."""
    problems = []
    for path, test, opening in GUARDS:
        source = files.get(SRC + path)
        if source is None:
            raise Unreadable(f"node/{SRC}{path}: not found, so {test} cannot be read")
        problems += judge(read_guard(source, path, test, opening), files)
    return problems


def read_tree(node):
    """Every `.rs` file under `node`, as the tests walk it: no `target` and no dot-folder."""
    def fail(error):
        raise error

    files = {}
    for folder, folders, names in os.walk(node, onerror=fail, followlinks=True):
        folders[:] = [d for d in folders if d != "target" and not d.startswith(".")]
        for name in names:
            # `.rs` alone has no extension to Rust
            if name.endswith(".rs") and name != ".rs":
                path = Path(folder, name)
                files[path.relative_to(node).as_posix()] = path.read_bytes().decode("utf-8")
    return files


def main(root=ROOT):
    try:
        problems = check(read_tree(root / "node"))
    except (Unreadable, OSError, UnicodeDecodeError) as error:
        print(f"check_reachability: cannot check: {error}", file=sys.stderr)
        return 1
    for problem in problems:
        print(problem, file=sys.stderr)
    if problems:
        print(f"check_reachability: {len(problems)} problem(s). The rules and their allowlists are in the Rust tests named above.", file=sys.stderr)
        return 1
    print(f"check_reachability: {len(GUARDS)} guards hold")
    return 0


if __name__ == "__main__":
    sys.exit(main())
