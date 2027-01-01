#!/usr/bin/env python3
"""The guide docs/install-and-join.md and the run that tests it (install_join.py) stay consistent. No node, no container, no network.

    python3 testnet/scripts/test_install_join.py
"""
import hashlib
import os
import re
import subprocess
import sys
import tempfile
import tomllib
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import install_join as j  # noqa: E402

GUIDE = j.GUIDE.read_text()
TOOLCHAIN = j.REPO / "toolchain"


def env(name: str, file: str) -> str:
    return re.search(rf'^{name}="?([^"\s#]+)', (TOOLCHAIN / file).read_text(), re.M).group(1)


class TheGuideAsTheRunReadsIt(unittest.TestCase):
    def test_every_block_is_marked_and_in_the_order_the_run_uses(self):
        self.assertEqual(tuple(j.blocks(GUIDE)), j.STEPS)

    def test_a_block_without_a_marker_is_refused(self):
        with self.assertRaises(j.Fail):
            j.blocks(GUIDE + "\n```sh\nrm -rf /tmp/x\n```\n")
        with self.assertRaises(j.Fail):
            j.blocks(GUIDE + "\n```\nplain\n```\n")

    def test_a_missing_block_is_refused(self):
        with self.assertRaises(j.Fail):
            j.blocks(GUIDE.replace("<!-- join:wipe -->", "<!-- join:other -->"))

    def test_the_reader_changes_two_lines_and_the_result_is_a_seeds_file(self):
        block = j.blocks(GUIDE)["network"]
        out = j.substitute(block, "localnet", "abc::/ip4/11.83.0.10/tcp/18189")
        changed = [(a, b) for a, b in zip(block.split("\n"), out.split("\n")) if a != b]
        self.assertEqual([a for a, _ in changed], list(j.SUBSTITUTED))
        seeds = re.search(r"^SEEDS='(.*)'$", out, re.M).group(1)
        self.assertEqual(tomllib.loads(f"peer_seeds = [{seeds}]")["peer_seeds"], ["abc::/ip4/11.83.0.10/tcp/18189"])
        self.assertIn('echo "peer_seeds = [$SEEDS]" > "$NODE_DIR/$NETWORK/config/seeds.toml"', j.blocks(GUIDE)["setup"])

    def test_nothing_else_names_a_network_or_an_address(self):
        for name, block in j.blocks(GUIDE).items():
            if name != "network":
                self.assertNotRegex(block, r"testnet|localnet|/ip4/|/dns4/", name)

    def test_the_watch_blocks_ask_the_port_the_start_block_sets(self):
        b = j.blocks(GUIDE)
        self.assertEqual(set(re.findall(r"127\.0\.0\.1:(\d+)", b["watch"])), {str(j.http_port(b["start"]))})

    def test_the_page_says_what_to_do_about_every_alert_the_node_can_raise(self):
        source = (j.REPO / "node" / "applications" / "agc_node" / "src" / "alerts.rs").read_text()
        names = re.findall(r'Alert::\w+ => "([a-z_]+)"', source)
        self.assertGreaterEqual(len(names), 11)
        table = "\n".join(line for line in GUIDE.splitlines() if line.startswith("|"))
        self.assertEqual([n for n in names if f"`{n}`" not in table], [], "alerts with no row in the guide")

    def test_the_build_uses_the_pins_of_the_release_recipe(self):
        b = j.blocks(GUIDE)
        self.assertIn(f"--default-toolchain {env('RUST_VERSION', 'pins.env')}", b["build"])
        self.assertIn(f"/rustup/archive/{env('RUSTUP_VERSION', 'release.env')}/", b["build"])
        self.assertIn(env("RUSTUP_INIT_SHA256", "release.env") + "  rustup-init", b["build"])
        self.assertIn("--locked", b["build"])
        recipe = (TOOLCHAIN / "release_inside.sh").read_text()
        wanted = re.search(r"install -y --no-install-recommends (build-essential.*?) >/dev/null", recipe, re.S).group(1)
        have = set(b["packages"].split())
        self.assertEqual(set(wanted.replace("\\\n", " ").split()) - have, set(), "packages of the release recipe that the guide does not install")


class TheInstallerIsRunOnlyWhenItsHashMatches(unittest.TestCase):
    """The build block in a real shell, with stand-ins for curl, git and cargo. The `curl` stand-in saves a made-up installer that leaves a file behind
    when it runs, so the real `sha256sum` of the block has something to refuse."""

    INSTALLER = '#!/bin/sh\ntouch "$HOME/installer-ran"\nmkdir -p "$HOME/.cargo" && : > "$HOME/.cargo/env"\n'
    STUBS = {
        "curl": 'while [ "$1" != -sSfLo ]; do shift; done; cp "$HOME/served" "$2"',
        "git": 'touch "$HOME/went-on"; mkdir -p Fvndamentvm-Aggora/node',
        "cargo": 'mkdir -p target/release && : > target/release/agc_node',
    }

    def paste(self, block: str, harness: bool) -> tuple[int, set[str]]:
        """Run the block as a reader's terminal does (no `set -e`), or as install_join.py does. Returns the status and what was left behind."""
        with tempfile.TemporaryDirectory() as tmp:
            home = Path(tmp)
            (home / "bin").mkdir()
            for name, body in self.STUBS.items():
                (home / "bin" / name).write_text(f"#!/bin/sh\n{body}\n")
                (home / "bin" / name).chmod(0o755)
            (home / "served").write_text(self.INSTALLER)
            (home / "block.sh").write_text(block)
            typed = j.paste("block.sh", "@@end") if harness else ". ./block.sh\n"
            r = subprocess.run(["bash", "--noprofile", "--norc"], input=typed, cwd=home, capture_output=True, text=True, timeout=60,
                               env={"HOME": str(home), "PATH": f"{home / 'bin'}{os.pathsep}/usr/bin{os.pathsep}/bin"})
            if harness:
                self.assertEqual("@@end" in r.stdout, r.returncode == 0, "the run takes a block as done exactly when it succeeded")
            return r.returncode, {f for f in ("installer-ran", "went-on", "agc/bin/agc_node") if (home / f).exists()}

    def checked_blocks(self):
        page = (j.REPO / "docs" / "getting-started.md").read_text()
        started = [b for b in re.findall(r"^```bash\n(.*?)^```$", page, re.M | re.S) if "rustup-init" in b]
        self.assertEqual(len(started), 1, "getting-started installs rustup in one block")
        return {"install-and-join": j.blocks(GUIDE)["build"], "getting-started": started[0]}

    def test_a_wrong_file_is_not_run_and_the_block_stops(self):
        for page, block in self.checked_blocks().items():
            for harness in (False, True):
                status, left = self.paste(block, harness)
                self.assertNotEqual(status, 0, (page, harness))
                self.assertEqual(left, set(), (page, harness))

    def test_the_right_file_is_run(self):
        # The control: with the hash of the stand-in written into the block, the same run does install and go on.
        real = env("RUSTUP_INIT_SHA256", "release.env")
        mine = hashlib.sha256(self.INSTALLER.encode()).hexdigest()
        for page, block in self.checked_blocks().items():
            self.assertIn(real, block, page)
            for harness in (False, True):
                status, left = self.paste(block.replace(real, mine), harness)
                self.assertEqual(status, 0, (page, harness))
                self.assertIn("installer-ran", left, (page, harness))

    def test_no_page_pipes_a_download_into_a_shell(self):
        for page in ("install-and-join.md", "getting-started.md"):
            self.assertNotRegex((j.REPO / "docs" / page).read_text(), r"curl[^\n]*\|\s*(ba)?sh\b", page)

    def test_getting_started_uses_the_pins_of_the_release_recipe(self):
        block = self.checked_blocks()["getting-started"]
        self.assertIn(f"--default-toolchain {env('RUST_VERSION', 'pins.env')}", block)
        self.assertIn(f"/rustup/archive/{env('RUSTUP_VERSION', 'release.env')}/", block)


class TheVerdict(unittest.TestCase):
    TIP = {"has_tip": True, "height": 35, "hash": "aa", "health": "healthy"}

    def test_only_the_same_healthy_tip_of_a_long_enough_chain_passes(self):
        self.assertTrue(j.at_tip(dict(self.TIP), self.TIP, 30))
        for mine in (None, {**self.TIP, "height": 34}, {**self.TIP, "hash": "bb"}, {**self.TIP, "health": "stuck: x"}, {**self.TIP, "has_tip": False}):
            self.assertFalse(j.at_tip(mine, self.TIP, 30), mine)
        self.assertFalse(j.at_tip(dict(self.TIP), None, 30))
        self.assertFalse(j.at_tip(dict(self.TIP), self.TIP, 36), "a chain shorter than asked for is not a pass")


if __name__ == "__main__":
    unittest.main()
