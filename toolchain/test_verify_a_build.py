#!/usr/bin/env python3
"""The commands of docs/operations/verify-a-build.md, taken from the page and run on small stand-in files: unchanged files are accepted, and one
changed byte in any file is refused. No build, no network, no GitHub account.

    python3 toolchain/test_verify_a_build.py

The blocks are read from the page, so a command that changes there is the command that runs here. Not covered: GitHub's answer (a stand-in takes the
place of `gh`), and the two builds (`release_build.sh` and `release_smoke.sh` need Docker and are only looked at).
"""
import hashlib, io, os, re, shutil, subprocess, sys, tarfile, tempfile, unittest
from pathlib import Path

REPO = Path(__file__).resolve().parents[1]
PAGE = REPO / "docs" / "operations" / "verify-a-build.md"
RECIPE = REPO / "toolchain" / "release_inside.sh"
WORKFLOW = REPO / ".github" / "workflows" / "release-build.yml"
STEPS = ("checksums", "record", "build", "compare", "smoke")
# Typed here, not read from the page: a page that sends people to another repository must not pass.
PROJECT = "Aggora-Labs/Fvndamentvm-Aggora"
MEANT = "0123456789abcdef0123456789abcdef01234567"      # the commit the person means to get

# Takes the place of `gh attestation verify FILE --option value ...`. It accepts a file only if its digest is on record and the options are the
# ones the record was made under, so a page that drops or changes an option refuses the unchanged files and turns this test red.
STAND_IN_GH = """#!{python} -I
import hashlib, os, sys
args = sys.argv[1:]
if args[:2] != ["attestation", "verify"] or len(args) < 3 or len(args[3:]) % 2:
    sys.exit(1)
if dict(zip(args[3::2], args[4::2])) != {options!r}:
    sys.exit(1)
digest = hashlib.sha256(open(args[2], "rb").read()).hexdigest()
sys.exit(0 if digest in open({record!r}).read().split() else 1)
"""


def blocks(text):
    """The page's shell blocks by name. A block without a marker would never be run, so it is refused."""
    found = re.findall(r"^<!-- verify:([a-z]+) -->\n```sh\n(.*?)^```$", text, re.M | re.S)
    names = [name for name, _ in found]
    fences = re.findall(r"^```(\w*)$", text, re.M)[0::2]
    if names != list(STEPS) or fences != ["sh"] * len(STEPS):
        raise ValueError(f"the page's marked blocks are {names} of {len(fences)} fenced ones, this test runs {list(STEPS)}")
    return dict(found)


def archive_name():
    return f"agc-{MEANT[:12]}-linux-x86_64.tar.gz"


def files():
    return (archive_name(), "MANIFEST.txt", "packages.txt", "SHA256SUMS")


def write_sums(folder):
    """The recipe's own line, so that the list checked here holds what a release's list holds."""
    line = re.search(r'^\(cd /out && (sha256sum "\$name\.tar\.gz" [^>\n]*> SHA256SUMS)\)$', RECIPE.read_text(), re.M)
    if not line:
        raise ValueError(f"{RECIPE.name} no longer writes SHA256SUMS the way this test reads it")
    subprocess.run(["bash", "-c", f'name="{archive_name()[:-len(".tar.gz")]}"; {line.group(1)}'], cwd=folder, check=True)


def make_download(folder):
    folder.mkdir(parents=True)
    with tarfile.open(folder / archive_name(), "w:gz") as tar:
        body = b"a stand-in for a program\n"
        entry = tarfile.TarInfo(f"{archive_name()[:-len('.tar.gz')]}/bin/agc_node")
        entry.size = len(body)
        tar.addfile(entry, io.BytesIO(body))
    (folder / "MANIFEST.txt").write_text(f"commit {MEANT}\ntarget x86_64-unknown-linux-gnu\n")
    (folder / "packages.txt").write_text("libc6 0.0\n")
    write_sums(folder)


def flip(path, at):
    data = bytearray(path.read_bytes())
    data[at] ^= 1
    path.write_bytes(bytes(data))


class Page(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.home = Path(tmp.name)
        self.download = self.home / "agc-download"
        make_download(self.download)
        shutil.copytree(self.download, self.home / "agc-build")      # the person's own build of the same commit
        self.blocks = blocks(PAGE.read_text())
        record = self.home / "record"
        record.write_text("\n".join(hashlib.sha256((self.download / n).read_bytes()).hexdigest() for n in files()))
        ref = re.search(r"if: github\.ref == '([^']+)'", WORKFLOW.read_text()).group(1)
        options = {"--repo": PROJECT, "--signer-workflow": f"{PROJECT}/.github/workflows/{WORKFLOW.name}", "--source-ref": ref,
                   "--source-digest": MEANT}
        (self.home / "bin").mkdir()
        gh = self.home / "bin" / "gh"
        gh.write_text(STAND_IN_GH.format(python=sys.executable, options=options, record=str(record)))
        gh.chmod(0o755)

    def paste(self, script):
        """One block as a person pastes it, from the repository's folder ("still in the agc folder")."""
        env = {**os.environ, "HOME": str(self.home), "PATH": f"{self.home / 'bin'}{os.pathsep}{os.environ['PATH']}", "LC_ALL": "C"}
        r = subprocess.run(["bash", "-c", script], cwd=REPO, env=env, capture_output=True, text=True, timeout=120)
        return r.returncode, r.stdout + r.stderr

    # ---- what a person reads off each check ----
    def checksums(self):
        code, out = self.paste(self.blocks["checksums"])
        ok = re.findall(r"^(.+): OK$", out, re.M)
        return code == 0 and ok == list(files()[:3]), out

    def record(self):
        self.assertEqual(self.blocks["record"].count("COMMIT"), 1, "one place to put the commit in")
        code, out = self.paste(self.blocks["record"].replace("COMMIT", MEANT))
        said = re.findall(r"^(ACCEPTED|REFUSED): (.+)$", out, re.M)
        ok = re.findall(r"^(.+): OK$", out, re.M)
        return code == 0 and said == [("ACCEPTED", archive_name()), ("ACCEPTED", "SHA256SUMS")] and ok == list(files()[:3]), out

    def compare(self):
        code, out = self.paste(self.blocks["compare"])
        return code == 0 and "byte for byte identical" in out, out

    def checks(self):
        return (("checksums", self.checksums), ("GitHub's record", self.record), ("own build", self.compare))

    # ---- the tests ----
    def test_unchanged_files_are_accepted_by_all_three_checks(self):
        for name, check in self.checks():
            accepted, out = check()
            self.assertTrue(accepted, f"{name}:\n{out}")

    def test_one_changed_byte_in_any_file_is_refused_by_all_three_checks(self):
        for file in files():
            path = self.download / file
            whole = path.read_bytes()
            # In SHA256SUMS the first byte is a digit of the archive's checksum; the others are inside a name and at the end.
            for at in (0, len(whole) // 2, len(whole) - 1):
                flip(path, at)
                for name, check in self.checks():
                    with self.subTest(file=file, byte=at, check=name):
                        accepted, out = check()
                        self.assertFalse(accepted, out)
                path.write_bytes(whole)

    def test_the_refusal_is_the_one_the_page_describes(self):
        flip(self.download / archive_name(), 20)
        code, out = self.paste(self.blocks["checksums"])
        self.assertEqual(code, 1, out)
        self.assertIn(f"{archive_name()}: FAILED", out)
        _, out = self.record()
        self.assertIn(f"REFUSED: {archive_name()}", out)
        code, out = self.paste(self.blocks["compare"])
        self.assertEqual(code, 1, out)
        self.assertIn(f"`{archive_name()}`", out)

    def test_a_damaged_line_in_the_list_is_refused_by_the_command_itself(self):
        """Without `--strict`, `sha256sum -c` skips a line it cannot read and still ends with status 0, so the file on that line goes unchecked."""
        flip(self.download / archive_name(), 20)
        sums = self.download / "SHA256SUMS"
        sums.write_text("z" + sums.read_text()[1:])
        for block in ("checksums", "record"):
            script = self.blocks[block].replace("COMMIT", MEANT)
            code, out = self.paste(script)
            self.assertNotEqual(code, 0, f"{block}: {out}")
            self.assertEqual(self.paste(script.replace(" --strict", ""))[0], 0, f"{block}: the case no longer shows what --strict is for")

    def test_a_new_checksum_list_hides_a_change_from_the_first_check_only(self):
        """What the page says of checksums: whoever can change a file can write a new list for it."""
        flip(self.download / archive_name(), 20)
        write_sums(self.download)
        self.assertTrue(self.checksums()[0])
        accepted, out = self.record()
        self.assertFalse(accepted)
        self.assertEqual(re.findall(r"^REFUSED: (.+)$", out, re.M), [archive_name(), "SHA256SUMS"], out)
        self.assertFalse(self.compare()[0])


class NotRun(unittest.TestCase):
    """The blocks this test cannot run, and the names the page shares with the repository."""

    def setUp(self):
        self.blocks = blocks(PAGE.read_text())

    def test_every_block_is_a_shell_script(self):
        for name, block in self.blocks.items():
            r = subprocess.run(["bash", "-n"], input=block, capture_output=True, text=True)
            self.assertEqual(r.returncode, 0, f"{name}: {r.stderr}")

    def test_the_build_writes_where_the_compare_and_smoke_blocks_read(self):
        self.assertIn(f"git clone https://github.com/{PROJECT}.git agc", self.blocks["build"])
        self.assertIn("bash toolchain/release_build.sh ~/agc-build", self.blocks["build"])
        self.assertIn("release_compare.py ~/agc-build ~/agc-download", self.blocks["compare"])
        self.assertIn("bash toolchain/release_smoke.sh ~/agc-build", self.blocks["smoke"])
        for block in self.blocks.values():
            for script in re.findall(r"toolchain/[a-z_]+\.(?:sh|py)", block):
                self.assertTrue((REPO / script).is_file(), script)

    def test_a_block_without_a_marker_or_a_missing_one_is_refused(self):
        text = PAGE.read_text()
        for changed in (text + "\n```sh\ntrue\n```\n", text + "\n```\ntrue\n```\n", text.replace("<!-- verify:record -->", "")):
            with self.assertRaises(ValueError):
                blocks(changed)


if __name__ == "__main__":
    unittest.main()
