#!/usr/bin/env python3
"""Story 19.21 (D-834, D-919 item 8): tests for the judge of monero_release_check.py and for the structure of docs/operations/monero-p2pool-change-procedure.md.
No network, no monerod, no node needed:  python3 -m unittest testnet/scripts/test_story_19_21.py   (OWED to the server, the founder 2026-12-10: the laptop runs no test)

The cases are named story_19_21_. Each judge case reads a fabricated run and must be RED on exactly the failure of its name (and by name), and GREEN on the good reading."""
import contextlib
import io
import os
import re
import stat
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import monero_release_check as M  # noqa: E402

TEXT = M.DOC.read_text()
SHA = "ab" * 32

KINDS_OF_THE_EPIC = ["block or coinbase format", "proof of work", "block time", "merge-mining tag", "P2Pool release"]


def name_all(text: str) -> str:
    """Every `<named by the founder>` replaced by a distinct name (a holder and a deputy are two people)."""
    n = iter(range(1, 1000))
    return re.sub(re.escape(M.OPEN_SLOT), lambda _m: f"Person {next(n)}", text)


def set_row(text: str, role: str, holder: str, deputy: str) -> str:
    """The role table's row for `role` with its holder and deputy cells replaced."""
    lines = text.splitlines(keepends=True)
    k = next(i for i, ln in enumerate(lines) if ln.startswith(f"| {role} |"))
    cells = [c.strip() for c in lines[k].strip().strip("|").split("|")]
    lines[k] = "| " + " | ".join(cells[:-2] + [holder, deputy]) + " |\n"
    return "".join(lines)


def good_run() -> dict:
    """A fabricated reading in which every check holds."""
    return {
        "binary_sha256_expected": SHA, "binary_sha256_actual": SHA, "synchronized": True, "reached_step": 6, "generator_accepted": True,
        "negative_controls": [{"control": "aux proof: one bit of the sibling hash flipped", "accepted": False, "refused_with": "Validation error: Aux chain merkle proof rejected: the proof reconstructs root 0xbe25 but the tag commits to 0xbf25"},
                              {"control": "aux proof: the other chain's slot", "accepted": False, "refused_with": "status: InvalidArgument, message: Aux chain merkle proof rejected: the proof's path does not match the chain's position"}],
        "flipped_nonce_missed_target": True,
        "real_blocks": [{"height": 10, "decoded": True}, {"height": 11, "decoded": True}],
        "committed_fixture_unchanged": True, "network_major_version": 16, "known_max": 16,
    }


class Judge(unittest.TestCase):
    def verdict(self, **change):
        run = good_run()
        run.update(change)
        return M.judge(run)

    def test_story_19_21_the_good_reading_is_green(self):
        self.assertEqual(self.verdict(), ("GREEN", []))

    def test_story_19_21_a_binary_whose_hash_differs_is_red_and_names_both(self):
        v, why = self.verdict(binary_sha256_actual="cd" * 32)
        self.assertEqual(v, "RED")
        self.assertIn(SHA, why[0])
        self.assertIn("cd" * 32, why[0])

    def test_story_19_21_a_daemon_not_synchronised_is_red(self):
        v, why = self.verdict(synchronized=False, reached_step=2)
        self.assertEqual(v, "RED")
        self.assertIn("not synchronised", why[0])

    def test_story_19_21_a_run_that_stopped_before_the_generator_is_not_run_never_green(self):
        for step in range(0, 6):
            v, why = self.verdict(reached_step=step, generator_accepted=False, stopped_because="x")
            self.assertEqual(v, "NOT RUN", step)
            self.assertIn(f"step {step}", why[0])
        self.assertEqual(M.VERDICT_EXIT["NOT RUN"], 3)
        self.assertEqual((M.VERDICT_EXIT["GREEN"], M.VERDICT_EXIT["RED"]), (0, 1))

    def test_story_19_21_a_missing_accept_line_is_red(self):
        v, why = self.verdict(generator_accepted=False)
        self.assertEqual(v, "RED")
        self.assertTrue(any("no accept" in w for w in why))

    def test_story_19_21_a_negative_control_that_was_accepted_is_red_by_name(self):
        controls = good_run()["negative_controls"]
        controls[1] = {**controls[1], "accepted": True}
        v, why = self.verdict(negative_controls=controls)
        self.assertEqual(v, "RED")
        self.assertTrue(any("ACCEPTED" in w and "other chain's slot" in w for w in why))

    def test_story_19_21_a_control_refused_for_the_aux_proof_reason_is_green_in_any_case(self):
        controls = good_run()["negative_controls"]
        controls[0] = {**controls[0], "refused_with": "AUX CHAIN MERKLE PROOF REJECTED: branch length does not match"}
        self.assertEqual(self.verdict(negative_controls=controls), ("GREEN", []))

    def test_story_19_21_a_control_refused_by_the_coinbase_merkle_root_check_is_red(self):
        # InvalidMerkleRoot runs only after check_aux_chains returned Ok: the aux check let the damage through
        controls = good_run()["negative_controls"]
        controls[1] = {**controls[1], "refused_with": "Monero PoW data did not contain a valid merkle root"}
        v, why = self.verdict(negative_controls=controls)
        self.assertEqual(v, "RED")
        self.assertTrue(any("other chain's slot" in w for w in why), why)

    def test_story_19_21_the_aux_proof_phrase_is_the_one_the_node_writes(self):
        helpers = (M.REPO / "node/base_layer/core/src/proof_of_work/monero_rx/helpers.rs").read_text().lower()
        for phrase in M.AUX_PROOF_REFUSALS["phrases"]:
            self.assertIn(f'"{phrase}', helpers, phrase)

    def test_story_19_21_a_requested_real_block_the_daemon_did_not_serve_is_red(self):
        v, why = self.verdict(real_blocks_missing=[2047])
        self.assertEqual(v, "RED")
        self.assertTrue(any("2047" in w for w in why), why)

    def test_story_19_21_the_major_version_is_read_as_a_varint(self):
        self.assertEqual(M.leading_varint("10" + "00" * 8), 16)
        self.assertEqual(M.leading_varint("8001" + "00"), 128)
        with self.assertRaises(ValueError):
            M.leading_varint("80")

    def test_story_19_21_a_control_refused_for_an_unrelated_reason_is_red_naming_the_control_and_the_text(self):
        controls = good_run()["negative_controls"]
        controls[1] = {**controls[1], "refused_with": "transport error"}
        v, why = self.verdict(negative_controls=controls)
        self.assertEqual(v, "RED")
        self.assertTrue(any("other chain's slot" in w and "transport error" in w for w in why), why)

    def test_story_19_21_a_control_with_no_refusal_text_or_no_accepted_flag_is_red(self):
        for change in ({"refused_with": ""}, {"refused_with": None}, {"refused_with": 7}):
            controls = good_run()["negative_controls"]
            controls[0] = {**controls[0], **change}
            self.assertEqual(self.verdict(negative_controls=controls)[0], "RED", change)
        controls = good_run()["negative_controls"]
        controls[0] = {k: v for k, v in controls[0].items() if k != "accepted"}
        self.assertEqual(self.verdict(negative_controls=controls)[0], "RED")
        self.assertEqual(self.verdict(negative_controls=["not an object", "nor this"])[0], "RED")

    def test_story_19_21_a_run_that_is_marked_not_run_is_never_red_or_green(self):
        v, why = self.verdict(not_run=True, stopped_because="port 29400 already in use", synchronized=False, binary_sha256_actual=None)
        self.assertEqual((v, why), ("NOT RUN", ["port 29400 already in use"]))

    def test_story_19_21_missing_negative_controls_are_red(self):
        for controls in ([], good_run()["negative_controls"][:1]):
            v, why = self.verdict(negative_controls=controls)
            self.assertEqual(v, "RED")
            self.assertTrue(any("missing" in w for w in why))

    def test_story_19_21_a_flipped_nonce_that_still_reached_the_target_is_red(self):
        v, _ = self.verdict(flipped_nonce_missed_target=False)
        self.assertEqual(v, "RED")

    def test_story_19_21_a_refused_real_block_is_red_with_its_height(self):
        v, why = self.verdict(real_blocks=[{"height": 10, "decoded": True}, {"height": 99, "decoded": False, "error": "UnknownOutputTargetTag"}])
        self.assertEqual(v, "RED")
        self.assertTrue(any("99" in w and "UnknownOutputTargetTag" in w for w in why))
        self.assertEqual(self.verdict(real_blocks=[])[0], "RED")

    def test_story_19_21_a_served_real_block_the_generator_did_not_report_is_red(self):
        v, why = self.verdict(real_blocks_requested=[10, 11, 12], real_blocks_missing=[])
        self.assertEqual(v, "RED")
        self.assertTrue(any("[12]" in w for w in why), why)
        self.assertEqual(self.verdict(real_blocks_requested=[10, 11, 12], real_blocks_missing=[12])[0], "RED")   # missing is RED on its own
        self.assertEqual(self.verdict(real_blocks_requested=[10, 11])[0], "GREEN")

    def test_story_19_21_a_changed_committed_fixture_is_red(self):
        self.assertEqual(self.verdict(committed_fixture_unchanged=False)[0], "RED")

    def test_story_19_21_a_network_version_above_the_known_maximum_is_red_and_prints_both(self):
        v, why = self.verdict(network_major_version=17)
        self.assertEqual(v, "RED")
        self.assertIn("17", why[0])
        self.assertIn("16", why[0])
        self.assertEqual(self.verdict(network_major_version=None)[0], "RED")

    def test_story_19_21_the_known_maximum_is_read_from_the_node(self):
        self.assertEqual(M.known_max(), int(re.search(r"KNOWN_MAX: u64 = (\d+);", M.HELPERS_RS.read_text()).group(1)))


def good_manifest() -> dict:
    return {"genesis_id": "aa" * 32, "target_difficulty": 60000, "achieved_difficulty": 71234, "flipped_nonce_bit0_achieved_difficulty": 1500,
            "negative_controls": good_run()["negative_controls"], "real_blocks": [{"height": 10, "decoded": True}, {"height": 11, "decoded": True}],
            "p2pool_tag": "cd" * 8, "monero_transactions_in_block": 4}


class GeneratorRecord(unittest.TestCase):
    """record_from_generator: one field wrong at a time must end RED (or NOT RUN) through judge(); the good manifest is GREEN."""

    def verdict(self, code, manifest):
        run = good_run()
        run.update(M.record_from_generator(code, manifest))
        return M.judge(run)

    def test_story_19_21_the_good_manifest_is_green(self):
        self.assertEqual(self.verdict(0, good_manifest()), ("GREEN", []))

    def test_story_19_21_the_generator_writes_what_the_record_reads_and_reads_what_the_check_sets(self):
        """The contract between story_19_12_gen.rs and this script, read from both sources (the generator itself runs only on the server)."""
        gen = (M.REPO / "node/applications/agc_node/src/story_19_12_gen.rs").read_text()
        script = Path(M.__file__).read_text()
        for var in sorted(set(re.findall(r'"(AGC_FLOOR_[A-Z_]+)"', script))):
            self.assertIn(f'"{var}"', gen, f"the check sets {var} and the generator never reads it")
        for key in ("negative_controls", "real_blocks", "flipped_nonce_bit0_achieved_difficulty", "achieved_difficulty", "target_difficulty", "genesis_id",
                    "control", "accepted", "refused_with", "decoded", "height", "error", "blob"):
            self.assertIn(f'"{key}"', gen, f"the record reads {key} and the generator never writes it")

    def test_story_19_21_a_flipped_nonce_at_or_above_the_target_is_red(self):
        for flipped in (60000, 61000):
            m = {**good_manifest(), "flipped_nonce_bit0_achieved_difficulty": flipped}
            self.assertEqual(self.verdict(0, m)[0], "RED", flipped)

    def test_story_19_21_a_manifest_with_no_negative_controls_is_red(self):
        m = {k: v for k, v in good_manifest().items() if k != "negative_controls"}
        v, why = self.verdict(0, m)
        self.assertEqual(v, "RED")
        self.assertTrue(any("missing" in w for w in why))
        self.assertEqual(self.verdict(0, {**good_manifest(), "negative_controls": "none"})[0], "RED")

    def test_story_19_21_an_achieved_difficulty_below_the_target_is_red(self):
        v, why = self.verdict(0, {**good_manifest(), "achieved_difficulty": 59999})
        self.assertEqual(v, "RED")
        self.assertTrue(any("no accept" in w for w in why))

    def test_story_19_21_no_manifest_is_red(self):
        v, why = self.verdict(0, None)
        self.assertEqual(v, "RED")
        self.assertTrue(any("no accept" in w for w in why))

    def test_story_19_21_a_generator_that_failed_or_timed_out_is_red(self):
        for code in (1, 101, -9, None, True):
            self.assertNotEqual(self.verdict(code, good_manifest())[0], "GREEN", code)

    def test_story_19_21_a_mistyped_field_is_never_a_type_error(self):
        for key in ("target_difficulty", "achieved_difficulty", "flipped_nonce_bit0_achieved_difficulty", "negative_controls", "real_blocks", "genesis_id",
                    "p2pool_tag", "monero_transactions_in_block"):
            for bad in ("x", None, [], {}, True, 1.5):
                v, _ = self.verdict(0, {**good_manifest(), key: bad})
                self.assertIn(v, ("RED", "NOT RUN", "GREEN"), (key, bad))
        for key in ("target_difficulty", "achieved_difficulty", "flipped_nonce_bit0_achieved_difficulty", "negative_controls", "real_blocks"):
            for bad in ("x", None, {}, True):
                self.assertEqual(self.verdict(0, {**good_manifest(), key: bad})[0], "RED", (key, bad))
        for bad in ("x", 7, [1], None):
            self.assertIn(self.verdict(0, bad)[0], ("RED", "NOT RUN"), bad)

    def test_story_19_21_the_record_never_reads_a_manifest_that_is_not_there(self):
        rec = M.record_from_generator(None, None)
        self.assertFalse(rec["generator_accepted"])
        self.assertEqual((rec["negative_controls"], rec["real_blocks"], rec["agc_genesis_id"]), ([], [], None))

    def test_story_19_21_the_generator_outputs_the_scratch_copy_loses_include_the_manifest(self):
        self.assertIn("manifest.json", M.GENERATOR_OUTPUTS)
        self.assertNotIn("randomx_vectors.tsv", M.GENERATOR_OUTPUTS)


class SyncState(unittest.TestCase):
    def info(self, **change):
        base = {"nettype": "stagenet", "synchronized": True, "height": 1000, "target_height": 0, "outgoing_connections_count": 3}
        base.update(change)
        return base

    def test_story_19_21_a_synchronised_daemon_on_the_asked_network_with_a_peer_is_ready(self):
        self.assertEqual(M.sync_state(self.info(), "stagenet")[0], "ready")
        self.assertEqual(M.sync_state(self.info(target_height=1000), "stagenet")[0], "ready")

    def test_story_19_21_the_wrong_network_is_named_and_never_waited_for(self):
        state, why = M.sync_state(self.info(nettype="mainnet"), "stagenet")
        self.assertEqual(state, "wrong_network")
        self.assertIn("mainnet", why)
        self.assertEqual(M.sync_state({"synchronized": True, "height": 5}, "stagenet")[0], "wrong_network")

    def test_story_19_21_a_daemon_behind_its_target_or_alone_or_silent_waits(self):
        self.assertEqual(M.sync_state(self.info(target_height=2000), "stagenet")[0], "wait")
        self.assertEqual(M.sync_state(self.info(outgoing_connections_count=0), "stagenet")[0], "wait")
        self.assertEqual(M.sync_state(self.info(synchronized=False), "stagenet")[0], "wait")
        self.assertEqual(M.sync_state(self.info(height=0), "stagenet")[0], "wait")
        self.assertEqual(M.sync_state({}, "stagenet")[0], "wait")


class Refusal(unittest.TestCase):
    def fake_monerod(self, d: Path, executable: bool = True) -> Path:
        fake = d / "monerod"
        fake.write_text("#!/bin/sh\necho started > %s/started\n" % d)
        fake.chmod(0o755 if executable else 0o644)
        return fake

    def run_check(self, d: Path, fake: Path, sha: str) -> tuple[int, str, Path]:
        out = d / "record.json"
        with mock.patch.dict(os.environ, {"AGC_TESTNET_CACHE": str(d / "cache")}), contextlib.redirect_stdout(io.StringIO()) as printed:
            code = M.main(["run", "--network", "stagenet", "--monerod", str(fake), "--monerod-sha256", sha, "--hash-source", "a test", "--address", "x", "--out", str(out),
                           "--work", str(d / "work")])
        return code, printed.getvalue(), out

    def test_story_19_21_a_binary_with_another_hash_is_refused_before_a_daemon_starts(self):
        with tempfile.TemporaryDirectory() as d:
            d = Path(d)
            fake = self.fake_monerod(d)
            code, printed, out = self.run_check(d, fake, "00" * 32)
            self.assertEqual(code, 1)
            self.assertIn("RED", printed)
            self.assertFalse((d / "started").exists(), "the binary ran")
            self.assertFalse((d / "cache").exists(), "a data directory was made before the hash was checked")
            self.assertIn(M.sha256_file(fake), out.read_text())
            self.assertIn("a test", out.read_text())

    def test_story_19_21_a_missing_or_non_executable_binary_is_not_run_with_its_own_message_not_a_hash_mismatch(self):
        with tempfile.TemporaryDirectory() as d:
            d = Path(d)
            code, printed, _ = self.run_check(d, d / "nowhere", "00" * 32)
            self.assertEqual(code, 3)
            self.assertIn("NOT RUN", printed)
            self.assertIn("is not a file", printed)
            self.assertNotIn("sha256 is", printed)
            code, printed, _ = self.run_check(d, self.fake_monerod(d, executable=False), "00" * 32)
            self.assertEqual(code, 3)
            self.assertIn("is not executable", printed)
            self.assertFalse((d / "started").exists())

    def test_story_19_21_a_port_already_in_use_is_not_run_by_name_and_no_daemon_starts(self):
        with tempfile.TemporaryDirectory() as d:
            d = Path(d)
            fake = self.fake_monerod(d)
            with mock.patch.object(M, "port_in_use", return_value=True):
                code, printed, out = self.run_check(d, fake, M.sha256_file(fake))
            self.assertEqual(code, 3)
            self.assertIn("NOT RUN", printed)
            self.assertIn(f"p2p port {M.PORTS['base']}", printed)
            self.assertFalse((d / "started").exists(), "the binary ran")
            self.assertFalse((d / "cache").exists())

    def test_story_19_21_port_in_use_sees_a_listening_socket(self):
        import socket
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            sock.listen(1)
            self.assertTrue(M.port_in_use(sock.getsockname()[1]))

    def test_story_19_21_the_hash_source_is_required(self):
        with contextlib.redirect_stderr(io.StringIO()):
            with self.assertRaises(SystemExit) as raised:
                M.main(["run", "--network", "stagenet", "--monerod", "x", "--monerod-sha256", "00", "--address", "x"])
        self.assertEqual(raised.exception.code, 2)

    def test_story_19_21_the_path_guards_refuse_the_repository_and_home(self):
        for bad in (M.REPO, M.REPO / "x", Path.home(), Path("/")):
            with self.assertRaises(SystemExit):
                M.guard_dir(bad, "work")
        M.guard_dir(Path.home() / "scratch-tmp" / "x", "work")


class Document(unittest.TestCase):
    def test_story_19_21_the_slots_are_listed_by_role_and_the_hold_fails_while_any_is_open(self):
        open_ = M.open_slots(TEXT)
        self.assertEqual(len(open_), len(set(open_)))
        for role in ("Monero watcher", "P2Pool watcher", "Release owner", "Release reader", "Announcer"):
            self.assertIn((role, "holder"), open_)
            self.assertIn((role, "deputy"), open_)
        self.assertNotIn("Decider", [r for r, _ in open_], "the decider is written by his role, not as a slot")
        with contextlib.redirect_stdout(io.StringIO()) as printed, contextlib.redirect_stderr(io.StringIO()):
            self.assertEqual(M.main(["slots"]), 0)
            self.assertEqual(M.main(["slots", "--require-names"]), 1)
        self.assertIn(f"open slots: {len(open_)}", printed.getvalue())

    def test_story_19_21_require_names_exits_0_when_no_slot_is_open(self):
        named = name_all(TEXT)
        with tempfile.TemporaryDirectory() as d:
            p = Path(d) / "doc.md"
            p.write_text(named)
            with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()):
                self.assertEqual(M.main(["slots", "--require-names", "--doc", str(p)]), 0)
                p.write_text(set_row(named, "Monero watcher", M.OPEN_SLOT, "A. Person"))
                self.assertEqual(M.main(["slots", "--require-names", "--doc", str(p)]), 1)
                p.write_text(set_row(named, "Monero watcher", "A. Person", "a. person"))
                self.assertEqual(M.main(["slots", "--require-names", "--doc", str(p)]), 1)

    def test_story_19_21_a_deputy_who_is_the_holder_is_an_open_deputy_slot(self):
        named = name_all(TEXT)
        self.assertEqual(M.open_slots(set_row(named, "Release reader", "A. Person", "A. Person")), [("Release reader", "deputy")])
        self.assertEqual(M.open_slots(set_row(named, "Release reader", "A. Person", "B. Person")), [])

    def test_story_19_21_an_empty_cell_of_the_role_table_is_an_open_slot(self):
        emptied = TEXT.replace("| <named by the founder> | <named by the founder> |\n| P2Pool watcher", "| <named by the founder> |  |\n| P2Pool watcher", 1)
        self.assertNotEqual(emptied, TEXT)
        self.assertIn(("Monero watcher", "deputy"), M.open_slots(emptied))
        named = name_all(TEXT)
        self.assertEqual(M.open_slots(named), [])
        self.assertEqual(M.open_slots(set_row(named, "Monero watcher", "A. Person", "")), [("Monero watcher", "deputy")])

    def test_story_19_21_a_role_row_with_fewer_cells_than_the_header_is_an_error_naming_the_row(self):
        lines = TEXT.splitlines()
        k = next(n for n, ln in enumerate(lines) if ln.startswith("| P2Pool watcher |"))
        lines[k] = "| P2Pool watcher | reads P2Pool's releases | <named by the founder> |"
        with tempfile.TemporaryDirectory() as d:
            p = Path(d) / "doc.md"
            p.write_text("\n".join(lines))
            with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()) as err:
                with self.assertRaises(SystemExit) as raised:
                    M.main(["slots", "--doc", str(p)])
            self.assertEqual(raised.exception.code, 2)
            self.assertIn("P2Pool watcher", err.getvalue())

    def test_story_19_21_the_cadence_is_said_the_same_way_in_sections_3_and_9_and_in_the_lead_time_record(self):
        cadence = "weekly, daily once a notice is inside `L`, before every AGC release, and on the day a Monero release names a fork height"
        sec3 = TEXT.split("## 3.")[1].split("## 4.")[0]
        sec9 = TEXT.split("## 9.")[1].split("## 10.")[0]
        record = (M.REPO / "testnet/results/story-19-21/lead-time.md").read_text()
        for name, text in (("section 3", sec3), ("section 9", sec9), ("lead-time.md", record)):
            self.assertIn(cadence, text, name)

    def test_story_19_21_the_document_says_the_controls_are_judged_by_the_refusal_reason(self):
        sec9 = TEXT.split("## 9.")[1].split("## 10.")[0]
        self.assertIn("judged by the reason", sec9)
        self.assertIn("a finding, not a green", sec9)

    def test_story_19_21_the_document_states_how_many_slots_are_open(self):
        self.assertIn(f"Open slots when this was written: {len(M.open_slots(TEXT))}", TEXT)

    def test_story_19_21_every_kind_of_change_has_an_owner_a_first_action_a_decision_and_a_cited_break(self):
        rows = M.path_rows(TEXT)
        names = list(M.roles(TEXT))
        for kind in KINDS_OF_THE_EPIC:
            matching = [r for r in rows if kind.lower() in r["Kind of change"].lower()]
            self.assertEqual(len(matching), 1, f"the table must have one row for: {kind}")
        extra = [r for r in rows if "no consensus change" in r["Kind of change"] or "above" in r["Kind of change"]]
        self.assertEqual(len(extra), 2, "a Monero release with no consensus change, and a version above the known maximum")
        for r in rows:
            self.assertIn(r["Owner role"], names, r["Kind of change"])
            self.assertTrue(r["First action"].strip(), r["Kind of change"])
            self.assertTrue(r["Decision, and who decides"].strip(), r["Kind of change"])
            self.assertTrue(r["Check before it ships"].strip(), r["Kind of change"])
            self.assertRegex(r["What breaks in AGC today"], r"\w+\.(rs|env|sh|md):\d+|toolchain/pins\.env|fetch_", r["Kind of change"])
        for kind in KINDS_OF_THE_EPIC:
            r = next(r for r in rows if kind.lower() in r["Kind of change"].lower())
            self.assertRegex(r["What breaks in AGC today"], r"\w+\.(rs|md|env):\d+", kind)

    def test_story_19_21_every_role_used_in_the_document_is_in_the_role_table(self):
        names = set(M.roles(TEXT))
        self.assertEqual(names, {"Monero watcher", "P2Pool watcher", "Release owner", "Release reader", "Announcer", "Decider"})
        for t in M.doc_tables(TEXT):
            if t["section"] in (3,):
                for row in t["rows"]:
                    self.assertTrue(any(n.lower() in row[2].lower() for n in names), row)

    def test_story_19_21_the_document_has_its_twelve_sections_and_is_marked_candidate(self):
        self.assertEqual([int(n) for n in re.findall(r"^## (\d+)\.", TEXT, re.M)], list(range(1, 13)))
        self.assertIn("[CANDIDATE]", TEXT.split("## 1.")[0])

    def test_story_19_21_the_rule_of_d_905_is_stated_in_one_ordered_list(self):
        sec7 = TEXT.split("## 7.")[1].split("## 8.")[0]
        self.assertRegex(sec7, r"(?m)^1\. \*\*AGC ships its release BEFORE a Monero fork that changes the proof of work or the formats\.\*\*")
        self.assertIn("AGC must ship first", sec7)
        self.assertIn("cannot promise", sec7)

    def test_story_19_21_L_is_the_shortest_notice_in_the_table_and_the_table_agrees_with_its_record(self):
        rows = M.lead_rows(TEXT)
        self.assertGreaterEqual(len(rows), 3)
        for r in rows:
            self.assertEqual(r["stated_days"], r["days"], r)
            self.assertTrue(r["source"].startswith("https://"), r)
        L = M.shortest_lead(rows)
        self.assertIn(f"`L = {L}` days", TEXT)
        record = (M.REPO / "testnet/results/story-19-21/lead-time.md").read_text()
        self.assertIn(f"`L = {L}` days", record)
        for r in rows:
            self.assertIn(r["release_date"], record)
            self.assertIn(r["fork_date"], record)

    def test_story_19_21_the_document_says_what_the_check_does_not_show_and_that_nothing_is_staffed(self):
        sec9 = TEXT.split("## 9.")[1].split("## 10.")[0]
        self.assertIn("What it does NOT show", sec9)
        self.assertIn("A run is never green unless it reached step 6", sec9)
        self.assertIn("reads NOT RUN", sec9)
        self.assertIn("not staffed", TEXT)
        self.assertIn("DW-1070", TEXT)


if __name__ == "__main__":
    unittest.main()
