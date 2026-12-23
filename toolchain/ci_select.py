#!/usr/bin/env python3
"""Say which of the long CI jobs a change can affect, so a small change does not run hours of unrelated tests.

    python3 toolchain/ci_select.py --base <commit> [--head <commit>] [--main]     # prints a JSON list of job ids
    python3 toolchain/ci_select.py --base <commit> --plan                         # prints {"depth": "quick" or "full", "jobs": [...]}

A pull request is QUICK unless it touches a consensus path (toolchain/consensus_paths.txt), the circuits or the crates they share, a dependency, or
these tools. A quick run leaves out the jobs of QUICK_LEAVES_OUT and the tests recorded as slow (test_shards.py --skip-over). The full run of every
night runs all of them on main, and the `full-ci` label asks for a full run at once.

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
NODE_TEXTS, WALLET_TEXTS = (*NODE, "prover"), ("wallet", "prover")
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
    ("docs/consensus-register.md", NODE_TEXTS), ("docs/consensus-paths.txt", NODE_TEXTS), ("docs/design.md", TEXTS), ("docs/README.md", WALLET_TEXTS),
    ("docs/authority-keys.md", NODE_TEXTS), ("docs/note-encryption.md", NODE_TEXTS),
    ("docs/decisions/ledger.md", WALLET_TEXTS), ("docs/operations/", TEXTS), ("docs/research/", TEXTS), ("docs/security/", WALLET_TEXTS), ("docs/wallet/", WALLET_TEXTS),
    ("testnet/results/", ALL),
    ("testnet/scripts/lib.sh", NO_VERIFIER), ("testnet/scripts/check_no_localnet_seed.sh", NO_VERIFIER), ("testnet/scripts/rekey_drill.sh", (*NODE, "prover")),
    ("testnet/scripts/make_floor_fixture.sh", (*NODE, "prover")),
    # read by no long job
    ("docs/", NONE), ("testnet/", NONE), ("archive/", NONE), ("proposals/", NONE), (".github/", NONE), (".claude/", NONE),
    *((f, NONE) for f in ("README.md", "CONTRIBUTING.md", "CHANGELOG.md", "CODE_OF_CONDUCT.md", "GOVERNANCE.md", "MAINTAINERS.md", "ROADMAP.md", "SECURITY.md",
                          "SUPPORT.md", "AGENTS.md", "CLAUDE.md", "LICENSE", "NOTICE", "Makefile", ".editorconfig", ".gitignore", ".gitleaks.toml", ".pre-commit-config.yaml")),
]

# Left to the full run: the LocalNet-only builds, the difficulty rule, the 2,500 proofs, and `wallet`, whose tests are all in the whole suite `prover` runs.
QUICK_LEAVES_OUT = ("node-features", "difficulty-lab", "verifier", "wallet")
# In a quick run of a change to documents only, this job stands in for `prover` and `wallet`: it runs the wallet tests that read a document.
# test_ci_select.py fails when one of them is not named in the job.
TEXTS_ONLY = "wallet-texts"
# Besides the consensus paths, a change here gets the full run.
FULL = ("circuits/", "plonk-verifier/", "poseidon2/", "constants/", "reference/phase1-math/", "genesis/", "Resources/", "Public_keys/",
        "node/base_layer/core/src/agc_service/junk_defence.rs", ".github/workflows/ci.yml", ".gitattributes",
        "toolchain/ci_select.py", "toolchain/test_ci_select.py", "toolchain/test_shards.py", "toolchain/test_test_shards.py", "toolchain/consensus_paths.txt")


def rule_for(path):
    return next((rule for rule, _ in RULES if path == rule or (rule.endswith("/") and path.startswith(rule))), None)


def needs_full(path, consensus):
    """`consensus` is the text of consensus_paths.txt. An exemption there is not read: this errs towards the full run."""
    listed = [l.split("#", 1)[0].strip() for l in consensus.splitlines()]
    listed = [l for l in listed if l and not l.startswith("!")]
    name = path.rsplit("/", 1)[-1]
    return (any(path == f or (f.endswith("/") and path.startswith(f)) for f in (*FULL, *listed)) or rule_for(path) is None
            or name in MANIFESTS or "/.cargo/" in path or name.endswith(KEY_LIKE) or name.startswith("agc_prover"))


def plan(paths, consensus):
    if not consensus.strip() or any(needs_full(p, consensus) for p in paths):
        return {"depth": "full", "jobs": select(paths)}
    jobs = select(paths)
    if all(p.startswith("docs/") or not jobs_for(p) for p in paths):
        return {"depth": "quick", "jobs": [j for j in jobs if j not in (*QUICK_LEAVES_OUT, "prover")] + [TEXTS_ONLY] * ("wallet" in jobs)}
    return {"depth": "quick", "jobs": [j for j in jobs if j not in QUICK_LEAVES_OUT]}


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
    ap.add_argument("--base", required=True); ap.add_argument("--head", default="HEAD"); ap.add_argument("--main", action="store_true"); ap.add_argument("--plan", action="store_true")
    a = ap.parse_args()
    paths = changed(a.base, a.head)
    jobs = select(paths, a.main)
    for p in paths[:200]:
        print(f"{p}: {', '.join(j for j in LONG if j in jobs_for(p)) or 'quick checks only'}", file=sys.stderr)
    if a.plan:
        consensus = subprocess.run(["git", "show", f"{a.base}:toolchain/consensus_paths.txt"], check=True, capture_output=True, text=True).stdout
        jobs = plan(paths, consensus)
    print(json.dumps(jobs))
