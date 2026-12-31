#!/usr/bin/env python3
"""What mine_block.py and pay.py share: the release archive in an empty Ubuntu container, a seed node beside it, and the commands of a page
pasted into one shell of the container, as a reader types them. LocalNet and private-TestNet test tooling, `[CANDIDATE]`.

The containers and the shell are install_join.py's, so do not run this beside it (they share names, and it removes what it finds). Needs docker, and
the network only to put curl into the seed node's image; the private network itself is `--internal`.
"""
from __future__ import annotations

import argparse
import json
import re
import shlex
import shutil
import signal
import sys
import tempfile
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import install_join as j  # noqa: E402
import test_coins as t  # noqa: E402

USER = "reader"
NEW = j.PREFIX + "new"
DOWNLOAD = f"/home/{USER}/agc-download"      # where verify-a-build.md has the reader put the files
SEED_HTTP = 9005                             # the seed node's own port, asked for its tip
WALLET_PROGRAM = "bin/agc-wallet "

Fail = t.Fail


# ---- the page -----------------------------------------------------------------------------------------------------------------
def page_steps(text: str, tag: str, steps: tuple[str, ...]) -> dict[str, list[str]]:
    """The page's marked blocks, each as a list of commands, one a line."""
    out = {}
    for name, block in j.blocks(text, tag, steps).items():
        if "\\\n" in block:
            raise Fail(f"block `{name}` continues a line with a backslash: keep one command a line")
        out[name] = [line for line in block.splitlines() if line.strip() and not line.lstrip().startswith("#")]
    return out


def localize(command: str) -> str:
    """The page's test network names become LocalNet's: the one change a run on LocalNet makes."""
    command = command.replace("--network testnet", "--network localnet").replace("~/agc/testnet/", "~/agc/localnet/")
    return re.sub(r"--network test(?![a-z])", "--network local", command)


def fill(command: str, values: dict[str, str]) -> str:
    """The reader's values: the SEEDS line, HEIGHT and ADDRESS. Refuses a command that needs a value the run does not have."""
    if command.startswith("SEEDS="):
        if "SEEDS" not in values:
            raise Fail("the run has no first contact to put in SEEDS")
        return f"SEEDS='\"{values['SEEDS']}\"'"
    for name in ("HEIGHT", "ADDRESS"):
        if re.search(rf"\b{name}\b", command):
            if name not in values:
                raise Fail(f"the page's command {command!r} needs {name}, which the run does not have")
            command = re.sub(rf"\b{name}\b", values[name], command)
    return command


def with_passphrase(command: str) -> str:
    """No terminal in the container: a wallet command reads the throwaway passphrase from standard input."""
    if WALLET_PROGRAM not in command:
        return command
    lines = [t.PASSPHRASE] + ([t.PASSPHRASE, t.ACK] if re.search(r"\screate\b", command) else [])
    fed = "printf '%s\\n' " + " ".join(shlex.quote(x) for x in lines) + " | "
    return fed + command.replace(WALLET_PROGRAM, WALLET_PROGRAM + "--passphrase-stdin ")


def json_lines(out: str) -> list[dict]:
    found = []
    for line in out.splitlines():
        if line.startswith("{"):
            try:
                found.append(json.loads(line))
            except ValueError:
                raise Fail(f"a line that is not JSON: {line[:300]}") from None
    return found


def one_line(out: str) -> dict:
    found = json_lines(out)
    if len(found) != 1:
        raise Fail(f"{len(found)} JSON lines where one was expected:\n{out[-1500:]}")
    return found[0]


def judge_unpacked(out: str) -> t.Verdict:
    ok = len(re.findall(r"^\S.*: OK$", out, re.M))
    bad = re.findall(r"^\S.*: FAILED.*$", out, re.M)
    return t.verdict_of([f"{len(bad)} files FAILED: {bad[:3]}"] if bad else ([] if ok else ["sha256sum named no file OK"]), f"{ok} files of the archive match SHA256SUMS")


# ---- the containers -----------------------------------------------------------------------------------------------------------
class Box:
    """The newcomer: the pinned Ubuntu with nothing installed, holding the downloaded archive and nothing else. `started` and `stop` are what
    test_coins.carry_out needs."""

    stopped_words = "every container and network of the run is gone"

    def __init__(self, work: Path, archive: Path):
        self.work, self.archive = work, archive
        self.started: list[str] = []
        self.shell = None
        self.folder = ""     # the unpacked release folder, inside the container

    @staticmethod
    def missing() -> str | None:
        """What this machine lacks: then nothing runs, and nothing reads as failed."""
        if not shutil.which("docker"):
            return "docker is not installed"
        # On some systems the kernel's AppArmor rules stop a process in a container from signalling another one. The page's stop command then
        # fails there whatever the page says, so such a machine cannot judge the page.
        try:
            j.docker("run", "--rm", "--network", "none", "--label", j.LABEL, j.release_image(), "bash", "-c", "sleep 60 & kill $!", timeout=600)
        except j.Fail as why:
            return f"a process in a container here cannot stop another one: {str(why).strip()[-300:]}"
        return None

    def start(self) -> None:
        j.docker("info", "--format", "{{.MemTotal}}")
        j.cleanup()
        self.started.append("containers")
        j.docker("network", "create", "--internal", "--label", j.LABEL, "--subnet", j.SUBNET, j.NET)
        image = j.release_image()
        # The seed node's image: the same system with curl, which the run asks its tip with. The newcomer stays bare.
        builder = j.PREFIX + "builder"
        j.docker("run", "-d", "--name", builder, "--label", j.LABEL, image, "sleep", "infinity", timeout=1800)
        j.inside(builder, "apt-get update -qq\napt-get install -y -qq --no-install-recommends curl ca-certificates >/dev/null\n", timeout=1800)
        j.docker("commit", builder, j.BASE_IMAGE, timeout=1800)
        j.docker("rm", "-f", builder)
        j.docker("run", "-d", "--name", NEW, "--label", j.LABEL, "--network", j.NET, "--ip", j.IP["new"], image, "sleep", "infinity")
        j.inside(NEW, f"useradd --create-home --shell /bin/bash {USER}\nmkdir {DOWNLOAD}\n")
        j.docker("cp", str(self.archive), f"{NEW}:{DOWNLOAD}/{self.archive.name}", timeout=1800)
        j.inside(NEW, f"chown -R {USER}:{USER} {DOWNLOAD}\n")
        self.shell = j.Shell(NEW, USER, self.work / "run.log")

    def paste(self, name: str, command: str, timeout: float = 600) -> str:
        """One command in the reader's one shell: variables and the directory carry over. A command that fails ends the run."""
        return self.shell.run(name, command + "\n", timeout)

    def inside(self, script: str, check: bool = True, timeout: float = 600) -> str:
        """A command of the run's own, beside the reader's shell, in the release folder."""
        return j.inside(NEW, f"cd {shlex.quote(self.folder)}\n{script}\n", user=USER, check=check, timeout=timeout)

    def seed(self, network: str) -> tuple[str, str]:
        """The private network's seed node, from the archive's own programs. Returns (first contact, genesis id)."""
        j.docker("cp", f"{NEW}:{self.folder}/bin", str(self.work / "bin"), timeout=1800)
        key, genesis = j.start_seed("a", j.BASE_IMAGE, self.work, SEED_HTTP, "", network)
        return f"{key}::/ip4/{j.IP['a']}/tcp/18189", genesis

    def seed_tip(self) -> dict | None:
        return j.tip(j.PREFIX + "a", SEED_HTTP)

    def node_processes(self) -> int:
        return j.node_processes(NEW)

    def stop(self) -> list[str]:
        # The newcomer's own log, for whoever looks into a failed run; absent where the node never started.
        j.docker("cp", f"{NEW}:/home/{USER}/agc/node.out", str(self.work / "newcomer-node.out"), check=False)
        j.cleanup()
        left = [f"container {c}" for c in j.docker("ps", "-aq", "--filter", f"label={j.LABEL}").split()]
        return left + [f"network {n}" for n in j.docker("network", "ls", "-q", "--filter", f"name={j.NET}").split()]


# ---- the run ----------------------------------------------------------------------------------------------------------------------
class Reader:
    """Types a page's blocks into the box's shell and keeps what each command said."""

    def __init__(self, box, record, local: bool):
        self.box, self.record, self.local = box, record, local
        self.values: dict[str, str] = {}
        self.pasted = 0

    def command(self, block: str, command: str, timeout: float = 600) -> str:
        command = fill(localize(command) if self.local else command, self.values)
        self.pasted += 1
        start = time.monotonic()
        out = self.box.paste(f"{block}-{self.pasted}", with_passphrase(command), timeout)
        self.record.commands.append({"block": block, "command": t.redact(command), "seconds": round(time.monotonic() - start, 1), "output": t.redact(out)[-3000:]})
        return out

    def block(self, name: str, steps: dict[str, list[str]], timeout: float = 600) -> str:
        return "".join(self.command(name, c, timeout) for c in steps[name])

    def probe(self, command: str) -> dict | None:
        """The page's probe, asked by the run itself and allowed to fail while the node is starting."""
        command = localize(command) if self.local else command
        found = json_lines(self.box.inside(f"{command} 2>/dev/null || true", check=False))
        return found[-1] if found else None

    def wait(self, done, what: str, timeout: float = 900, pause: float = 3):
        end = time.monotonic() + timeout
        while True:
            got = done()
            if got:
                return got
            if time.monotonic() > end:
                raise Fail(f"not within {timeout:.0f} s: {what}")
            time.sleep(pause)

    def start_node(self, network: str, steps: dict[str, list[str]]) -> tuple[str, str]:
        """The page's `unpack`, then a seed node, then the page's `network` and `node`. Returns (genesis id, what the node block printed)."""
        r = self.record
        r.now = "download_unpacked"
        self.box.start()
        out = self.block("unpack", steps)
        self.box.folder = self.command("run", "pwd").strip().splitlines()[-1]
        if not r.judge("download_unpacked", judge_unpacked(out)):
            raise Fail("the download did not unpack whole")
        r.now = "private_network"
        self.values["SEEDS"], genesis = self.box.seed(network)
        self.block("network", steps)
        printed = self.block("node", steps)
        return genesis, printed

    def stop_node(self, steps: dict[str, list[str]]) -> None:
        r = self.record
        r.now = "page_stops_node"
        self.block("stop", steps, timeout=180)
        left = self.box.node_processes()
        r.judge("page_stops_node", (left == 0, f"{left} agc_node processes after the page's stop commands"))


def main(argv: list[str], *, doc: str, story: str, scope: str, checks: dict[str, str], pages: dict[str, Path], out: Path, play, box=Box) -> int:
    """`play(box, record, texts, measured)` is the page's own run; `texts` holds each page's text by its key."""
    ap = argparse.ArgumentParser(description=doc, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--archive", type=Path, help="the release archive agc-…-linux-x86_64.tar.gz (toolchain/release_build.sh writes it)")
    ap.add_argument("--work", type=Path, help="an empty or new directory for the log (default: a new temporary one)")
    ap.add_argument("--out", type=Path, default=out, help="the result file")
    ap.add_argument("--keep", action="store_true", help="keep the work directory after a PASS too")
    args = ap.parse_args(argv)

    record = t.Record(checks)
    measured: dict = {}
    result = {"story": story, "label": "[CANDIDATE]", "scope": scope, "started": time.strftime("%Y-%m-%d %H:%M:%S %z"), "commit": t.git("rev-parse", "HEAD"),
              "tree_dirty": bool(t.git("status", "--porcelain", "--", "testnet/scripts", *(str(p) for p in pages.values())))}
    start, work = time.monotonic(), None
    archive = args.archive.resolve() if args.archive else None
    if not archive or not archive.is_file() or not re.fullmatch(r"agc-.*\.tar\.gz", archive.name):
        record.error = t.redact(f"not run: --archive must name a release archive agc-….tar.gz, not {args.archive}")
        t.say(record.error)
    elif lacks := getattr(box, "missing", lambda: None)():
        record.error = f"not run: {lacks}"
        t.say(record.error)
    elif args.work and args.work.exists() and any(args.work.iterdir()):
        record.error = t.redact(f"not run: --work {args.work} is not empty")
        t.say(record.error)
    else:
        work = args.work.resolve() if args.work else Path(tempfile.mkdtemp(prefix="agc-download-"))
        work.mkdir(parents=True, exist_ok=True)
        t.say(f"work directory: {work}")
        result["work"] = t.redact(str(work))
        result["archive"] = {"name": archive.name, "sha256": t.sha256_file(archive)}
        for sig in (signal.SIGTERM, signal.SIGHUP):
            if signal.getsignal(sig) != signal.SIG_IGN:      # under nohup a hangup stays ignored
                signal.signal(sig, t.interrupt)
        world = box(work, archive)
        texts = {name: path.read_text() for name, path in pages.items()}
        t.carry_out(world, None, record, play=lambda: play(world, record, texts, measured))
        shutil.rmtree(work / "bin", ignore_errors=True)     # large; the log stays
    result.update(seconds=round(time.monotonic() - start), verdict=record.verdict(), error=record.error, measured=measured, checks=record.checks,
                  commands=record.commands)
    t.write_result(args.out, result)
    if work and result["verdict"] == "PASS" and not args.keep:
        shutil.rmtree(work)
    t.say(f"{result['verdict']} after {result['seconds']} s; {args.out}")
    return {"PASS": 0, "FAIL": 1, "NOT RUN": 2}[result["verdict"]]
