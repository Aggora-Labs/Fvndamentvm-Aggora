#!/usr/bin/env python3
"""Story 26.4 (DW-2337): `Resources/verify.sh` and `genesis/build.sh` refuse a listed throwaway city table and accept an unlisted one.

    python3 toolchain/test_throwaway_tables.py

It drives each script's `--throwaway-step` on COPIES in a temporary directory; the committed files are only read. It builds nothing and makes no key."""
import hashlib
import re
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
RESOURCES = ROOT / "Resources"
LIST = "throwaway-city-tables.sha256"
LOCALNET = "city-signing-keys-localnet.bin"
TABLES = ("city-signing-keys.bin", "city-signing-keys-testnet.bin")
SCRIPTS = (ROOT / "Resources/verify.sh", ROOT / "genesis/build.sh")


def sha(data):
    return hashlib.sha256(data).hexdigest()


def practice_rows():
    """The public keys of the published practice master, as the node's known answers pin them: (network, city, the 64 bytes)."""
    source = (ROOT / "node/applications/agc_node/src/city_ceremony/tests.rs").read_text()
    block = source.split("const KNOWN:", 1)[1].split("\n];", 1)[0]
    found = re.findall(r'\(\s*"(testnet|mainnet)",\s*(\d+),\s*"[0-9a-f]{160}",\s*"([0-9a-f]{64})",\s*"([0-9a-f]{64})",\s*\)', block)
    return [(network, int(city), bytes.fromhex(ed + slh)) for network, city, ed, slh in found]


class ThrowawayTables(unittest.TestCase):
    def copy(self):
        work = Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, work)
        for name in (LIST, LOCALNET, *TABLES):
            shutil.copyfile(RESOURCES / name, work / name)
        return work

    def run_step(self, script, work):
        return subprocess.run(["bash", str(script), "--throwaway-step", str(work)], capture_output=True, text=True)

    def assert_both(self, work, refused_with=None):
        for script in SCRIPTS:
            done = self.run_step(script, work)
            if refused_with is None:
                self.assertEqual(done.returncode, 0, f"{script.name}: {done.stderr}")
            else:
                self.assertNotEqual(done.returncode, 0, f"{script.name} accepted it")
                self.assertIn(refused_with, done.stderr, script.name)

    def test_the_committed_tables_are_accepted(self):
        self.assert_both(self.copy())

    def test_a_listed_whole_table_is_refused_and_named(self):
        for name in TABLES:
            work = self.copy()
            table = bytearray((work / name).read_bytes())
            table[5] ^= 1   # a table nothing else lists
            (work / name).write_bytes(table)
            self.assert_both(work)   # unlisted: accepted
            with (work / LIST).open("a") as f:
                f.write(f"{sha(table)}  a test's throwaway table\n")
            self.assert_both(work, f"{name} is a table made from a throwaway seed")

    def test_one_practice_key_in_a_table_is_refused(self):
        rows = practice_rows()
        self.assertEqual(len(rows), 8, "the known answers: four cities on two networks")
        for network, city, row in rows:
            name = TABLES[0] if network == "mainnet" else TABLES[1]
            work = self.copy()
            table = bytearray((work / name).read_bytes())
            table[city * 64:(city + 1) * 64] = row
            (work / name).write_bytes(table)
            self.assert_both(work, f"row {city} is a key made from a throwaway seed")

    def test_a_table_holding_a_published_localnet_key_is_refused(self):
        published = (RESOURCES / LOCALNET).read_bytes()
        last = len(published) // 64 - 1
        for name in TABLES:
            for row, half in ((0, 0), (8, 32), (last, 0), (last, 32)):   # one half of a hybrid key is enough
                with self.subTest(table=name, row=row, half=half):
                    work = self.copy()
                    table = bytearray((work / name).read_bytes())
                    at = row * 64 + half
                    table[at:at + 32] = published[at:at + 32]
                    (work / name).write_bytes(table)
                    self.assert_both(work, f"row {row} holds one of LocalNet's published keys")

    def test_a_missing_localnet_table_refuses(self):
        work = self.copy()
        (work / LOCALNET).unlink()
        self.assert_both(work, "FAILED")

    def test_the_list_carries_every_practice_row(self):
        listed = set(re.findall(r"(?m)^([0-9a-f]{64})  ", (RESOURCES / LIST).read_text()))
        for network, city, row in practice_rows():
            self.assertIn(sha(row), listed, f"{network} city {city}")

    def test_a_list_that_cannot_be_judged_refuses(self):
        for text in (None, "# comments alone\n", "not a hash line\n"):
            work = self.copy()
            if text is None:
                (work / LIST).unlink()
            else:
                (work / LIST).write_text(text)
            self.assert_both(work, "FAILED")

    def test_the_main_runs_call_the_step(self):
        self.assertRegex(SCRIPTS[0].read_text(), r"(?m)^throwaway_step \.$")
        self.assertRegex(SCRIPTS[1].read_text(), r"(?m)^throwaway_step Resources \|\| die ")


if __name__ == "__main__":
    unittest.main()
