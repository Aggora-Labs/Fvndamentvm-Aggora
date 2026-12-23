#!/usr/bin/env python3
"""Say which of the long CI jobs a change can affect, so a small change does not run hours of unrelated tests.

    python3 toolchain/ci_select.py --base <commit> [--head <commit>] [--main]     # prints a JSON list of job ids

The quick jobs always run and are not listed here. The rules err towards running too much:
- a path no rule names runs EVERY long job;
- with --main (a push to main) the answer is all or nothing: a change that needs one long job runs them all;
- if anything goes wrong, the caller runs every job.
`toolchain/test_ci_select.py` reads the sources and fails when a test reads a file whose rule leaves that test's job out.
"""
import argparse, json, subprocess, sys

NODE = ("node", "node-crates", "node-features")   # one set of tests, run as three jobs at once
LONG = ("genesis", *NODE, "wallet", "prover", "verifier", "fuzz-replay", "difficulty-lab")
ALL, NONE = LONG, ()
NO_VERIFIER = tuple(j for j in LONG if j != "verifier")
# The verifier's own tests read the dependency trees of the node and the wallet, so a manifest or a lock there selects it too.
MANIFESTS = ("Cargo.toml", "Cargo.lock")
TEXTS = (*NODE, "wallet", "prover")
# Anywhere in the tree: a proving key, a setup file or a built prover must never be committed, and tests in several jobs look for one.
KEY_LIKE = (".pk", ".vk", ".ccs", ".srs", ".dat")

# The first matching rule wins. A rule that ends in "/" is a folder; any other is one file.
RULES = [
    # what a job is made of
    ("node/base_layer/core/src/agc_service/junk_defence.rs", ALL),   # the verifier's speed tests read its budgets
    ("node/", NO_VERIFIER),
    ("wallet/", ("genesis", *NODE, "wallet", "prover", "fuzz-replay")),
    ("reference/phase1-math/", ALL), ("constants/", ALL), ("poseidon2/", ALL), ("plonk-verifier/", ALL), ("circuits/", ALL),
    ("Resources/", ALL), ("Public_keys/", NO_VERIFIER), ("genesis/", NO_VERIFIER),
    ("fuzz/targets.tsv", (*NODE, "prover", "fuzz-replay")), ("fuzz/Cargo.toml", (*NODE, "prover", "fuzz-replay")), ("fuzz/seeds/", ("wallet", "prover", "fuzz-replay")), ("fuzz/", ("fuzz-replay",)),
    ("bench/difficulty_lab/", ("difficulty-lab", "fuzz-replay")), ("bench/randomx_verify/", (*NODE, "prover")), ("bench/", NONE),
    ("toolchain/", ALL), (".github/workflows/ci.yml", ALL), (".gitattributes", ALL),
    # documents and records that tests read
    ("docs/mechanisms.md", NO_VERIFIER), ("docs/economy.md", NO_VERIFIER), ("docs/fees.md", ALL),
    ("docs/consensus-register.md", TEXTS), ("docs/consensus-paths.txt", TEXTS), ("docs/design.md", TEXTS), ("docs/README.md", TEXTS),
    ("docs/authority-keys.md", TEXTS), ("docs/note-encryption.md", TEXTS),
    ("docs/decisions/ledger.md", TEXTS), ("docs/operations/", TEXTS), ("docs/research/", TEXTS), ("docs/security/", TEXTS), ("docs/wallet/", TEXTS),
    ("testnet/results/", ALL),
    ("testnet/scripts/lib.sh", NO_VERIFIER), ("testnet/scripts/check_no_localnet_seed.sh", NO_VERIFIER), ("testnet/scripts/rekey_drill.sh", (*NODE, "prover")),
    ("testnet/scripts/make_floor_fixture.sh", (*NODE, "prover")),
    # read by no long job
    ("docs/", NONE), ("testnet/", NONE), ("archive/", NONE), ("proposals/", NONE), (".github/", NONE), (".claude/", NONE),
    *((f, NONE) for f in ("README.md", "CONTRIBUTING.md", "CHANGELOG.md", "CODE_OF_CONDUCT.md", "GOVERNANCE.md", "MAINTAINERS.md", "ROADMAP.md", "SECURITY.md",
                          "SUPPORT.md", "AGENTS.md", "CLAUDE.md", "LICENSE", "NOTICE", "Makefile", ".editorconfig", ".gitignore", ".gitleaks.toml", ".pre-commit-config.yaml")),
]


def jobs_for(path):
    name = path.rsplit("/", 1)[-1]
    if name.endswith(KEY_LIKE) or name.startswith("agc_prover"):
        return set(ALL)
    jobs = next((set(js) for rule, js in RULES if path == rule or (rule.endswith("/") and path.startswith(rule))), set(ALL))
    if path.startswith(("node/", "wallet/")) and (name in MANIFESTS or "/.cargo/" in path):
        jobs.add("verifier")
    return jobs


def select(paths, main=False):
    jobs = set().union(*map(jobs_for, paths)) if paths else set()
    return list(LONG) if main and jobs else [j for j in LONG if j in jobs]


def changed(base, head):
    # --no-renames: a moved file counts at its old place and at its new one
    out = subprocess.run(["git", "diff", "--no-renames", "--name-only", "-z", base, head], check=True, capture_output=True, text=True).stdout
    return [p for p in out.split("\0") if p]


if __name__ == "__main__":
    ap = argparse.ArgumentParser()
    ap.add_argument("--base", required=True); ap.add_argument("--head", default="HEAD"); ap.add_argument("--main", action="store_true")
    a = ap.parse_args()
    paths = changed(a.base, a.head)
    jobs = select(paths, a.main)
    for p in paths[:200]:
        print(f"{p}: {', '.join(j for j in LONG if j in jobs_for(p)) or 'quick checks only'}", file=sys.stderr)
    print(json.dumps(jobs))
