#!/usr/bin/env python3
"""Story 4.8 T2: up.sh without --host-plan behaves exactly as it did before the plan existed, and the plan mode's local half works.

    python3 -m unittest testnet/scripts/test_up_hostplan.py

No real process is started: `up.sh` runs against a COPY of the scripts, the node's presets and toolchain pins in a temp tree, with stub
`tmux`, `curl`, `ss` and `ssh` first on PATH and stub `agc_node`, `agc_miner` and `fetch_monerod.sh`. What it checks is what up.sh WRITES
and which commands it ISSUES (the per-node start scripts, the monerod launcher, `testnet.json`, the tmux calls, the ssh calls), compared with
`testdata/up_default.golden.json`, recorded from the script as it stood BEFORE `--host-plan` was added (commit 27fe58ee). A diff in that
file is a change to the default path and needs a reason, not a regenerate (AGC_REGEN_GOLDEN=1 rewrites it).

NOT tested here: a real two-host run (Story 4.8 T5 does that, by hand), a real ssh, a real tmux, a real shaper under a real node.
"""
import json
import os
import re
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
GOLDEN = HERE / "testdata" / "up_default.golden.json"

STUB_TMUX = """#!/usr/bin/env bash
echo "tmux $*" >> "$STUB_LOG"
case "$1" in
  has-session) exit 1 ;;
  capture-pane) echo "State: Listening" ;;
  new-session|new-window)
    # the ONE real process a plan run starts under the stub: the link shaper (it only binds ports and writes its stats file)
    case "$*" in *" -n shaper "*) bash -c "${@: -1}" >/dev/null 2>&1 & echo $! >> "$STUB_LOG.pids" ;; esac ;;
esac
exit 0
"""
STUB_CURL = """#!/usr/bin/env bash
echo "curl $*" >> "$STUB_LOG"
case "$*" in
  *get_agc_tip*) echo '{"agc":true,"has_tip":false,"health":"healthy"}' ;;
  *json_rpc*) echo '{"result":{"height":1}}' ;;
esac
exit 0
"""
STUB_SS = "#!/usr/bin/env bash\nexit 0\n"
# `ssh [options] host command...`: runs the command on THIS machine inside the stub's "remote" tree, so a plan run can be exercised end to end.
STUB_SSH = """#!/usr/bin/env bash
echo "ssh $*" >> "$STUB_LOG"
while [ $# -gt 0 ]; do case "$1" in -o|-i|-p|-L|-R) shift 2 ;; -N|-n|-T|-q) shift ;; *) break ;; esac; done
host="$1"; shift
exec bash -c "$*"
"""
STUB_NODE = """#!/usr/bin/env bash
# AGC-LOCALNET-WORTHLESS-FDN-KEY-1  (a stub: the seed string makes up.sh say the signer is on)
while [ $# -gt 0 ]; do case "$1" in -b) base="$2"; shift 2 ;; --init) init=1; shift ;; *) shift ;; esac; done
if [ -n "${init:-}" ]; then
  n="$(basename "$base")"; n="${n#node}"
  mkdir -p "$base/localnet/config"
  printf '// stub\\n{"public_key":"%064x"}\\n' "$n" > "$base/localnet/config/base_node_id.json"
fi
exit 0
"""
STUB_FETCH = "#!/usr/bin/env bash\necho /stub/monerod\n"


def put(path: Path, text: str, mode: int = 0o755) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text)
    path.chmod(mode)


def make_tree(base: Path, root: Path = None) -> dict:
    """A scripts/toolchain/presets copy under `root` (default `base`), stubs and stub binaries under `base`. Returns the paths."""
    root = root or base
    scripts = root / "testnet" / "scripts"
    scripts.mkdir(parents=True)
    for f in HERE.iterdir():
        if f.suffix in (".sh", ".py") and not f.name.startswith("test_"):
            shutil.copy2(f, scripts / f.name)
    put(scripts / "fetch_monerod.sh", STUB_FETCH)
    (root / "toolchain").mkdir()
    shutil.copy2(ROOT / "toolchain" / "pins.env", root / "toolchain" / "pins.env")
    presets = root / "node" / "common" / "config" / "presets"
    presets.mkdir(parents=True)
    for f in (ROOT / "node" / "common" / "config" / "presets").glob("*.toml"):
        shutil.copy2(f, presets / f.name)
    bin_dir = base / "bin"
    stubs = base / "stubs"
    if not stubs.exists():
        for name, text in (("tmux", STUB_TMUX), ("curl", STUB_CURL), ("ss", STUB_SS), ("ssh", STUB_SSH)):
            put(stubs / name, text)
        put(bin_dir / "agc_node", STUB_NODE)
        put(bin_dir / "agc_miner", "#!/usr/bin/env bash\nexit 0\n")
    return {"scripts": scripts, "bin": bin_dir, "stubs": stubs, "run": root / "run", "log": base / "stub.log"}


def run_up(base: Path, args: list, extra_env: dict = None) -> subprocess.CompletedProcess:
    t = make_tree(base) if not (base / "testnet").exists() else {
        "scripts": base / "testnet" / "scripts", "bin": base / "bin", "stubs": base / "stubs", "log": base / "stub.log"}
    run = base / "run"
    env = dict(os.environ)
    # Story 19.17a: a caller's own shell (a 19.17b leg's) may have armed the profile; each case states the variable itself or runs without it.
    env.pop("AGC_LOCALNET_FREE_DIFFICULTY", None)
    env.update({"PATH": f"{t['stubs']}:{env['PATH']}", "AGC_NODE_BIN_DIR": str(t["bin"]), "AGC_TESTNET_RUN": str(run),
                "STUB_LOG": str(t["log"]), "AGC_SLEEP_INHIBITED": "1", "AGC_TESTNET_SESSION": "agc-testnet"})
    env.update(extra_env or {})
    return subprocess.run(["bash", str(t["scripts"] / "up.sh"), *args], capture_output=True, text=True, env=env, timeout=120)


def normalise(text: str, base: Path) -> str:
    text = text.replace(str(base), "<T>")
    text = re.sub(r'"(agc_node_sha256|monerod_sha256)": "[0-9a-f]{64}"', r'"\1": "<sha>"', text)
    text = re.sub(r"^\[\d\d:\d\d:\d\d\] ", "[time] ", text, flags=re.M)
    return text


def snapshot(base: Path, run: Path, log: Path, cp: subprocess.CompletedProcess) -> dict:
    snap = {"rc": cp.returncode, "stdout": normalise(cp.stdout, base), "stderr": normalise(cp.stderr, base)}
    for f in sorted([run / "monerod.sh", run / "testnet.json", *run.glob("node*/start.sh")]):
        snap[str(f.relative_to(run))] = normalise(f.read_text(), base)
    snap["stub_calls"] = normalise(log.read_text(), base).splitlines() if log.exists() else []
    return snap


class DefaultPathUnchanged(unittest.TestCase):
    ARGS = ["--nodes", "3", "--force", "--miners", "0,2", "--prune", "1"]

    def test_up_sh_without_host_plan_matches_the_golden_record(self):
        with tempfile.TemporaryDirectory() as d:
            base = Path(d)
            cp = run_up(base, self.ARGS)
            self.assertEqual(cp.returncode, 0, cp.stderr)
            snap = snapshot(base, base / "run", base / "stub.log", cp)
        if os.environ.get("AGC_REGEN_GOLDEN") == "1":
            GOLDEN.write_text(json.dumps(snap, indent=1, sort_keys=True) + "\n")
        # Story 19.17a: a default network carries no trace of the free-difficulty profile (its absence is what keeps the golden record byte-identical).
        for k, v in snap.items():
            self.assertNotIn("AGC_LOCALNET_FREE_DIFFICULTY", str(v), k)
            self.assertNotIn("free_difficulty", str(v), k)
        golden = json.loads(GOLDEN.read_text())
        self.assertEqual(sorted(snap), sorted(golden))
        for k in golden:
            self.assertEqual(snap[k], golden[k], f"{k} differs from the pre-host-plan golden record")

    def test_the_default_path_makes_no_ssh_call_and_starts_no_shaper(self):
        with tempfile.TemporaryDirectory() as d:
            base = Path(d)
            cp = run_up(base, self.ARGS)
            self.assertEqual(cp.returncode, 0, cp.stderr)
            calls = (base / "stub.log").read_text()
            self.assertNotIn("ssh ", calls)
            self.assertNotIn("link_shaper", calls)
            self.assertFalse((base / "run" / "hostplan.json").exists())


class SlowNodeProfile(unittest.TestCase):
    """Story 16.32 T1: `--slow-node N` starts those nodes with RandomX without JIT and a CPU limit, and writes both into start.sh and testnet.json."""
    ARGS = ["--nodes", "3", "--force", "--miners", "0,2", "--prune", "1", "--slow-node", "2"]

    def test_slow_node_gets_the_switch_and_the_limit_in_its_start_script_and_metadata(self):
        with tempfile.TemporaryDirectory() as d:
            base = Path(d)
            cp = run_up(base, self.ARGS)
            self.assertEqual(cp.returncode, 0, cp.stderr + cp.stdout)
            run = base / "run"
            slow, fast = (run / "node2" / "start.sh").read_text(), (run / "node1" / "start.sh").read_text()
            self.assertIn("export AGC_RANDOMX_NO_JIT=1", slow)
            self.assertRegex(slow, r"exec taskset -c \d+ ")
            self.assertNotIn("AGC_RANDOMX_NO_JIT", fast)
            self.assertNotIn("taskset", fast)
            tj = json.loads((run / "testnet.json").read_text())
            self.assertEqual([n["i"] for n in tj["slow_nodes"]], [2])
            self.assertFalse(tj["slow_nodes"][0]["randomx_jit"])
            self.assertIn("taskset", tj["slow_nodes"][0]["cpu_limit"])
            self.assertIn("ESTIMATE", tj["slow_nodes"][0]["slowdown_factor"])
            self.assertFalse(tj["width_preset"])

    def test_a_cpu_quota_uses_systemd_run(self):
        with tempfile.TemporaryDirectory() as d:
            base = Path(d)
            stubs = base / "stubs"
            cp = run_up(base, self.ARGS, {"AGC_SLOW_CPUQUOTA": "100"}) if shutil.which("systemd-run") else None
            if cp is None:
                self.skipTest("no systemd-run on this machine")
            self.assertEqual(cp.returncode, 0, cp.stderr + cp.stdout)
            self.assertIn("exec systemd-run --user --scope -q -p CPUQuota=100% ", (base / "run" / "node2" / "start.sh").read_text())

    def test_a_node_that_does_not_exist_is_refused(self):
        with tempfile.TemporaryDirectory() as d:
            cp = run_up(Path(d), ["--nodes", "3", "--force", "--slow-node", "7"])
            self.assertNotEqual(cp.returncode, 0)
            self.assertIn("--slow-node '7' is not a node index", cp.stderr)

    def test_the_width_preset_asked_for_but_not_in_the_binary_is_refused(self):
        with tempfile.TemporaryDirectory() as d:
            cp = run_up(Path(d), ["--nodes", "3", "--force"], {"AGC_LOCALNET_WIDTH_PRESET": "1"})
            self.assertNotEqual(cp.returncode, 0)
            self.assertIn("localnet-width-preset", cp.stderr)

    def test_the_width_preset_in_the_binary_is_recorded_and_carried_into_start_sh(self):
        with tempfile.TemporaryDirectory() as d:
            base = Path(d)
            make_tree(base)
            with open(base / "bin" / "agc_node", "ab") as f:
                f.write(b"\nAGC-LOCALNET-WIDTH-PRESET-v1-NOT-FOR-RELEASE\n")
            cp = run_up(base, ["--nodes", "3", "--force", "--slow-node", "2"], {"AGC_LOCALNET_WIDTH_PRESET": "1"})
            self.assertEqual(cp.returncode, 0, cp.stderr + cp.stdout)
            tj = json.loads((base / "run" / "testnet.json").read_text())
            self.assertTrue(tj["width_preset"])
            self.assertEqual(tj["width_preset_binary"], "on")
            self.assertIn("export AGC_LOCALNET_WIDTH_PRESET=1", (base / "run" / "node0" / "start.sh").read_text())

    # Story 4.8 (D-826 §1 (i)): the scaled sync message, the same two rules as the width preset.
    def test_story_4_8_small_sync_asked_for_but_not_in_the_binary_is_refused(self):
        with tempfile.TemporaryDirectory() as d:
            cp = run_up(Path(d), ["--nodes", "3", "--force"], {"AGC_LOCALNET_ONE_MESSAGE_LIMIT": "1048576"})
            self.assertNotEqual(cp.returncode, 0)
            self.assertIn("localnet-small-sync-message", cp.stderr)

    def test_story_4_8_small_sync_in_the_binary_is_carried_into_start_sh(self):
        with tempfile.TemporaryDirectory() as d:
            base = Path(d)
            make_tree(base)
            with open(base / "bin" / "agc_node", "ab") as f:
                f.write(b"\nAGC-LOCALNET-SMALL-SYNC-MESSAGE-v1-NOT-FOR-RELEASE\n")
            cp = run_up(base, ["--nodes", "3", "--force"], {"AGC_LOCALNET_ONE_MESSAGE_LIMIT": "1048576"})
            self.assertEqual(cp.returncode, 0, cp.stderr + cp.stdout)
            start = (base / "run" / "node0" / "start.sh").read_text()
            self.assertIn("export AGC_LOCALNET_ONE_MESSAGE_LIMIT=1048576", start)
            self.assertNotIn("AGC_LOCALNET_PIECE_BYTES", start, "the piece stays the real one unless asked")

    # Story 19.17a (DW-2191): Story 19.13b's free-difficulty profile, the same two rules as the small sync message.
    def test_story_19_17_free_difficulty_asked_for_but_not_in_the_binary_is_refused(self):
        with tempfile.TemporaryDirectory() as d:
            cp = run_up(Path(d), ["--nodes", "3", "--force"], {"AGC_LOCALNET_FREE_DIFFICULTY": "1"})
            self.assertNotEqual(cp.returncode, 0)
            self.assertIn("localnet-free-difficulty", cp.stderr)
            self.assertFalse((Path(d) / "run" / "node0" / "start.sh").exists(), "refused before any node's start.sh is written")

    def test_story_19_17_free_difficulty_in_the_binary_is_carried_into_every_start_sh_and_recorded(self):
        with tempfile.TemporaryDirectory() as d:
            base = Path(d)
            make_tree(base)
            with open(base / "bin" / "agc_node", "ab") as f:
                f.write(b"\nAGC-LOCALNET-FREE-DIFFICULTY-v1-NOT-FOR-RELEASE\n")
            cp = run_up(base, ["--nodes", "3", "--force"], {"AGC_LOCALNET_FREE_DIFFICULTY": "1"})
            self.assertEqual(cp.returncode, 0, cp.stderr + cp.stdout)
            for i in range(3):
                self.assertIn("export AGC_LOCALNET_FREE_DIFFICULTY=1", (base / "run" / f"node{i}" / "start.sh").read_text(), f"node{i}")
            self.assertTrue(json.loads((base / "run" / "testnet.json").read_text())["free_difficulty"])
            # a value other than 1 is refused by the script, naming the variable, even with the feature in the binary
            cp = run_up(base, ["--nodes", "3", "--force"], {"AGC_LOCALNET_FREE_DIFFICULTY": "yes"})
            self.assertNotEqual(cp.returncode, 0)
            self.assertIn("AGC_LOCALNET_FREE_DIFFICULTY", cp.stderr)

    def test_story_19_17_free_difficulty_with_a_host_plan_is_refused_not_ignored(self):
        with tempfile.TemporaryDirectory() as d:
            base = Path(d)
            make_tree(base)
            cp = run_up(base, ["--host-plan", str(write_plan(base))], {"AGC_LOCALNET_FREE_DIFFICULTY": "1"})
            self.assertNotEqual(cp.returncode, 0)
            self.assertIn("AGC_LOCALNET_FREE_DIFFICULTY is for the one-host network", cp.stderr)

    def test_story_19_17_free_difficulty_with_mode_addr_is_refused_not_ignored(self):
        with tempfile.TemporaryDirectory() as d:
            base = Path(d)
            make_tree(base)
            cp = run_up(base, ["--mode", "addr", "--nodes", "3"], {"AGC_LOCALNET_FREE_DIFFICULTY": "1"})
            self.assertNotEqual(cp.returncode, 0)
            self.assertIn("AGC_LOCALNET_FREE_DIFFICULTY is for the loopback network", cp.stderr)


# ---- plan mode, against stubs: ssh runs the "remote" command on this machine inside a second tree ----------------------------------------------
def write_plan(base: Path, **over) -> Path:
    plan = {"profile": "HOME", "monerod_host": "main", "hosts": [
        {"name": "main", "lan": "127.0.0.1", "local": True, "base_port": 38100, "nodes": [0, 1]},
        {"name": "server", "lan": "127.0.0.2", "ssh": "server", "repo": str(base / "remote"), "run": str(base / "remote" / "run"),
         "base_port": 39100, "nodes": [2, 3]}]}
    plan.update(over)
    path = base / "plan.json"
    path.write_text(json.dumps(plan))
    return path


class PlanMode(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.base = Path(self.tmp.name)
        make_tree(self.base)
        make_tree(self.base, self.base / "remote")

    def tearDown(self):
        pids = Path(str(self.base / "stub.log") + ".pids")
        if pids.exists():
            for pid in pids.read_text().split():
                subprocess.run(["pkill", "-TERM", "-P", pid], capture_output=True)
                subprocess.run(["kill", "-TERM", pid], capture_output=True)
        subprocess.run(["pkill", "-f", f"link_shaper.py.*{self.base}"], capture_output=True)
        self.tmp.cleanup()

    def up(self, plan: Path, *extra):
        return run_up(self.base, ["--host-plan", str(plan), "--miners", "0,2", "--prune", "1,3", *extra],
                      {"AGC_TESTNET_RUN": str(self.base / "run")})

    def test_a_plan_run_writes_both_halves_and_records_the_plan(self):
        cp = self.up(write_plan(self.base))
        self.assertEqual(cp.returncode, 0, cp.stdout + cp.stderr)
        run, rrun = self.base / "run", self.base / "remote" / "run"
        tj = json.loads((run / "testnet.json").read_text())
        self.assertEqual([(n["i"], n["host"]) for n in tj["node"]], [(0, "main"), (1, "main"), (2, "server"), (3, "server")])
        self.assertEqual(tj["profile"], "HOME")
        self.assertEqual(tj["miners"], [0, 2])
        self.assertEqual(len({n["pk"] for n in tj["node"]}), 4)
        self.assertEqual(tj["node"][2]["dir"], str(rrun / "node2"))
        # node 2 is on server: p2p advertised on its LAN address at the shaper port, REAL listener on 127.0.0.1 +3, gRPC and HTTP on 127.0.0.1
        start2 = (rrun / "node2" / "start.sh").read_text()
        self.assertIn("public_addresses=/ip4/127.0.0.2/tcp/39220", start2)
        self.assertIn("listener_address=/ip4/127.0.0.1/tcp/39223", start2)
        self.assertIn("--grpc-address /ip4/127.0.0.1/tcp/39221", start2)
        self.assertIn("http_wallet_query_service.listen_ip=127.0.0.1", start2)
        # seeds across hosts: node 2 seeds from node 0 at ITS public (shaper) address; node 0 has no seed
        pk0 = tj["node"][0]["pk"]
        self.assertIn(f"peer_seeds={pk0}::/ip4/127.0.0.1/tcp/38200", start2.replace("'", "").replace("\\", ""))
        self.assertNotIn("peer_seeds", (run / "node0" / "start.sh").read_text())
        self.assertIn("--prune-proofs", (rrun / "node3" / "start.sh").read_text())
        self.assertNotIn("--prune-proofs", (rrun / "node2" / "start.sh").read_text())
        # the shaper fronts only the nodes of ITS host, with the plan's profile
        sh = (rrun / "shaper.sh").read_text()
        self.assertIn("--profile HOME", sh)
        self.assertIn("127.0.0.2:39220=127.0.0.1:39223", sh)
        self.assertNotIn("38200", sh)
        # the remote half was driven over ssh, init before start, and only the local half carries monerod
        calls = (self.base / "stub.log").read_text()
        self.assertRegex(calls, r"--host-part server --phase init")
        self.assertLess(calls.index("--phase init"), calls.index("--phase start"))
        self.assertTrue((run / "hostplan.coordinator").exists())
        self.assertFalse((rrun / "hostplan.coordinator").exists())
        self.assertTrue((run / "monerod.sh").exists())
        self.assertFalse((rrun / "monerod.sh").exists())
        self.assertEqual(json.loads((rrun / "shaper-server.json").read_text())["state"], "running")

    def test_down_stops_the_other_host_too_only_from_the_coordinator(self):
        cp = self.up(write_plan(self.base))
        self.assertEqual(cp.returncode, 0, cp.stdout + cp.stderr)
        log = self.base / "stub.log"
        log.write_text("")
        env = dict(os.environ, PATH=f"{self.base / 'stubs'}:{os.environ['PATH']}", STUB_LOG=str(log), AGC_TESTNET_RUN=str(self.base / "run"), AGC_SLEEP_INHIBITED="1")
        cp = subprocess.run(["bash", str(self.base / "testnet" / "scripts" / "down.sh")], capture_output=True, text=True, env=env, timeout=60)
        self.assertEqual(cp.returncode, 0, cp.stderr)
        self.assertRegex(log.read_text(), r"ssh .*server .*down\.sh --quiet")
        # the remote half's own down.sh has no coordinator file: it must not ssh onward
        log.write_text("")
        env["AGC_TESTNET_RUN"] = str(self.base / "remote" / "run")
        cp = subprocess.run(["bash", str(self.base / "remote" / "testnet" / "scripts" / "down.sh")], capture_output=True, text=True, env=env, timeout=60)
        self.assertEqual(cp.returncode, 0, cp.stderr)
        self.assertNotIn("ssh ", log.read_text())

    def test_hosts_on_different_commits_are_refused_by_name(self):
        for root, msg in ((self.base, "one"), (self.base / "remote", "two")):
            subprocess.run(["git", "init", "-q"], cwd=root, check=True)
            subprocess.run(["git", "-c", "user.email=t@t", "-c", "user.name=t", "commit", "-q", "--allow-empty", "-m", msg], cwd=root, check=True)
        cp = self.up(write_plan(self.base))
        self.assertNotEqual(cp.returncode, 0)
        self.assertIn("must run the same commit", cp.stderr)

    def test_a_plan_with_two_nodes_on_one_port_of_one_machine_is_refused(self):
        plan = write_plan(self.base)
        d = json.loads(plan.read_text())
        d["hosts"][1]["lan"] = "127.0.0.1"
        d["hosts"][1]["base_port"] = 38090                  # the same machine: node 2 of this host (38090+100+20) IS node 1 of main (38100+100+10)
        plan.write_text(json.dumps(d))
        cp = self.up(plan)
        self.assertNotEqual(cp.returncode, 0)
        self.assertIn("used twice", cp.stderr)
        self.assertFalse((self.base / "run" / "testnet.json").exists())

    def test_nodes_that_disagree_with_the_plan_are_refused(self):
        cp = self.up(write_plan(self.base), "--nodes", "7")
        self.assertNotEqual(cp.returncode, 0)
        self.assertIn("the plan decides", cp.stderr)

    def test_host_part_without_a_plan_is_refused(self):
        cp = run_up(self.base, ["--host-part", "server"], {})
        self.assertNotEqual(cp.returncode, 0)
        self.assertIn("belong to --host-plan", cp.stderr)


if __name__ == "__main__":
    unittest.main()
