#!/usr/bin/env python3
"""Story 28.7: the problem report holds no secret, survives a broken node and stays small. `python3 toolchain/test_agc_report.py`"""
import hashlib, http.server, json, re, shutil, subprocess, tempfile, threading, unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parent / "agc-report.sh"

# One marker of each kind a report must never hold. Each is made so that it cannot be there by chance.
SECRETS = {
    "secret key": "deadbeef" * 8,
    "seed words": "abandon zebra oxygen velvet mimic harvest",
    "view key": "f00dfeed" * 8,
    "wallet address": "agc1qzzmarkeraddress0000000000000000000000000",
    "amount": "987654321123",
    "note": "0badc0de" * 8,
    "payment id": "5ca1ab1e" * 8,
    "nullifier": "c001d00d" * 8,
    "city choice": "Zzyzxville",
    "ip address": "203.0.113.77",
    "peer host name": "peer-marker.example.net",
    "machine name": "marker-hostname",
    "user name": "markeruser",
    "home path": "/home/markeruser",
    "node public key": "ab12cd34" * 8,
}


def every_secret():
    return " ".join(SECRETS.values())


def node_line(level, target, message, file="base_layer/core/src/x.rs", line=7):
    return f"2026-01-02 03:04:05.123456 [{target}] [{SECRETS['node public key']},{SECRETS['payment id']}] {level:5} {message} // {file}:{line}\n"


def program(path, body):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text("#!/bin/sh\n" + body + "\n")
    path.chmod(0o755)


class Report(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        # The person's own folder and name are markers too: the base path goes into the script and must not come out.
        self.dir = Path(tmp.name) / "home" / SECRETS["user name"]
        self.base = self.dir / ".tari"
        self.pkg = self.dir / "agc"
        self.logs = self.base / "testnet" / "log" / "base_node"
        self.logs.mkdir(parents=True)

    def run_report(self, *args):
        out = self.dir / "report.txt"
        # Port 1: no node of this machine can answer the test.
        r = subprocess.run(["bash", str(SCRIPT), "--programs", str(self.pkg), "--base-path", str(self.base), "--network", "testnet",
                            "--http-port", "1", "--out", str(out), *args], capture_output=True, text=True, timeout=120)
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertIn("Nothing was sent", r.stdout)
        return out.read_text()

    def test_story_28_7_logs_and_settings_full_of_secrets_give_a_report_with_none(self):
        s, all_of_them = SECRETS, every_secret()
        log = []
        for level in ("INFO", "WARN", "ERROR"):
            log.append(node_line(level, "c::bn::base_node", f"payment {all_of_them}"))
            # A known shape with a secret glued after it, and before it.
            log.append(node_line(level, "comms::connectivity::manager", f"Connectivity is ONLINE (3/8 connections) {all_of_them}"))
            log.append(node_line(level, "agc::alerts", f"AGC_ALERT raise no_peers: {all_of_them}"))
            log.append(node_line(level, "minotari::base_node::app", f"Exiting with code (103): {all_of_them}"))
            log.append(node_line(level, "minotari::base_node::app", f"Starting Minotari Base Node version: {all_of_them}"))
            # A source path of an own build holds the home path.
            log.append(node_line(level, "c::x", "x", file=f"{s['home path']}/.cargo/registry/src/idx/dep-1.0/src/lib.rs"))
        # A message of several lines, and lines of no known shape.
        log += [node_line("WARN", "c::x", "first\n" + all_of_them), all_of_them + "\n", f"2026-01-02 03:04:05 WARN {all_of_them}\n"]
        for name in ("base_layer", "network", "other", "messages", "grpc"):
            (self.logs / f"{name}.log").write_text("".join(log))
        conf = self.base / "testnet" / "config" / "config.toml"
        conf.parent.mkdir(parents=True)
        conf.write_text("".join(f"{k.replace(' ', '_')} = \"{v}\"\n" for k, v in s.items())
                        + f"prune_proofs = true\nmempool_max_bytes = \"{s['ip address']}\"\ngrpc_enabled = true # {all_of_them}\n"
                        + f"agc_miner_pk = \"{s['view key']}\"\ngrpc_address = \"/ip4/{s['ip address']}/tcp/1\"\n")
        miner = self.dir / "miner.txt"
        miner.write_text(f'{{"height":12,"hash":"{s["note"]}","monerod":"{all_of_them}"}}\n'
                         f"agc_miner: the node refused the block: {all_of_them}. The miner goes on trying.\n"
                         f"agc_miner: --coinbase-keys {all_of_them}\nagc_miner: height 13 solved: nonce {s['amount']}\n"
                         f"thread 'main' panicked at src/bin/agc_miner.rs:4:5 {all_of_them}\n{all_of_them}\n")
        wallet = self.dir / "wallet.txt"
        wallet.write_text(f"{all_of_them}\ncannot reach http://{s['ip address']}:1: {all_of_them}\nusage: agc-wallet {all_of_them}\n"
                          f"agc-wallet {all_of_them}\nsent {s['amount']} to {s['wallet address']}\n{s['seed words']}\n")
        # Programs that say secrets instead of a version, and files of the archive that do.
        for name in ("agc_node", "agc_miner", "agc-wallet"):
            program(self.pkg / "bin" / name, f"echo '{all_of_them}'; echo '{all_of_them}' >&2")
        (self.pkg / "MANIFEST.txt").write_text(f"commit {all_of_them}\n")

        report = self.run_report("--miner-log", str(miner), "--wallet-log", str(wallet))

        for kind, secret in SECRETS.items():
            self.assertNotIn(secret, report, f"the report holds the {kind}")
        for part in ("zebra", "203.0.113", "markeruser", "Zzyzx", "example.net", "agc1q"):
            self.assertNotIn(part, report)
        # And it is not empty: what is safe did come through.
        for wanted in ("prune_proofs = true", "connectivity ONLINE (3/8 connections)", "alert raise no_peers", "the node exited with code 103",
                       "dep-1.0/src/lib.rs:7", "(message left out)", "block mined at height 12", "the node refused the block", "solved height 13",
                       "panic at src/bin/agc_miner.rs:4", "cannot reach the node", "a command line the wallet did not understand"):
            self.assertIn(wanted, report)

    def test_story_28_7_a_broken_node_still_gives_a_report_that_says_what_it_could_not_read(self):
        # Nothing at all: no programs, no data, no node.
        report = self.run_report()
        for wanted in ("agc_node: could not read: not found", "genesis id of this program: could not read", "height and health: could not read",
                       "could not read: no config.toml", "could not read: the file is not there", "could not read: no file given",
                       "processors: ", "memory: ", "== end of the report"):
            self.assertIn(wanted, report)
        (self.dir / "report.txt").unlink()
        # A node that cannot load: the library is named, the rest of its words are not.
        program(self.pkg / "bin" / "agc_node",
                f"echo '{SECRETS['home path']}/agc_node: error while loading shared libraries: libssl.so.3: cannot open' >&2; exit 127")
        report = self.run_report()
        self.assertIn("agc_node: does not start, missing library libssl.so.3", report)
        self.assertNotIn(SECRETS["home path"], report)

    def test_story_28_7_a_running_node_gives_height_and_health_but_not_the_words_of_its_health(self):
        answers = {
            "/get_agc_tip": {"agc": True, "has_tip": True, "height": 4321, "hash": "2b" * 32, "health": f"stuck: {every_secret()}"},
            "/get_agc_hash_at?height=0": {"height": 0, "hash": "3c" * 32},
            "/get_agc_alerts": {"alerts": [{"name": "no_peers", "since_unix": 1, "detail": every_secret()}], "health": every_secret()},
        }

        class Node(http.server.BaseHTTPRequestHandler):
            def do_GET(self):
                self.send_response(200)
                self.end_headers()
                self.wfile.write(json.dumps(answers[self.path], separators=(",", ":")).encode())

            def log_message(self, *_):
                pass

        server = http.server.HTTPServer(("127.0.0.1", 0), Node)
        self.addCleanup(server.server_close)
        self.addCleanup(server.shutdown)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        # A process named agc_node, with a secret among its arguments.
        fake = self.dir / "agc_node"
        shutil.copy(shutil.which("sleep"), fake)
        process = subprocess.Popen([str(fake), "60"])
        self.addCleanup(process.wait)
        self.addCleanup(process.kill)

        report = self.run_report("--http-port", str(server.server_port))
        for wanted in ("height: 4321", "has a tip: true", f"tip block hash: {'2b' * 32}", "health: stuck\n", f"genesis id of the running node: {'3c' * 32}",
                       "alerts raised: no_peers", "agc_node processes: ", "running for: "):
            self.assertIn(wanted, report)
        for kind, secret in SECRETS.items():
            self.assertNotIn(secret, report, f"the report holds the {kind}")

    def test_story_28_7_a_drop_warning_keeps_its_counter_and_numbers_and_never_what_follows(self):
        def drop(name, since, total):
            return node_line("WARN", "agc::drops", f"{name}: {since} since the last warning (cumulative {total}); last: peer {every_secret()}",
                             file="applications/agc_node/src/drop_counters.rs")

        (self.logs / "base_layer.log").write_text(drop("block_relay.no_permit", 1, 1) + drop("block_relay.no_permit", 20, 21)
                                                  + drop("sync.ceiling", 2, 2) + drop("marker.unknown_counter", 9, 9))
        report = self.run_report()
        self.assertIn("x2 WARN agc::drops agc_node/src/drop_counters.rs:7 drop block_relay.no_permit: 20 since the last warning (cumulative 21)\n", report)
        self.assertIn("drop sync.ceiling: 2 since the last warning (cumulative 2)\n", report)
        self.assertIn("agc_node/src/drop_counters.rs:7 (message left out)", report)
        self.assertNotIn("unknown_counter", report)
        for kind, secret in SECRETS.items():
            self.assertNotIn(secret, report, f"the report holds the {kind}")

    def test_story_28_7_the_counter_names_are_those_of_the_node(self):
        source = SCRIPT.parent.parent / "node/applications/agc_node/src/drop_counters.rs"
        names = re.findall(r'=> \("([a-z_.]+)", (?:Drop|Deferral|Supersession)\)', source.read_text())
        listed = re.search(r'DROP_NAMES="([^"]*)"', SCRIPT.read_text()).group(1).replace("\\\n", " ").split()
        self.assertEqual(sorted(listed), sorted(names))

    def test_story_28_7_500_equal_warnings_do_not_hide_an_older_different_one(self):
        def warn(second, line):
            return node_line("WARN", "c::x", "words", line=line).replace("03:04:05", f"03:{second // 60:02}:{second % 60:02}")

        (self.logs / "base_layer.log").write_text(warn(0, 111) + "".join(warn(i, 222) for i in range(1, 501)))
        report = self.run_report()
        self.assertIn("2026-01-02 03:00:00 WARN c::x core/src/x.rs:111 (message left out)", report)
        self.assertIn("2026-01-02 03:00:01 .. 2026-01-02 03:08:20 x500 WARN c::x core/src/x.rs:222 (message left out)", report)

    def test_story_28_7_versions_genesis_and_hashes_of_the_programs_are_written(self):
        for name in ("agc_node", "agc_miner", "agc-wallet"):
            program(self.pkg / "bin" / name, f"case \"$*\" in *genesis*) echo {'1a' * 32} ;; *) echo '{name} 1.2.3-{'c' * 40}-release' ;; esac")
        prover = self.pkg / "plonk" / "agc_prover"
        program(prover, f"touch {self.dir}/prover-ran")
        (self.pkg / "SHA256SUMS").write_text(f"{hashlib.sha256(prover.read_bytes()).hexdigest()}  plonk/agc_prover\n{'0' * 64}  bin/agc_miner\n")
        (self.pkg / "MANIFEST.txt").write_text(f"commit {'c' * 40}\n")
        report = self.run_report()
        for wanted in (f"agc_node: 1.2.3-{'c' * 40}-release", f"genesis id of this program: {'1a' * 32}", f"source commit (MANIFEST.txt): {'c' * 40}",
                       "(as SHA256SUMS lists it)", "(DIFFERS from SHA256SUMS)"):
            self.assertIn(wanted, report)
        self.assertFalse((self.dir / "prover-ran").exists(), "the prover is hashed, never run")

    def test_story_28_7_the_size_limit_holds_and_the_newest_lines_are_kept(self):
        long = "y" * 5000
        for name in ("base_layer", "network", "other"):
            (self.logs / f"{name}.log").write_text("".join(node_line("WARN", "c::" + "z" * 300, long, line=i) for i in range(1, 3001)))
        miner = self.dir / "miner.txt"
        miner.write_text("".join(f'{{"height":{i},"x":1}}\n' for i in range(1, 20001)))
        report = self.run_report("--miner-log", str(miner), "--wallet-log", str(miner))
        self.assertLessEqual(len(report.encode()), 131072)
        self.assertLessEqual(max(map(len, report.splitlines())), 240)
        self.assertIn("block mined at height 20000", report)
        self.assertNotIn("block mined at height 19880\n", report)
        self.assertNotIn("yyyy", report)

    def test_story_28_7_an_existing_file_is_not_overwritten_and_nothing_is_sent_by_the_script(self):
        out = self.dir / "keep.txt"
        out.write_text("mine")
        r = subprocess.run(["bash", str(SCRIPT), "--out", str(out), "--base-path", str(self.base)], capture_output=True, text=True, timeout=60)
        self.assertEqual((r.returncode, out.read_text()), (1, "mine"))
        # The only connection the script can open is to this machine.
        code = SCRIPT.read_text()
        self.assertEqual(code.count("/dev/tcp/"), 1)
        self.assertIn("/dev/tcp/127.0.0.1/", code)
        for tool in ("curl", "wget", "nc ", "scp ", "ssh ", "sendmail"):
            self.assertNotRegex(code, rf"(?m)^\s*{tool.strip()}\s|[|;&(]\s*{tool.strip()}\s")


if __name__ == "__main__":
    unittest.main()
