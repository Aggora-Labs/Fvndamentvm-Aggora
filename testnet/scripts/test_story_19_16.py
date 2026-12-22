#!/usr/bin/env python3
"""Story 19.16 (D-834): the offline self-test of the run's tooling. No network: every fetch is given a local file, every relay talks to a local server.

    python3 testnet/scripts/test_story_19_16.py

- fetch_p2pool_bin.sh and fetch_xmrig.sh: a junk file, a file of the pinned size with another hash, a fabricated tarball under a fixture pin file
  (accepted), the same tarball under the real pins (refused), a tarball whose hash is pinned but whose binary is not (refused), a wrong override
  binary (refused); each refusal names the pin, and nothing is written outside the cache.
- p2pool_real_report.py: recorded fixtures (a made-up monerod answer, made-up logs) give every count; a log with no found block gives 0, not an error.
- p2pool_real_relay.py: the tap passes bytes through and logs the node's error object; the netflag relay rewrites get_info's flags and nothing else.
"""
import gzip
import hashlib
import http.server
import io
import json
import os
import socket
import subprocess
import sys
import tarfile
import tempfile
import threading
import time
import unittest
import urllib.error
import urllib.request

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.abspath(os.path.join(HERE, "..", ".."))
sys.path.insert(0, HERE)
import p2pool_real_report as report  # noqa: E402


def pins():
    out = {}
    with open(os.path.join(REPO, "toolchain", "pins.env"), encoding="utf-8") as f:
        for line in f:
            line = line.strip()
            if line and not line.startswith("#") and "=" in line:
                k, v = line.split("=", 1)
                out[k] = v
    return out


def sha(path_or_bytes):
    if isinstance(path_or_bytes, bytes):
        return hashlib.sha256(path_or_bytes).hexdigest()
    with open(path_or_bytes, "rb") as f:
        return hashlib.sha256(f.read()).hexdigest()


def make_tarball(path, top, name, script):
    """A tar.gz holding top/name, an executable shell script."""
    data = script.encode()
    with tarfile.open(path, "w:gz") as t:
        d = tarfile.TarInfo(top)
        d.type, d.mode = tarfile.DIRTYPE, 0o755
        t.addfile(d)
        f = tarfile.TarInfo(f"{top}/{name}")
        f.size, f.mode = len(data), 0o755
        t.addfile(f, io.BytesIO(data))
    return sha(data)


FETCHERS = {
    # script, the binary's name, the tarball override, the binary override, its pin variables, what the fake binary prints for --version
    "p2pool": ("fetch_p2pool_bin.sh", "p2pool", "P2POOL_BIN_TARBALL", "P2POOL_BIN", "P2POOL_BIN", "P2Pool v4.18.1 (fake, test_story_19_16)", "P2POOL_VERSION=v4.18.1"),
    "xmrig": ("fetch_xmrig.sh", "xmrig", "XMRIG_TARBALL", "XMRIG", "XMRIG", "XMRig 6.27.0", "XMRIG_VERSION=v6.27.0"),
}


class FetcherTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.mkdtemp(prefix="agc-19-16-")
        self.cache = os.path.join(self.tmp, "cache")
        self.home = os.path.join(self.tmp, "home")
        self.tmpdir = os.path.join(self.tmp, "tmpdir")
        for d in (self.cache, self.home, self.tmpdir):
            os.makedirs(d)
        self.git_before = self.git_status()

    def tearDown(self):
        subprocess.run(["rm", "-rf", self.tmp], check=False)

    def git_status(self):
        r = subprocess.run(["git", "-C", REPO, "status", "--porcelain", "--", "testnet", "toolchain"], capture_output=True, text=True)
        return r.stdout

    def run_fetch(self, kind, extra_env):
        script = FETCHERS[kind][0]
        env = {"PATH": os.environ["PATH"], "HOME": self.home, "TMPDIR": self.tmpdir, "AGC_TESTNET_CACHE": self.cache, "LANG": "C"}
        env.update(extra_env)
        return subprocess.run(["bash", os.path.join(HERE, script)], env=env, capture_output=True, text=True, timeout=120)

    def assert_nothing_outside_cache(self):
        self.assertEqual(os.listdir(self.home), [], "a fetcher wrote into HOME")
        self.assertEqual(os.listdir(self.tmpdir), [], "a fetcher wrote into TMPDIR")
        self.assertEqual([f for f in os.listdir(self.cache) if f.startswith(".fetch")], [], "a fetcher left its scratch directory")
        self.assertEqual(self.git_status(), self.git_before, "a fetcher changed the repository")

    def assert_refused(self, r, pin):
        self.assertNotEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertIn(pin, r.stderr, "the refusal must name the pin")
        self.assertEqual(r.stdout.strip(), "", "a refusal prints no path")
        self.assert_nothing_outside_cache()

    def fixture_pins(self, kind, tar_sha, bin_sha):
        p = pins()
        prefix = FETCHERS[kind][4]
        path = os.path.join(self.tmp, f"{kind}.pins.env")
        with open(path, "w") as f:
            f.write(FETCHERS[kind][6] + "\n")
            if kind == "p2pool":
                f.write(f"P2POOL_BIN_TARBALL_NAME=fake.tar.gz\nP2POOL_BIN_TARBALL_SHA256={tar_sha}\nP2POOL_BIN_URL=http://127.0.0.1:9/never\nP2POOL_BIN_SHA256={bin_sha}\n")
            else:
                f.write(f"XMRIG_TARBALL_NAME=fake.tar.gz\nXMRIG_TARBALL_SHA256={tar_sha}\nXMRIG_URL=http://127.0.0.1:9/never\nXMRIG_SHA256={bin_sha}\n")
        self.assertTrue(p.get(prefix + "_SHA256"), f"toolchain/pins.env has no {prefix}_SHA256")
        return path

    def test_each_fetcher(self):
        p = pins()
        for kind, (script, name, tar_var, bin_var, prefix, version, _vline) in FETCHERS.items():
            with self.subTest(kind=kind):
                tar_pin = p[(prefix + "_TARBALL_SHA256") if kind == "p2pool" else "XMRIG_TARBALL_SHA256"]
                # 1. a junk file is refused, naming the pin
                junk = os.path.join(self.tmp, f"{kind}-junk.tar.gz")
                with open(junk, "wb") as f:
                    f.write(b"not a tarball\n")
                self.assert_refused(self.run_fetch(kind, {tar_var: junk}), tar_pin)
                # 2. a file of the pinned tarball's size with another hash is refused the same way
                size = 4_869_207 if kind == "p2pool" else 3_931_027
                same = os.path.join(self.tmp, f"{kind}-samesize.tar.gz")
                with open(same, "wb") as f:
                    f.write(b"\0" * size)
                self.assert_refused(self.run_fetch(kind, {tar_var: same}), tar_pin)
                # 3. a fabricated tarball is accepted only under a fixture pin file that pins its hash and its binary's hash
                fake = os.path.join(self.tmp, f"{kind}-fake.tar.gz")
                bin_sha = make_tarball(fake, f"{kind}-fake", name, f"#!/bin/sh\necho '{version}'\n")
                fixture = self.fixture_pins(kind, sha(fake), bin_sha)
                r = self.run_fetch(kind, {tar_var: fake, "PINS_FILE": fixture})
                self.assertEqual(r.returncode, 0, r.stderr)
                path = r.stdout.strip()
                self.assertTrue(path.startswith(self.cache + "/"), path)
                self.assertEqual(sha(path), bin_sha)
                self.assert_nothing_outside_cache()
                # ... and a second call is a cache hit, re-hashed
                r2 = self.run_fetch(kind, {"PINS_FILE": fixture})
                self.assertEqual((r2.returncode, r2.stdout.strip()), (0, path), r2.stderr)
                # ... and a binary changed in the cache is not a hit: with no network and no override the call fails, it never trusts the marker
                with open(path, "a") as f:
                    f.write("# changed\n")
                r3 = self.run_fetch(kind, {"PINS_FILE": fixture})
                self.assertNotEqual(r3.returncode, 0)
                # 4. the same fabricated tarball under the REAL pins is refused, naming the real pin
                self.assert_refused(self.run_fetch(kind, {tar_var: fake}), tar_pin)
                # 5. a tarball whose hash is pinned but whose binary is not the pinned binary is refused, naming the binary's pin
                fixture_bad_bin = self.fixture_pins(kind, sha(fake), "0" * 64)
                subprocess.run(["rm", "-rf", self.cache + "/" + os.listdir(self.cache)[0]], check=False)
                self.assert_refused(self.run_fetch(kind, {tar_var: fake, "PINS_FILE": fixture_bad_bin}), "0" * 64)
                # 6. an override binary that is not the pinned one is refused, naming the pin
                bogus = os.path.join(self.tmp, f"{kind}-bogus")
                with open(bogus, "w") as f:
                    f.write("#!/bin/sh\n")
                os.chmod(bogus, 0o755)
                self.assert_refused(self.run_fetch(kind, {bin_var: bogus}), p[prefix + "_SHA256"])
                subprocess.run(["rm", "-rf", self.cache], check=False)
                os.makedirs(self.cache)


# ---- the report ----------------------------------------------------------------------------------------------------------------------------

P2LOG = """2026-12-11 17:00:00.0001 P2Pool started
2026-12-11 17:00:10.1000 StratumServer client 127.0.0.1:5000 found a mainchain block at height 5, submitting it
NOTICE  2026-12-11 17:00:10.1001 StratumServer client 127.0.0.1:5000 found an aux block for chain_id ab12, diff 1, submitting it
2026-12-11 17:00:10.2000 P2Pool submit_block: height = 5, template id = 1, nonce = 2, extra_nonce = 3, mm_root = x
NOTICE  2026-12-11 17:00:10.3000 P2Pool submit_block: BLOCK ACCEPTED at height 5 and difficulty = 1500
2026-12-11 17:00:10.4000 MergeMiningClientJSON_RPC merge_mining_submit_solution to 127.0.0.1:28714: accepted
2026-12-11 17:00:20.0000 StratumServer client 127.0.0.1:5000 found an aux block for chain_id ab12, diff 1, submitting it
2026-12-11 17:00:20.1000 MergeMiningClientJSON_RPC merge_mining_submit_solution to 127.0.0.1:28714: accepted
2026-12-11 17:00:21.0000 StratumServer client 127.0.0.1:5000 found an aux block for chain_id ab12, diff 1, submitting it
2026-12-11 17:00:21.1000 MergeMiningClientJSON_RPC merge_mining_submit_solution to 127.0.0.1:28714 failed: an unknown error occurred
2026-12-11 17:00:30.0000 StratumServer client 127.0.0.1:5000 found a mainchain block at height 6, submitting it
2026-12-11 17:00:30.0001 P2Pool submit_block: daemon returned error: 'Block not accepted', template id = 4, nonce = 1, extra_nonce = 1, mm_root = y
"""
NODELOG = """2026-12-11 17:00:10.35 [agc::merge_mining_rpc] [,] INFO  merge-mined block accepted from P2Pool: height 1, block %s, aux_hash 0011223344556677.. // x.rs:1
2026-12-11 17:00:20.15 [agc::merge_mining_rpc] [,] INFO  merge-mined block accepted from P2Pool: height 2, block %s, aux_hash 1011223344556677.. // x.rs:1
2026-12-11 17:00:21.15 [agc::merge_mining_rpc] [,] WARN  the node refused a solution for height 3 (pow): the proof of work is below the target // x.rs:2
""" % ("a" * 64, "b" * 64)
TAP = [
    {"t": 1, "method": "merge_mining_get_chain_id", "chain_id": "ab12"},
    {"t": 2, "method": "merge_mining_get_aux_block", "address_len": 9, "aux_diff": 1, "aux_height": 1},
    {"t": 3, "method": "merge_mining_submit_solution", "status": "accepted"},
    {"t": 4, "method": "merge_mining_submit_solution", "status": "accepted"},
    {"t": 5, "method": "merge_mining_submit_solution", "error": {"code": -32004, "message": "the node refused the block (pow): below"}},
    {"t": 6, "method": "merge_mining_submit_solution", "error": {"code": -32003, "message": "the template's parent is no longer the tip"}},
    {"t": 7, "method": "merge_mining_get_aux_block", "address_len": 0, "error": {"code": -32602, "message": "the address label is empty"}},
]


class ReportTests(unittest.TestCase):
    def setUp(self):
        self.res = tempfile.mkdtemp(prefix="agc-19-16-report-")
        self.run_dir = os.path.join(self.res, "step2", "run")
        os.makedirs(os.path.join(self.run_dir, "final"))

    def tearDown(self):
        subprocess.run(["rm", "-rf", self.res], check=False)

    def write(self, rel, text):
        with open(os.path.join(self.run_dir, rel), "w") as f:
            f.write(text)

    def fixture(self, p2log=P2LOG, nodelog=NODELOG, rung="5 regtest-netflag-relay", tip_h=2, mon_end=6):
        self.write("meta.json", json.dumps({"command": "x", "rung": rung, "monero_chain": "regtest", "stop_reason": "test", "start": "a", "end": "b",
                                            "versions": {"repo_head": "deadbeef", "p2pool_version": "P2Pool v4.18.1"}}))
        series = [{"t": 1000, "monerod": {"height": 5, "difficulty": 1}, "aux_diff": 1},
                  {"t": 2000, "monerod": {"height": 5, "difficulty": 900}, "aux_diff": 1},
                  {"t": 4700, "monerod": {"height": 6, "difficulty": 1500}, "aux_diff": 2}]
        self.write("series.jsonl", "\n".join(json.dumps(s) for s in series) + "\n")
        self.write("p2pool.log", p2log)
        self.write("agc-node-merge-mining.log", nodelog)
        self.write("tap.jsonl", "\n".join(json.dumps(t) for t in TAP) + "\n")
        self.write("final/monerod_get_info.json", json.dumps({"result": {"height": mon_end, "difficulty": 1500}}))
        self.write("final/monerod_headers.json", "[]")
        self.write("final/agc_tip.json", json.dumps({"agc": True, "has_tip": True, "height": tip_h, "hash": "b" * 64}))

    def test_every_count(self):
        self.fixture()
        b = report.build(self.res)
        self.assertEqual(b["mon_acc"], 1)
        self.assertEqual((b["start_h"], b["end_h"], b["mon_delta"]), (5, 6, 1))
        self.assertEqual(b["monero_heights_held"], 1)
        self.assertEqual(len(b["p2"]["main_found"]), 2)
        self.assertEqual(b["p2"]["monero_refused"], ["Block not accepted"])
        self.assertEqual((b["p2"]["aux_also_monero"], b["p2"]["aux_only"]), (1, 2))
        self.assertEqual(b["p2"]["aux_submit_ok"]["accepted"], 2)
        self.assertEqual(b["p2"]["aux_submit_failed"]["an unknown error occurred"], 1)
        self.assertEqual(b["agc_acc"], 2)
        self.assertEqual(b["tip_h"], 2)
        self.assertEqual([r["class"] for r in b["node"]["refused"]], ["pow"])
        self.assertEqual(b["tap"]["submit_accepted"], 2)
        self.assertEqual(sorted(b["tap"]["errors"]), [-32602, -32004, -32003])
        self.assertEqual(b["tap"]["label_lengths"], {9: 1, 0: 1})
        self.assertEqual(b["monero_diff"], (1, 1500, 1500, True))   # the one-hour reading is the first sample at least 3,600 s after the start
        v = report.verdict(b)
        self.assertTrue(v.startswith("EACH CHAIN ACCEPTED ITS OWN"), v)
        self.assertIn("NOT the spec's configuration", v)
        text = report.render(self.res, b)
        self.assertIn("| Monero blocks accepted by monerod (P2Pool's `BLOCK ACCEPTED` lines) | 1 |", text)
        self.assertIn("| -32004 | 1 |", text)

    def test_the_long_form_facts(self):
        """T5: the templates' outputs and weight, the submit sizes, the refresh-to-accept time, and the long-label minute kept apart from the run."""
        import calendar, time
        tpl = calendar.timegm(time.strptime("2026-12-11 17:00:10", "%Y-%m-%d %H:%M:%S"))
        log = ("NOTICE  2026-12-11 17:00:10.0000 BlockTemplate final reward = 35.1 XMR, weight = 123, outputs = 1, 0 of 0 transactions included\n"
               "NOTICE  2026-12-11 17:00:11.0000 BlockTemplate final reward = 35.1 XMR, weight = 167, outputs = 2, 0 of 0 transactions included\n") + P2LOG
        self.fixture(p2log=log)
        tap = [dict(TAP[2], t=tpl + 0.5, req_bytes=829), dict(TAP[3], t=tpl + 3.0, req_bytes=831)] + TAP[4:6]
        self.write("tap.jsonl", "\n".join(json.dumps(t) for t in tap) + "\n")
        self.write("tap-longlabel.jsonl", json.dumps(TAP[6]) + "\n")
        self.write("long_label.json", json.dumps({"label_chars": 1186}))
        b = report.build(self.res)
        self.assertEqual([(t["outputs"], t["weight"]) for t in b["p2"]["templates"]], [(1, 123), (2, 167)])
        self.assertEqual(b["submit_bytes"], [829, 831])
        self.assertEqual([round(x, 3) for x in b["latencies"]], [0.5, 2.0])
        self.assertNotIn(-32602, b["tap"]["errors"])                  # the long-label minute is not the run's
        self.assertEqual(b["long_label"]["tap"]["label_lengths"], {0: 1})
        text = report.render(self.res, b)
        self.assertIn("outputs per coinbase {1: 1, 2: 1}", text)
        self.assertIn("1,186-character pair address", text)
        self.assertIn("(`-32003`): 1 answered so", text)

    def test_each_gap_is_named_in_the_verdict(self):
        """A verdict with a missing observation never reads as the clean one."""
        self.fixture()
        clean = report.verdict(report.build(self.res))
        self.assertTrue(clean.startswith("EACH CHAIN ACCEPTED ITS OWN (") and clean.endswith("netflag relay)."), clean)
        cases = [
            (lambda b: b["p2"].__setitem__("aux_only", 0), "with gaps: no AGC block came from a share that was not a Monero block"),
            (lambda b: b["p2"].__setitem__("aux_also_monero", 0), "with gaps: no Monero block also met AGC's difficulty"),
            (lambda b: b.__setitem__("monero_diff", (5, 5, 5, False)), "with gaps: monerod's difficulty did not move across the three readings"),
            (lambda b: b.__setitem__("mon_delta", b["mon_acc"] + 1), "NOT SHOWN"),
        ]
        for mutate, want in cases:
            b = report.build(self.res)
            mutate(b)
            v = report.verdict(b)
            self.assertIn(want, v)
            self.assertNotEqual(v, clean)
        b = report.build(self.res)
        b["mon_delta"] = b["mon_acc"] + 1
        self.assertIn("monerod's height moved by", report.verdict(b))

    def test_spec_rung_says_nothing_about_a_relay(self):
        self.fixture(rung="1 regtest-mainnet-addr")
        self.assertNotIn("relay", report.verdict(report.build(self.res)))

    def test_dw_2325_a_relay_error_in_the_tap_is_a_gap_in_the_verdict(self):
        self.fixture()
        b = report.build(self.res)
        b["tap"]["relay_errors"] = 2
        self.assertIn("could not reach its upstream 2 time(s)", report.verdict(b))

    def test_dw_2324_the_counts_follow_the_accepted_blocks_and_the_chain_is_continuous(self):
        """Vikram V19.16-1..3: a refused duplicate share is not an AGC block; the aux split must add up to what the node accepted; heights run 1..N
        and the tip is the last accepted block."""
        self.fixture()
        b = report.build(self.res)
        self.assertEqual(b["aux_duplicates"], 1)      # the fixture's one "an unknown error occurred" submit
        self.assertEqual(b["aux_only_accepted"], b["p2"]["aux_only"] - 1)
        self.assertTrue(b["heights_consecutive"])
        clean = report.verdict(b)
        # a failed submit that is NOT taken off the split: it no longer adds up to what the node accepted
        b2 = report.build(self.res)
        b2["aux_only_accepted"] = b2["p2"]["aux_only"]
        self.assertIn("do not add up", report.verdict(b2))
        # heights with a gap, a tip that is not the last accepted block, a pairing count that differs from monerod's accepted count
        for mutate, want in ((lambda x: x.__setitem__("heights_consecutive", False), "not 1, 2, 3"),
                             (lambda x: x.__setitem__("tip_is_last_accepted", False), "tip hash is not the last accepted"),
                             (lambda x: x["p2"].__setitem__("aux_also_monero", x["p2"]["aux_also_monero"] + 1), "by log time, not by hash")):
            x = report.build(self.res)
            mutate(x)
            v = report.verdict(x)
            self.assertIn(want, v)
            self.assertNotEqual(v, clean)
        self.assertIn("NOT by block hash", report.render(self.res, b))

    def test_a_log_with_no_found_block_gives_zero(self):
        self.fixture(p2log="2026-12-11 17:00:00.0001 P2Pool started\n", nodelog="", tip_h=0, mon_end=5)
        b = report.build(self.res)
        self.assertEqual((b["mon_acc"], b["agc_acc"], b["p2"]["aux_only"], b["p2"]["aux_also_monero"], len(b["p2"]["main_found"])), (0, 0, 0, 0, 0))
        self.assertEqual(b["mon_delta"], 0)
        self.assertTrue(report.verdict(b).startswith("NOT SHOWN"))
        report.render(self.res, b)

    def test_a_count_that_does_not_match_the_chain_is_not_shown(self):
        self.fixture(tip_h=7)
        self.assertTrue(report.verdict(report.build(self.res)).startswith("NOT SHOWN"))

    def test_missing_files_and_no_rung(self):
        subprocess.run(["rm", "-rf", self.run_dir], check=False)
        os.makedirs(self.run_dir)
        self.write("meta.json", json.dumps({"rung": None, "stop_reason": "no rung started"}))
        b = report.build(self.res)
        self.assertIn("never started its merge-mining client", report.verdict(b))
        report.render(self.res, b)

    def test_a_gzipped_log_is_read(self):
        self.fixture()
        with gzip.open(os.path.join(self.run_dir, "p2pool.log.gz"), "wt") as f:
            f.write(P2LOG)
        os.remove(os.path.join(self.run_dir, "p2pool.log"))
        self.assertEqual(report.build(self.res)["mon_acc"], 1)


# ---- the relays ----------------------------------------------------------------------------------------------------------------------------

def free_port():
    s = socket.socket()
    s.bind(("127.0.0.1", 0))
    p = s.getsockname()[1]
    s.close()
    return p


class Upstream(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *_a):
        pass

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        m = body.get("method")
        if m == "get_info":
            resp = {"jsonrpc": "2.0", "id": "0", "result": {"height": 3, "mainnet": False, "testnet": False, "stagenet": False, "nettype": "fakechain", "difficulty": 7}}
        elif m == "merge_mining_get_aux_block" and not body.get("params", {}).get("address"):
            resp = {"jsonrpc": "2.0", "id": "0", "error": {"code": -32602, "message": "the address label is empty"}}
        elif m == "merge_mining_get_aux_block":
            resp = {"jsonrpc": "2.0", "id": "0", "result": {"aux_blob": "00" * 72, "aux_diff": 3, "aux_hash": "cd" * 32, "aux_height": 9}}
        elif m == "merge_mining_submit_solution":
            resp = {"jsonrpc": "2.0", "id": "0", "result": {"status": "accepted"}}
        else:
            resp = {"jsonrpc": "2.0", "id": "0", "result": {"echo": m}}
        data = json.dumps(resp).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)


class RelayTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.mkdtemp(prefix="agc-19-16-relay-")
        self.up_port = free_port()
        self.up = http.server.ThreadingHTTPServer(("127.0.0.1", self.up_port), Upstream)
        threading.Thread(target=self.up.serve_forever, daemon=True).start()
        self.procs = []

    def tearDown(self):
        for p in self.procs:
            p.terminate()
            p.wait(timeout=10)
        self.up.shutdown()
        self.up.server_close()
        subprocess.run(["rm", "-rf", self.tmp], check=False)

    def relay(self, *args):
        port = free_port()
        log = os.path.join(self.tmp, f"{port}.jsonl")
        p = subprocess.Popen([sys.executable, os.path.join(HERE, "p2pool_real_relay.py"), "--listen-port", str(port), "--upstream-port", str(self.up_port), "--log", log, *args],
                             stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        self.procs.append(p)
        for _ in range(100):
            try:
                socket.create_connection(("127.0.0.1", port), timeout=0.2).close()
                break
            except OSError:
                time.sleep(0.05)
        return port, log

    def call(self, port, method, params=None):
        body = json.dumps({"jsonrpc": "2.0", "id": "0", "method": method, "params": params or {}}).encode()
        req = urllib.request.Request(f"http://127.0.0.1:{port}/json_rpc", data=body, headers={"Content-Type": "application/json"})
        with urllib.request.urlopen(req, timeout=10) as r:
            return json.loads(r.read())

    def log_of(self, log):
        time.sleep(0.1)
        with open(log) as f:
            return [json.loads(x) for x in f if x.strip()]

    def test_tap_passes_through_and_logs_the_error(self):
        port, log = self.relay("--mode", "tap")
        self.assertEqual(self.call(port, "merge_mining_get_chain_id"), {"jsonrpc": "2.0", "id": "0", "result": {"echo": "merge_mining_get_chain_id"}})
        r = self.call(port, "merge_mining_get_aux_block", {"address": "", "aux_hash": "00", "height": 1, "prev_id": "00"})
        self.assertEqual(r["error"]["code"], -32602)
        self.assertEqual(self.call(port, "get_info")["result"]["nettype"], "fakechain", "the tap must not rewrite anything")
        recs = self.log_of(log)
        self.assertEqual([x["method"] for x in recs], ["merge_mining_get_chain_id", "merge_mining_get_aux_block", "get_info"])
        self.assertEqual(recs[1]["error"], {"code": -32602, "message": "the address label is empty"})
        self.assertEqual(recs[1]["address_len"], 0)

    def test_dw_2325_a_chunked_request_is_read_and_forwarded_whole(self):
        port, log = self.relay("--mode", "tap")
        body = json.dumps({"jsonrpc": "2.0", "id": "0", "method": "merge_mining_get_chain_id", "params": {}}).encode()
        raw = (b"POST /json_rpc HTTP/1.1\r\nHost: x\r\nContent-Type: application/json\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n"
               + b"%x\r\n" % 10 + body[:10] + b"\r\n" + b"%x\r\n" % (len(body) - 10) + body[10:] + b"\r\n0\r\n\r\n")
        c = socket.create_connection(("127.0.0.1", port), timeout=10)
        c.sendall(raw)
        got = b""
        while True:
            d = c.recv(65536)
            if not d:
                break
            got += d
        c.close()
        self.assertIn(b'"echo": "merge_mining_get_chain_id"', got, "the chunked body must reach the upstream whole")
        rec = self.log_of(log)[0]
        self.assertEqual((rec["method"], rec["req_bytes"]), ("merge_mining_get_chain_id", len(body)))

    def test_dw_2325_a_dead_upstream_is_a_record_and_the_report_names_it(self):
        self.up.shutdown()
        self.up.server_close()          # the port must refuse, not accept and stay silent
        port, log = self.relay("--mode", "tap")
        body = json.dumps({"jsonrpc": "2.0", "id": "0", "method": "get_info", "params": {}}).encode()
        req = urllib.request.Request(f"http://127.0.0.1:{port}/json_rpc", data=body, headers={"Content-Type": "application/json"})
        with self.assertRaises(urllib.error.HTTPError) as cm:
            urllib.request.urlopen(req, timeout=10)
        self.assertEqual(cm.exception.code, 502)
        rec = self.log_of(log)[0]
        self.assertEqual(rec["status"], 502)
        self.assertTrue(rec["relay_error"])

    def test_the_tap_writes_the_fields_the_report_reads(self):
        port, log = self.relay("--mode", "tap")
        self.call(port, "merge_mining_get_aux_block", {"address": "agc-label", "aux_hash": "00", "height": 1, "prev_id": "00"})
        self.call(port, "merge_mining_submit_solution", {"aux_blob": "00", "aux_hash": "cd" * 32, "blob": "00", "merkle_proof": [], "path": 0, "seed_hash": "00"})
        recs = self.log_of(log)
        self.assertEqual((recs[0]["aux_diff"], recs[0]["aux_height"], recs[0]["address_len"]), (3, 9, 9))
        self.assertEqual(recs[1]["status"], "accepted")
        self.assertGreater(recs[1]["req_bytes"], 0)
        self.assertIn("t", recs[1])
        self.assertEqual(report.parse_tap(recs)["submit_accepted"], 1)

    def test_netflag_rewrites_get_info_flags_only(self):
        port, log = self.relay("--mode", "netflag", "--as", "testnet")
        res = self.call(port, "get_info")["result"]
        self.assertEqual((res["mainnet"], res["testnet"], res["stagenet"], res["nettype"]), (False, True, False, "testnet"))
        self.assertEqual((res["height"], res["difficulty"]), (3, 7), "only the network flags change")
        self.assertEqual(self.call(port, "get_block_template"), {"jsonrpc": "2.0", "id": "0", "result": {"echo": "get_block_template"}})
        recs = self.log_of(log)
        self.assertEqual(recs[0]["rewrote_to"], "testnet")
        self.assertEqual(recs[0]["was"]["nettype"], "fakechain")
        self.assertNotIn("rewrote_to", recs[1])

    def test_relays_listen_on_loopback_only(self):
        port, _ = self.relay("--mode", "tap")
        out = subprocess.run(["ss", "-ltnH", f"( sport = :{port} )"], capture_output=True, text=True).stdout
        self.assertIn(f"127.0.0.1:{port}", out)
        self.assertNotIn(f"0.0.0.0:{port}", out)


class RunScriptGuards(unittest.TestCase):
    """DW-2325: the run script's guards, read from the script (the run itself needs the whole machine)."""

    def setUp(self):
        with open(os.path.join(HERE, "p2pool_real.sh"), encoding="utf-8") as f:
            self.sh = f.read()

    def test_xmrig_is_pinned_to_its_own_config_and_its_loop_can_be_ended(self):
        self.assertIn('--config $D/xmrig/config.json', self.sh)
        self.assertIn('while [ ! -e $D/xmrig/STOP ]', self.sh)
        self.assertIn('touch "$D/xmrig/STOP"', self.sh)

    def test_a_rerun_never_deletes_a_record_unasked(self):
        i = self.sh.index('refusing to overwrite the non-empty record directory')
        j = self.sh.index('rm -rf "$OUT"; mkdir -p "$OUT"')
        self.assertLess(i, j)
        self.assertIn("AGC_P2POOL_OVERWRITE", self.sh)

    def test_udp_sockets_are_watched_with_the_tcp_ones(self):
        self.assertIn("ss -uanpH", self.sh)


if __name__ == "__main__":
    unittest.main(verbosity=2)
