#!/usr/bin/env python3
"""Say which of the long CI jobs a change can affect, so a small change does not run hours of unrelated tests.

    python3 toolchain/ci_select.py --base <commit> [--head <commit>] [--main]     # prints a JSON list of job ids
    python3 toolchain/ci_select.py --base <commit> --plan                         # prints {"depth": "quick" or "full", "jobs": [...]}

A pull request is QUICK unless it touches a consensus path (toolchain/consensus_paths.txt), the circuits or the crates they share, a dependency, or
these tools. A quick run follows the code itself (`affected`): the crates a change touches, the crates that use them, and the crates whose tests read a
changed file. It leaves out the jobs of QUICK_LEAVES_OUT and the tests recorded as slow (test_shards.py --skip-over). The full run of every night runs
all of them on main, and the `full-ci` label asks for a full run at once.

The checks that take seconds always run and are not listed here. The RULES, for the full runs, err towards running too much:
- a path no rule names runs EVERY long job;
- with --main (a push to main) the answer is all or nothing: a change that needs one long job runs them all;
- if anything goes wrong, the caller runs every job.
`toolchain/test_ci_select.py` reads the sources and fails when a test reads a file whose rule leaves that test's job out.
"""
import argparse, functools, json, posixpath, re, subprocess, sys, tomllib
from pathlib import Path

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

# Left to the full run of the night: the LocalNet-only builds, the difficulty rule, the 2,500 proofs, the genesis build (what can move the genesis is a
# consensus path, and gets a full run), and `wallet`, whose tests are all in the whole suite `prover` runs.
QUICK_LEAVES_OUT = ("genesis", "node-features", "difficulty-lab", "verifier", "wallet")
# Minutes, not hours. A full run always has them; a quick run has them when the change can matter to them.
SMALL = ("phase1-math", "roster", "audit", "audit-trees")
LOCKS = ("Cargo.toml", "Cargo.lock", "go.mod", "go.sum", "package.json", "package-lock.json", "audit.toml", "deny.toml", "osv-scanner.toml")
NODE_PARTS, PROVER_PARTS = ("other crates and binaries", "agc_node"), ("circuits and wallet", "wallet, the slowest files", "payments through a node")   # the machines of node-crates and prover
# Runs the wallet tests that read a document, when nothing else of the wallet is affected. test_ci_select.py fails when one of them is not named in the job.
TEXTS_ONLY = "wallet-texts"
CORE, APP, WALLET, FUZZ, MODEL = "node/base_layer/core", "node/applications/agc_node", "wallet", "fuzz", "reference/phase1-math"
BY_HAND = ("node/scripts/", "wallet/scripts/")   # the mutation runners and other tools no job of a quick run starts
# A change to these cannot change what a payment is. The night runs the payment tests against them.
NETWORK = {"node/comms/core", "node/comms/dht", "node/comms/rpc_macros", "node/base_layer/p2p", "node/infrastructure/libtor", "node/applications/minotari_peer_sync"}
# Besides the consensus paths, a change here gets the full run.
FULL = ("circuits/", "plonk-verifier/", "poseidon2/", "constants/", "reference/phase1-math/", "genesis/", "Resources/", "Public_keys/",
        "node/base_layer/core/src/agc_service/junk_defence.rs", ".github/workflows/ci.yml", ".gitattributes",
        "toolchain/pins.env", "toolchain/check.sh", "toolchain/ci_select.py", "toolchain/test_ci_select.py", "toolchain/test_shards.py", "toolchain/test_test_shards.py", "toolchain/consensus_paths.txt")


def rule_for(path):
    return next((rule for rule, _ in RULES if path == rule or (rule.endswith("/") and path.startswith(rule))), None)


def needs_full(path, consensus):
    """`consensus` is the text of consensus_paths.txt. An exemption there is not read: this errs towards the full run."""
    listed = [l.split("#", 1)[0].strip() for l in consensus.splitlines()]
    listed = [l for l in listed if l and not l.startswith("!")]
    name = path.rsplit("/", 1)[-1]
    return (any(path == f or (f.endswith("/") and path.startswith(f)) for f in (*FULL, *listed)) or rule_for(path) is None
            or name in MANIFESTS or "/.cargo/" in path or name.endswith(KEY_LIKE) or name.startswith("agc_prover"))


class Code:
    """The crates of the tree, which crate uses which, and which source file reads which file."""
    NAMED = re.compile(r"(?<![A-Za-z0-9_-])((?:docs|bench|testnet|toolchain|genesis|Resources|Public_keys|fuzz|circuits|reference|constants|poseidon2|plonk-verifier|wallet|node|proposals|archive)/[A-Za-z0-9_./-]*[A-Za-z0-9_-])")
    INCLUDED = re.compile(r'include_(?:str|bytes)!\(\s*"([^"]+)"')
    A_READ = re.compile(r"include_(str|bytes)|read|open|join")

    def __init__(self):
        self.files = [f for f in subprocess.run(["git", "ls-files", "-z"], check=True, capture_output=True, text=True).stdout.split("\0") if f]
        self.crates, uses = {}, {}   # folder: package name; folder: the folders it depends on, for its tests and its build too
        workspace = tomllib.loads(Path("node/Cargo.toml").read_text())["workspace"]; shared = workspace["dependencies"]
        for f in self.files:
            if not f.endswith("Cargo.toml") or not f.startswith(("node/", "wallet/", "fuzz/", "constants/", "poseidon2/", "plonk-verifier/", "reference/")): continue
            toml, here = tomllib.loads(Path(f).read_text()), posixpath.dirname(f)
            if "package" not in toml: continue
            self.crates[here], uses[here] = toml["package"]["name"], set()
            for t in (toml, *toml.get("target", {}).values()):
                for kind in ("dependencies", "dev-dependencies", "build-dependencies"):
                    for name, d in t.get(kind, {}).items():
                        if isinstance(d, dict) and d.get("workspace"): d, base = shared[name], "node"
                        else: base = here
                        if isinstance(d, dict) and "path" in d: uses[here].add(posixpath.normpath(posixpath.join(base, d["path"])))
        self.users = {c: {u for u, on in uses.items() if c in on} for c in self.crates}
        self.node, todo = set(), ["node/" + m for m in workspace["members"]]   # as cargo has it: the members, and the crates of node/ they use
        while todo:
            c = todo.pop()
            if c in self.crates and c.startswith("node/") and c not in self.node: self.node.add(c); todo += uses[c]

    def crate_of(self, path):
        return max((c for c in self.crates if path.startswith(c + "/")), key=len, default=None)

    def with_users(self, crate):
        seen, todo = set(), [crate]
        while todo:
            c = todo.pop()
            if c not in seen: seen.add(c); todo += self.users[c]
        return seen

    @functools.cached_property
    def reads(self):
        """(source file, a file or folder it reads). A document counts only on a line that reads: many messages name one."""
        out = set()
        for src in self.files:
            if not src.endswith((".rs", ".py", ".sh")) or self.crate_of(src) is None or "/benches/" in src or src.startswith(BY_HAND) or src.endswith(("/old_stack_guard.rs", "/no_node_dependency.rs")): continue
            for line in Path(src).read_text(errors="replace").splitlines():
                if "/" not in line or line.lstrip().startswith(("//", "#!", "# ", "*")): continue
                named = {posixpath.normpath(posixpath.join(posixpath.dirname(src), n)) for n in self.INCLUDED.findall(line)}
                named |= {n for n in self.NAMED.findall(line.split(" // ")[0]) if not n.startswith("docs/") or self.A_READ.search(line)}
                out |= {(src, n) for n in named}
        return out

    def readers(self, path):
        return {src for src, n in self.reads if path == n or path.startswith(n + "/")}


code_of_the_tree = functools.cache(Code)


def only_its_own_tests(path):
    """A file no other crate can see: a test, an example, a page."""
    return "/tests/" in path or "/examples/" in path or path.endswith((".md", "/tests.rs", "/test.rs", "_tests.rs", "_test.rs"))


def affected(paths):
    """The quick run of a change: the tests of the crates it touches, of the crates that use them, and of the crates with a source file that reads a
    changed file. The jobs of the workflow that name a changed file run too."""
    code = code_of_the_tree()
    run, changed, reads_a_page, sources = set(), set(), set(), set(paths)
    for p in paths:
        crate = code.crate_of(p)
        if p.startswith(BY_HAND): pass   # no crate is built from them: whatever reads one is found below
        elif crate and only_its_own_tests(p): run.add(crate)
        elif crate: changed.add(crate); run |= code.with_users(crate)
        elif p.startswith("node/") and not p.endswith(".md"): changed |= code.node; run |= set().union(*map(code.with_users, code.node))   # the workspace's own files
        (reads_a_page if p.startswith("docs/") else run).update(code.crate_of(s) for s in code.readers(p))
        sources |= code.readers(p)
    texts = WALLET in reads_a_page and WALLET not in run
    run |= reads_a_page - {WALLET}
    others = sorted(code.crates[c] for c in run & code.node - {CORE, APP})
    pays = any(APP in code.with_users(c) for c in changed - NETWORK) or any("payment_e2e" in s for s in sources)
    out = {"depth": "quick", "node_parts": [part for part, yes in zip(NODE_PARTS, (others, APP in run)) if yes],
           "prover_parts": [part for part, yes in zip(PROVER_PARTS, (WALLET in run, WALLET in run, pays)) if yes], "crates": " ".join(f"-p {c}" for c in others)}
    workflow = Path(".github/workflows/ci.yml").read_text() + "\n  end:\n"
    named = {j for j in (*LONG, *SMALL) if any(p in re.search(rf"\n  {j}:\n(.*?)\n  [a-z0-9-]+:\n", workflow, re.S).group(1) for p in paths)}
    if "node-crates" in named: out["node_parts"], out["crates"] = list(NODE_PARTS), ""
    if "prover" in named: out["prover_parts"] = list(PROVER_PARTS)
    jobs = {"node": CORE in run, "node-crates": out["node_parts"], "prover": out["prover_parts"], "fuzz-replay": FUZZ in run,
            "phase1-math": MODEL in run, "roster": any(p.startswith("Resources/") for p in paths)}
    jobs["audit"] = jobs["audit-trees"] = any(p.rsplit("/", 1)[-1] in LOCKS or p.startswith("testnet/scripts/audit_gate") for p in paths)
    out["jobs"] = [j for j in (*LONG, *SMALL) if (jobs.get(j) or j in named) and j not in QUICK_LEAVES_OUT] + [TEXTS_ONLY] * texts
    return out


def plan(paths, consensus):
    if not consensus.strip() or any(needs_full(p, consensus) for p in paths):
        return {"depth": "full", "jobs": select(paths)}
    return affected(paths)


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
