#!/usr/bin/env python3
"""The programs of `serving_attacks.py`: the node as it is, the miner, the hostile program, and one node for each red control, with ONE defence removed.

  python3 testnet/scripts/serving_builds.py --out DIR      build all of them, one after the other (about an hour on 12 threads: an estimate)
  python3 testnet/scripts/serving_builds.py --list         the patches, and what each removes

The patches are applied to a scratch checkout of the commit this tree is on, never to the tree, and all builds share one target folder. DIR then holds
`plain/` (agc_node, agc_miner, agc_hostile_peer), `<patch name>/agc_node` for each patch, and `builds.json`. A node built with one of these patches is a test
control on LocalNet and nothing else. `[CANDIDATE]`.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import shutil
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
PATCHES = REPO / "testnet" / "patches"
# name: what the node built with `testnet/patches/serving-<name>-red.diff` no longer does
REDS = {
    "gate-no-range-turn": "strangers of one network no longer share one turn at the sync gate",
    "gate-no-dialled-place": "a peer the node dialled waits at the sync gate as a stranger does",
    "gate-no-pace": "a sync that crawls is no longer cut; only its ceiling ends it",
    "push-no-network-budget": "a network's window of pushes that add nothing is counted and never spent",
    "standing-for-headers": "verified headers alone buy a peer its standing",
    "serve-no-network-share": "one network may take every place for serving a sync",
    "serve-no-chosen-share": "a peer the node chose is served as any other",
    "serve-no-idle-limit": "a stream nobody reads keeps its place",
}
PLAIN = ("agc_node", "agc_miner", "agc_hostile_peer", "agc_pay")
EXAMPLES = {"agc_hostile_peer", "agc_pay"}      # built as examples; the rest are bins
BUILD = ["cargo", "build", "--release", "--locked", "--no-default-features", "-p", "agc_node"]
ENV_FILE = Path.home() / "toolchains" / "autotools" / "env.sh"      # a machine without system autotools keeps them there


class Fail(Exception):
    pass


def patch_file(name: str) -> Path:
    return PATCHES / f"serving-{name}-red.diff"


def run(argv: list, cwd: Path, env: dict | None = None) -> str:
    r = subprocess.run([str(a) for a in argv], cwd=cwd, env=env, stdin=subprocess.DEVNULL, capture_output=True, text=True, check=False)
    if r.returncode != 0:
        raise Fail(f"`{' '.join(str(a) for a in argv)[:200]}` ended with status {r.returncode}: {(r.stderr or r.stdout).strip()[-1500:]}")
    return r.stdout.strip()


def cargo(args: list, tree: Path, env: dict) -> None:
    argv = [*BUILD, *args]
    if ENV_FILE.is_file():
        argv = ["bash", "-c", 'source "$0" && exec "$@"', str(ENV_FILE), *argv]
    run(argv, tree / "node", env)


def digest(path: Path) -> str:
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def dirty() -> str:
    """What the builds would silently leave out: they are of the commit, not of the working tree."""
    return run(["git", "status", "--porcelain", "--", "node", "testnet/patches", "testnet/scripts"], REPO)


def problems(out: Path, names: list[str]) -> list[str]:
    """Why the programs in `out` may not be used by a run of this tree (empty: they may)."""
    try:
        rec = json.loads((out / "builds.json").read_text())
    except (OSError, ValueError):
        return [f"{out} holds no finished set of builds"]
    bad = [] if rec.get("commit") == run(["git", "rev-parse", "HEAD"], REPO) else ["the builds are of another commit than this tree"]
    sums = rec.get("sha256", {})
    for rel in [f"plain/{p}" for p in PLAIN] + [f"{n}/agc_node" for n in names]:
        if not (out / rel).is_file() or digest(out / rel) != sums.get(rel):
            bad.append(f"{rel} is missing or is not the program that was built")
    plain = sums.get("plain/agc_node")
    return bad + [f"{n}: the patched node is the plain one" for n in names if sums.get(f"{n}/agc_node") == plain]


def build_all(out: Path, say=print, names: list[str] | None = None) -> dict:
    names = list(REDS) if names is None else names
    if dirty():
        raise Fail("node/, testnet/patches or testnet/scripts has changes that are not committed: the builds are of the commit")
    out = out.resolve()
    if out == REPO or REPO in out.parents:
        raise Fail(f"{out} is inside the repository")
    out.mkdir(parents=True, exist_ok=True)
    (out / "builds.json").unlink(missing_ok=True)
    tree, commit = out / "tree", run(["git", "rev-parse", "HEAD"], REPO)
    drop_tree(tree)
    run(["git", "worktree", "add", "--detach", tree, commit], REPO)
    try:
        for n in names:      # every patch before the first long build
            run(["git", "apply", "--check", patch_file(n)], tree)
        env = {**os.environ, "CARGO_TARGET_DIR": str(out / "target")}
        env.setdefault("CARGO_BUILD_JOBS", "4")
        release, sums = out / "target" / "release", {}

        def keep(src: Path, rel: str) -> None:
            (out / rel).parent.mkdir(exist_ok=True)
            shutil.copy2(src, out / rel)
            sums[rel] = digest(out / rel)

        say("build plain: the node, the miner, the hostile program and the wallet tool")
        cargo(["--bins", "--example", "agc_hostile_peer", "--example", "agc_pay"], tree, env)
        for p in PLAIN:
            keep(release / "examples" / p if p in EXAMPLES else release / p, f"plain/{p}")
        for n in names:
            say(f"build {n}: {REDS[n]}")
            run(["git", "apply", patch_file(n)], tree)
            cargo(["--bin", "agc_node"], tree, env)
            keep(release / "agc_node", f"{n}/agc_node")
            run(["git", "checkout", "--", "."], tree)
            if sums[f"{n}/agc_node"] == sums["plain/agc_node"]:
                raise Fail(f"{n}: the patched node is the plain one")
        rec = {"commit": commit, "sha256": sums, "removed": {n: REDS[n] for n in names}}
        (out / "builds.json").write_text(json.dumps(rec, indent=1) + "\n")
        return rec
    finally:
        drop_tree(tree)


def drop_tree(tree: Path) -> None:
    """The scratch checkout, and git's note of it."""
    subprocess.run(["git", "-C", str(REPO), "worktree", "remove", "--force", str(tree)], capture_output=True, check=False)
    subprocess.run(["git", "-C", str(REPO), "worktree", "prune"], capture_output=True, check=False)


def main(argv: list | None = None) -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--out", type=Path)
    ap.add_argument("--list", action="store_true")
    a = ap.parse_args(argv)
    if a.list or not a.out:
        print("\n".join(f"{n:24s} {what}\n{'':24s} {patch_file(n).relative_to(REPO)}" for n, what in REDS.items()))
        return 0 if a.list else 2
    try:
        build_all(a.out)
    except Fail as e:
        print(f"serving_builds: {e}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
