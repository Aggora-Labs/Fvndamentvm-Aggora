#!/usr/bin/env python3
"""Story 19.19 (D-834): the planner test of the two proof-of-work legs of `hostile_serve.py` (H4 `h4-fresh-key`, H5 `h5-oversized-extra`).

    python3 testnet/scripts/test_hostile_h4_h5.py            WRITTEN in the no-test window and OWED: it has not been run.

It starts no node and no tool: it reads the plan (`hostile_serve.plan`) and the files the plan names. The one subprocess it runs is `git apply --check`
(which changes nothing) on the red-control patches. Cases are named `story_19_19_`. A leg run is not a test of this file.
"""
from __future__ import annotations

import json
import re
import subprocess
import sys
import unittest
from pathlib import Path
from unittest import mock

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
import hostile_serve as H  # noqa: E402

LEGS = ("h4-fresh-key", "h5-oversized-extra")
EXAMPLE = (H.REPO / "node" / "applications" / "agc_node" / "examples" / "agc_hostile_peer.rs").read_text()


class Story1919Planner(unittest.TestCase):
    def test_story_19_19_each_leg_is_ten_nodes_and_the_tool_and_their_ports_do_not_clash(self) -> None:
        for leg in LEGS:
            p = H.plan(leg)
            self.assertEqual(len(p["processes"]), 10, leg)
            self.assertEqual(p["process_count"], 11, "ten agc_node processes and the tool")
            self.assertEqual(p["port_repeats"], [], leg)
            self.assertEqual(p["port_clash_with_lib_sh_private_network"], [], f"{leg}: a port of lib.sh's private network (28100 base)")
            self.assertEqual(len(p["ports"]), 30)
            roles = [x["role"] for x in p["processes"]]
            self.assertIn("the target (the victim)", roles[0])
            self.assertEqual(sum("bystander" in r for r in roles), 7)
            self.assertGreaterEqual(p["ram_gb_required_free"], p["ram_gb_needed"])

    def test_story_19_19_lib_sh_ports_are_read_from_lib_sh(self) -> None:
        ports = H.lib_ports()
        text = (H.SCRIPTS / "lib.sh").read_text()
        base = int(re.search(r"BASE_PORT_DEFAULT=(\d+)", text).group(1))
        self.assertIn(base, ports)
        self.assertIn(base + 100 + 90 + 2, ports, "node 9's HTTP port")

    def test_story_19_19_planning_starts_nothing(self) -> None:
        def refuse(*args, **kwargs):  # noqa: ANN002, ANN003
            raise AssertionError(f"plan() touched the system: {args!r}")

        with mock.patch.object(subprocess, "run", refuse), mock.patch.object(subprocess, "Popen", refuse), \
                mock.patch.object(Path, "write_text", refuse), mock.patch.object(Path, "mkdir", refuse), mock.patch("os.makedirs", refuse), \
                mock.patch("shutil.rmtree", refuse):
            for leg in LEGS:
                json.dumps(H.plan(leg))

    def test_story_19_19_every_leg_states_its_pass_condition_and_its_red_control_before_any_run(self) -> None:
        for leg in LEGS:
            p = H.plan(leg)
            self.assertGreaterEqual(len(p["pass_conditions"]), 5, leg)
            self.assertTrue(any("INVALID" in c or "invalid" in c for c in p["pass_conditions"]), f"{leg}: the invalid case is stated")
            red = p["red_control"]
            self.assertIsNotNone(red, leg)
            self.assertIn("never this tree", red["applied_to"])
            self.assertTrue(any("git worktree add" in c for c in red["commands"]))
            self.assertTrue(any("git -C" in c and " apply " in c for c in red["commands"]))
            self.assertTrue(any("--red" in c and f"--leg {leg}" in c for c in red["commands"]))
            self.assertTrue(red["commands"][-1].startswith("git worktree remove"))
            self.assertIn("`fail`", red["expected"])

    def test_story_19_19_the_red_patches_exist_touch_one_node_file_each_and_apply_to_this_tree_without_applying(self) -> None:
        wanted = {"h4-fresh-key": "chain_storage/agc_state/mod.rs", "h5-oversized-extra": "proof_of_work/monero_rx/helpers.rs"}
        for leg in LEGS:
            patch = H.REPO / H.POW_LEGS[leg]["patch"]
            self.assertTrue(patch.is_file(), patch)
            text = patch.read_text()
            files = re.findall(r"^\+\+\+ b/(\S+)", text, re.M)
            self.assertEqual(len(files), 1, f"{leg}: one file")
            self.assertTrue(files[0].endswith(wanted[leg]), files)
            self.assertIn("STORY 19.19 RED CONTROL", text)
            check = subprocess.run(["git", "-C", str(H.REPO), "apply", "--check", str(patch)], capture_output=True, text=True)
            self.assertEqual(check.returncode, 0, f"{leg}: the patch no longer applies: {check.stderr}")

    def test_story_19_19_the_legs_arguments_are_what_the_tool_takes(self) -> None:
        for leg in LEGS:
            cfg = H.leg_config(leg)
            self.assertLessEqual(cfg["headers"], cfg["donor_extra"], f"{leg}: the donor must have mined every header it is asked for")
            self.assertLess(cfg["target_extra"], H.HONEST_BLOCKS, f"{leg}: the honest branch must be the heavier")
            p = H.plan(leg)
            tool = p["commands"]["tool"]
            for flag in ("--target-pid", "--target-log", "--fork-height", "--headers", "--honest-tip", "--honest-blocks"):
                self.assertIn(flag, tool, f"{leg}: {flag}")
            self.assertIn(cfg["tool"], tool)
        h4 = H.leg_config("h4-fresh-key")
        self.assertEqual(h4["extra"], ["--reorg-depth", str(h4["target_extra"])], "the reorg the tool is told of is the one the network builds")
        self.assertLessEqual(h4["target_extra"], 1440, "inside Story 19.4c's bound")
        h5 = H.leg_config("h5-oversized-extra")
        self.assertEqual(h5["headers"], 1)
        self.assertEqual(h5["extra"][-2:], ["--reorg-depth", str(h5["target_extra"])], "the reorg the tool is told of is the one the network builds")
        self.assertEqual(h5["target_extra"], 1, "the target builds its RandomX cache before its memory is read")
        self.assertEqual(h5["target_env"], {"MALLOC_ARENA_MAX": "1"}, "one malloc arena, or the allocator's own 64 MiB reservations hide the claim")

    def test_story_19_19_only_the_h5_target_gets_a_setting_and_every_step_execs(self) -> None:
        self.assertEqual(H.start_command(0), f"exec bash {H.node_dir(0) / 'start.sh'}")
        self.assertEqual(H.start_command(0, {"MALLOC_ARENA_MAX": "1"}), f"exec env MALLOC_ARENA_MAX=1 bash {H.node_dir(0) / 'start.sh'}")
        self.assertEqual(H.leg_config("h4-fresh-key")["target_env"], {})
        self.assertEqual(H.leg_config("serve-honest")["target_env"], {})

    def test_story_19_19_the_example_has_the_subcommands_and_the_flags_the_legs_use(self) -> None:
        for needle in ("FreshKey {", "OversizedExtra {", "target_pid: u32", "target_log: Vec<PathBuf>", "reorg_depth: u64", "pub enum Claim"):
            self.assertIn(needle, EXAMPLE + (H.REPO / "node/applications/agc_node/examples/hostile_peer/pow_attack.rs").read_text(), needle)
        self.assertNotIn("remain FILED: DW-1123", EXAMPLE, "the header comment no longer says the two scripts are filed")

    def test_story_19_19_a_red_control_needs_its_own_output_and_a_pow_leg(self) -> None:
        for argv in (["--leg", "tip-flood", "--red", "/x/agc_node", "--out", "/tmp/x.json"], ["--leg", "h4-fresh-key", "--red", "/x/agc_node"]):
            with mock.patch.object(sys, "argv", ["hostile_serve.py", *argv]), mock.patch.object(subprocess, "run", side_effect=AssertionError("started")):
                self.assertEqual(H.main(), 2, argv)

    def test_story_19_19_the_text_of_the_pass_conditions_names_the_numbers_the_tool_reads(self) -> None:
        h4 = " ".join(H.PASS_CONDITIONS["h4-fresh-key"])
        for needle in ("SEED_BUCKET_BURST", "SEED_DIALLED_BURST", "SEED_REFILL", "0.55", "0.349", "19.4c", "INVALID"):
            self.assertIn(needle, h4)
        h5 = " ".join(H.PASS_CONDITIONS["h5-oversized-extra"])
        for needle in ("VmHWM", "VmPeak", "16 MiB", "merge mining tag", "INVALID"):
            self.assertIn(needle, h5)


if __name__ == "__main__":
    unittest.main(verbosity=2)
