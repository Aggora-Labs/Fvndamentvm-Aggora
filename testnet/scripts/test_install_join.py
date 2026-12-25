#!/usr/bin/env python3
"""The guide docs/install-and-join.md and the run that tests it (install_join.py) stay consistent. No node, no container, no network.

    python3 testnet/scripts/test_install_join.py
"""
import re
import sys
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
