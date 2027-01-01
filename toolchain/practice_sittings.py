#!/usr/bin/env python3
"""Story 26.4: the practice run of docs/operations/testnet-key-sittings.md, by software.

    python3 toolchain/practice_sittings.py PATH/TO/agc_sign [--online-machine]
    python3 toolchain/practice_sittings.py --check-guide [--guide FILE]

The first form takes every command from the guide, runs sittings 1 to 4 in a temporary directory (folders stand in for the sticks) and checks what each
"Screen:" line of the guide says: a line missing, or a line more than the guide names, fails. The second reads the guide alone: it fails when a step has changed since this script learnt it, or when the one-page
checklist no longer names every step. No root, no network. About 20 minutes on an 8-thread laptop: the whole city table is derived five times.

What differs from the guide, and nothing else:
  * /media/ubuntu is a folder of the temporary directory; `umount` closes that folder; `sync` does nothing; `sudo poweroff` ends the shell and
    empties its home directory, as a live system forgets it.
  * Every key and seed is a rehearsal one: the key comment is "REHEARSAL, throwaway" (the guide's own practice rule), and sitting 4 runs with
    `--rehearsal` and file names ending `.rehearsal`.
  * The passphrases are random, held in memory, and reach the tool through `--passphrase-fd`, which the guide forbids in a real sitting. The prompts
    themselves are checked apart, at a pseudo-terminal, where only a WRONG or a MISMATCHED passphrase is ever typed: nothing is made there.
  * With --online-machine only: `--i-am-offline-anyway`, because the tool refuses to make or open a store beside a live network interface.
  * START steps 3, 4, 5, 7 and 8 need root or the live system and are NOT run; step 13's one line runs against a stand-in `lsblk`.
"""
import argparse
import atexit
import hashlib
import os
import pty
import re
import secrets
import select
import shutil
import signal
import subprocess
import sys
import tempfile
import time
from pathlib import Path

GUIDE = Path(__file__).resolve().parent.parent / "docs" / "operations" / "testnet-key-sittings.md"
COMMENT = "REHEARSAL, throwaway"
CITIES = 28414
TABLE_BYTES = CITIES * 64
ONE_PAGE_LINES = 45  # of the file
ONE_PAGE_PRINTED = 55  # an A4 sheet at about 100 characters a line

# The guide as this script knows it: the sha256 (first 12 characters) of each part. A changed part is refused until the code below that runs it is read
# again and its hash is put here. So no command of the guide, and no "Screen:" line, changes without this script.
PINS = {
    "RULES": "b8d2d390d75a",
    "BEFORE": "d4ef37cd9b6d",
    "START.0": "1844493d1d43", "START.1": "9dedd6be3599", "START.2": "ae40e20b6219", "START.3": "9d99cab6a7c9", "START.4": "9affa7e26699",
    "START.5": "0fede1784478", "START.6": "cc433dc14242", "START.7": "4080822712ac", "START.8": "49d372a6be09", "START.9": "cfb4f1238eb2",
    "START.10": "0bd4c81040f2", "START.11": "7765bf999e71", "START.12": "ae123bd319e6", "START.13": "62b3b505ce21",
    "S1.0": "8627038d2c9f", "S1.1": "23e2807705ac", "S1.2": "bcbc69d47f89", "S1.3": "8e230e80fd44", "S1.4": "cc399611d662", "S1.5": "2370d3479084",
    "S2.0": "3273968b0745", "S2.1": "ede199dc8db5", "S2.2": "000587a1ce4e", "S2.3": "a72fdd505a10", "S2.4": "a2cf1774607b", "S2.5": "2664bcfb0c27",
    "S2.6": "f3e935d8f55d", "S2.7": "2fcea2aa0966", "S2.8": "d4c3c41ed230", "S2.9": "117dfd69b0ed", "S2.10": "cbd17e7c0e24", "S2.11": "a3ef602c8835",
    "S2.12": "31459867e51f",
    "S3.0": "e3835fdc98b2", "S3.1": "038530659379", "S3.2": "12765e35a44f", "S3.3": "04038d1507fb", "S3.4": "feb60c286f2d", "S3.5": "261e3660ef68",
    "S3.6": "f3e935d8f55d", "S3.7": "40e8751649e4", "S3.8": "d4c3c41ed230", "S3.9": "ea26a9f16b3a", "S3.10": "c22d08fb2b9f", "S3.11": "ed2b9e33a7de",
    "S3.12": "3c44cc9b23fd",
    "S4.0": "2c74a04bb84c", "S4.1": "cbbe4b9ca258", "S4.2": "5f06a2c2b845", "S4.3": "3a08d4798736", "S4.4": "7dc099b7efaa", "S4.5": "a76c943ae33c",
    "S4.6": "b589ed57c419", "S4.7": "69ac2011e776", "S4.8": "de073aef1342", "S4.9": "fa681d28866d", "S4.10": "65d03aefb636", "S4.11": "d52f83bf9133",
    "S4.12": "94c753b995b0", "S4.13": "64d6e8aa5f75", "S4.14": "f7d7a3995dbc", "S4.15": "6d9f63780cec", "S4.16": "3e7be2686936",
}

SECTIONS = {"## Rules for every sitting": "RULES", "## Before the first day": "BEFORE", "## START": "START", "## Sitting 1": "S1",
            "## Sitting 2": "S2", "## Sitting 3": "S3", "## Sitting 4": "S4"}
COMMAND = re.compile(r"^(~/agc_sign |sudo |swapon |echo |ulimit |rfkill |ip |cp |chmod |sha256sum |ldd |umount |cd |mkdir |ls |rm |n=0;|\[ "
                     r"|(ORIG|SPARE|D|P|S|ONES|KEY)=\S)|^sync$")


class Fail(Exception):
    pass


def check(ok, what, seen=""):
    if not ok:
        raise Fail(what + (f"\n--- the screen showed ---\n{seen}" if seen else ""))


# ---- reading the guide -------------------------------------------------------------------------------------------------------------------

def parse(text):
    """{part id: its text}: each run section's preamble is `.0`, each numbered step `.N`."""
    parts, section, step = {}, None, 0
    for line in text.splitlines():
        if line.startswith("## "):
            section = next((v for k, v in SECTIONS.items() if line.startswith(k)), None)
            step = 0
        if section is None:
            continue
        if section in ("RULES", "BEFORE"):
            key = section
        else:
            m = re.match(r"(\d+)\. ", line)
            if m:
                step = int(m.group(1))
            key = f"{section}.{step}"
        parts[key] = parts.get(key, "") + line.rstrip() + "\n"
    return {k: v.strip() for k, v in parts.items()}


def digest(text):
    return hashlib.sha256(text.encode()).hexdigest()[:12]


def items(part):
    """A step in its own order: ("cmd", line to type) and ("screen", what the guide says shows)."""
    out = []
    for line in part.splitlines():
        before, mark, after = line.partition("**Screen:**")
        out += [("cmd", c) for c in before.split("`")[1::2] if COMMAND.search(c)]
        if mark:
            out.append(("screen", after.strip()))
    return out


def commands(parts, key):
    return [v for kind, v in items(parts[key]) if kind == "cmd"]


def count(parts, section):
    return max(int(k.split(".")[1]) for k in parts if k.startswith(section + "."))


def check_guide(text):
    """Every way the guide and this script could have drifted apart. Returns the faults."""
    faults = []
    parts = parse(text)
    for key in sorted(set(parts) | set(PINS)):
        if key not in parts:
            faults.append(f"{key} is gone from the guide: take its code out of toolchain/practice_sittings.py")
        elif digest(parts[key]) != PINS.get(key):
            faults.append(f'{key} has changed: read what runs it in toolchain/practice_sittings.py, correct it, then pin "{key}": "{digest(parts[key])}"')
    # The key comment a command seals is the one its screen lines name.
    for section, role in (("S2", "foundation"), ("S3", "founder")):
        both = parts.get(f"{section}.2", "")
        said = re.search(r'--comment "([^"]+)"', both)
        if not said or f"`{role} {said.group(1)}`" not in both or f"`{role} {said.group(1)}`" not in parts.get(f"{section}.4", ""):
            faults.append(f"{section} steps 2 and 4: the screen does not end with the comment the command seals")
    faults += check_one_page(text, parts)
    return faults


def check_one_page(text, parts):
    """The checklist at the top: short enough for one sheet, and every step of every section, by number, in order."""
    head = re.search(r"^## One page.*?(?=^## )", text, re.M | re.S)
    if not head:
        return ["the guide has no `## One page` checklist"]
    page = head.group(0).strip().splitlines()
    faults = []
    if len(page) > ONE_PAGE_LINES:
        faults.append(f"the checklist is {len(page)} lines; one sheet holds {ONE_PAGE_LINES}")
    printed = sum(1 + len(line) // 100 for line in page)
    if printed > ONE_PAGE_PRINTED:
        faults.append(f"the checklist prints as about {printed} lines; one sheet holds {ONE_PAGE_PRINTED}")
    if "STOP" not in head.group(0):
        faults.append("the checklist does not say the stop rule")
    named = {}
    section = None
    for line in page:
        m = re.match(r"\*\*(START|Sitting [1-4])\b", line)
        if m:
            section = {"START": "START"}.get(m.group(1), "S" + m.group(1)[-1])
        elif line.startswith("**"):
            section = None
        if section:
            named.setdefault(section, []).extend(int(n) for n in re.findall(r"(?:^- \[ \] |· )(\d+) ", line))
    for section in ("START", "S1", "S2", "S3", "S4"):
        want = list(range(1, count(parts, section) + 1))
        if named.get(section) != want:
            faults.append(f"the checklist names steps {named.get(section)} for {section}; the guide has {want[0]} to {want[-1]}, in that order")
    return faults


# ---- the laptop, the sticks and the shell ---------------------------------------------------------------------------------------------------

class Laptop:
    def __init__(self, tool, work, online):
        self.work, self.online = work, online
        self.media, self.drawer, self.home = work / "media", work / "drawer", work / "home"
        for d in (self.media, self.drawer):
            d.mkdir(mode=0o700)
        public = self.drawer / "AGC-PUBLIC" / "tool"
        public.mkdir(parents=True)
        shutil.copyfile(tool, public / "agc_sign")
        self.tool = public / "agc_sign"
        self.tool.chmod(0o700)
        self.paper_hash = hashlib.sha256(self.tool.read_bytes()).hexdigest()
        self.shell = None
        self.passphrase = None
        self.timings = []
        self.step = ""

    # -- power and sticks
    def power_on(self):
        check(self.shell is None, "the laptop is already on")
        self.home.mkdir(mode=0o700)
        env = {"HOME": str(self.home), "PATH": "/usr/sbin:/usr/bin:/sbin:/bin", "LANG": "C.UTF-8", "LC_ALL": "C.UTF-8", "AGC_MEDIA": str(self.media)}
        self.shell = subprocess.Popen(["bash", "--norc", "--noprofile"], cwd=self.home, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                      stderr=subprocess.STDOUT, start_new_session=True)
        # `umount` closes a stick's folder (and fails, as the real one does, while the shell stands in it); `sync` has nothing to do here.
        self.raw('umount() { local d; for d in "$@"; do case "$d" in "$AGC_MEDIA"/*) ;; *) echo "not a stick: $d"; return 1;; esac; '
                 'case "$PWD/" in "$d"/*) echo "umount: $d: target is busy"; return 1;; esac; [ -x "$d" ] || { echo "not mounted: $d"; return 1; }; '
                 'chmod 000 "$d"; done; }; sync() { :; }')

    def power_off(self):
        check(self.shell is not None, "the laptop is already off")
        self.shell.stdin.close()
        self.shell.wait(timeout=10)
        self.shell = None
        for stick in sorted(self.media.iterdir()):
            stick.chmod(0o700)
            stick.rename(self.drawer / stick.name)
        shutil.rmtree(self.home)

    def insert(self, *labels):
        for label in labels:
            (self.drawer / label).mkdir(exist_ok=True)
            (self.drawer / label).rename(self.media / label)
        inside = {p.name for p in self.media.iterdir()}
        secret = {n for n in inside if re.match(r"AGC-(FND|CHK|SEED)-", n)}
        check(not (secret and "AGC-PUBLIC" in inside), f"AGC-PUBLIC is in the laptop beside {sorted(secret)}")
        kinds = {n.rsplit("-", 1)[0] for n in secret}
        check(len(kinds) <= 1, f"sticks of two secrets are in the laptop: {sorted(secret)}")

    def pull(self, *labels):
        for label in labels:
            stick = self.media / label
            check(stick.stat().st_mode & 0o777 == 0, f"{label} is pulled out while still mounted: the guide is missing its umount")
            stick.chmod(0o700)
            stick.rename(self.drawer / label)

    # -- the shell
    def raw(self, line):
        """Types one line; returns (exit status, what showed)."""
        marker = "@@" + secrets.token_hex(8)
        self.shell.stdin.write(f'{{ {line}\n}} </dev/null 2>&1; echo "{marker} $?"\n'.encode())
        self.shell.stdin.flush()
        seen = []
        while True:
            got = self.shell.stdout.readline().decode(errors="replace")
            check(got != "", f"the shell ended while running: {line}", "".join(seen))
            at = got.find(marker)
            if at >= 0:
                seen.append(got[:at])
                return int(got[at + len(marker):]), "".join(seen)
            seen.append(got)

    def real(self, command):
        """The guide's line as this run types it: only the differences the module's head lists."""
        line = command.replace("/media/ubuntu", str(self.media))
        check("/media/ubuntu" not in line and "mainnet" not in line and "--passphrase-fd" not in line and "offline-anyway" not in line,
              f"this script does not run such a line: {command}")
        line = re.sub(r'--comment "[^"]*"', f'--comment "{COMMENT}"', line)
        word = re.search(r"~/agc_sign ([a-z-]+)", line)
        if not word:
            return line
        extra = ""
        if word.group(1) in ("keygen", "city-seed-make", "city-table", "city-table-verify") and self.online:
            extra += " --i-am-offline-anyway"
        if word.group(1) in ("keygen", "city-key-public", "foundation-pay", "checkpoint", "city-seed-make", "city-table", "city-table-verify"):
            extra += ' --passphrase-fd 3 3< <(printf "%s\\n" "$AGC_PRACTICE_PASSPHRASE")'
        if line.startswith("S=$("):
            check(line.endswith(")"), f"cannot read this line: {command}")
            return line[:-1] + extra + ")"
        return line + extra

    def type(self, command, status=0):
        if command == "sudo poweroff":
            self.power_off()
            return ""
        check(not command.startswith("sudo "), f"this script does not run {command}")
        line = self.real(command)
        start = time.monotonic()
        code, seen = self.raw(line)
        took = time.monotonic() - start
        word = re.search(r"~/agc_sign ([a-z-]+)", command)
        if word:
            self.timings.append((self.step, word.group(1), took))
            print(f"    {self.step:<9} agc_sign {word.group(1):<18} {took:8.1f} s", flush=True)
        check(code == status, f"{self.step}: exit status {code}, not {status}: {command}", seen)
        return seen

    def secret(self, value):
        """The passphrase of the next keys: a variable of the shell, typed into each new one (never written, never an argument of a program)."""
        self.passphrase = value
        if self.shell:
            self.raw(f"AGC_PRACTICE_PASSPHRASE={value}")

    def play(self, script):
        """Types a step's commands in order; returns one screen for each "Screen:" line, and what showed after the last."""
        screens, seen = [], ""
        for kind, value in script:
            if kind == "cmd":
                seen += self.type(value)
            else:
                screens.append(seen)
                seen = ""
        return screens, seen


def lines(seen):
    return [line.strip() for line in seen.splitlines() if line.strip()]


def exactly(seen, *patterns):
    """The screen holds these lines and NO other (rule 1: anything else is a STOP). Each pattern is a regular expression a whole line matches; one that
    starts with `+` stands for one line or more. The one line this run adds itself, the warning of --i-am-offline-anyway, is set aside."""
    said = [line for line in lines(seen) if not line.startswith("warning: --i-am-offline-anyway:")]
    at = 0
    for pattern in patterns:
        many, pattern = pattern.startswith("+"), pattern.lstrip("+")
        check(at < len(said) and re.fullmatch(pattern, said[at]), f"the screen has no line `{pattern}` where the guide puts it", seen)
        at += 1
        while many and at < len(said) and re.fullmatch(pattern, said[at]):
            at += 1
    check(at == len(said), f"the screen shows a line the guide does not name: {said[at:][:1]}", seen)


# ---- the prompts, at a terminal (nothing is ever made there) --------------------------------------------------------------------------------

def at_a_terminal(laptop, command, answers, variables):
    """Runs the guide's line, unchanged but for --online-machine, with a terminal; answers each prompt; returns (status, the screen)."""
    line = command.replace("/media/ubuntu", str(laptop.media))
    if laptop.online and re.search(r"~/agc_sign (keygen|city-seed-make|city-table|city-table-verify) ", line):
        line += " --i-am-offline-anyway"
    env = {"HOME": str(laptop.home), "PATH": "/usr/bin:/bin", "LANG": "C.UTF-8", **variables}
    pid, fd = pty.fork()
    if pid == 0:
        os.chdir(laptop.home)
        os.execve("/bin/bash", ["bash", "--norc", "--noprofile", "-c", line], env)
    seen, answered, pending = "", 0, list(answers)
    deadline = time.monotonic() + 300
    while True:
        if time.monotonic() > deadline:
            os.kill(pid, signal.SIGKILL)
            check(False, f"nothing more on the terminal: {command}", seen)
        if not select.select([fd], [], [], 1)[0]:
            continue
        try:
            got = os.read(fd, 4096)
        except OSError:
            break
        if not got:
            break
        seen += got.decode(errors="replace").replace("\r", "")
        if pending and re.search(r"passphrase( again)?: $", seen[answered:]):
            time.sleep(0.2)
            os.write(fd, (pending.pop(0) + "\n").encode())
            answered = len(seen)
    _, status = os.waitpid(pid, 0)
    os.close(fd)
    return os.waitstatus_to_exitcode(status), seen


def prompts_of_a_new_store(laptop, command, target, variables):
    """A creating command: both prompts in their words, and two different entries make nothing (rule 1's first exception)."""
    code, seen = at_a_terminal(laptop, command, [secrets.token_hex(16), secrets.token_hex(16)], variables)
    check(code != 0, f"two different passphrases were accepted: {command}", seen)
    exactly(seen, r"new key store passphrase:", r"the same passphrase again:", r"agc_sign: the two passphrases differ: nothing is sealed")
    check(not target.exists(), f"{target.name} was made although the passphrases differ", seen)


def prompt_of_a_store(laptop, command, variables):
    """An opening command: the prompt in its words, and a wrong passphrase makes nothing (rule 1's second exception)."""
    code, seen = at_a_terminal(laptop, command, [secrets.token_hex(16)], variables)
    exactly(seen, r"key store passphrase:", r"agc_sign: .*the key store does not open: a wrong passphrase, or the store was edited")
    check(code != 0, f"a wrong passphrase was accepted: {command}", seen)


# ---- START ------------------------------------------------------------------------------------------------------------------------------

def start(laptop, parts, sticks, also=()):
    """START, as far as software can: steps 2, 6, 9, 10, 11, 12 and 13. `also` are the lines sitting 4 adds at step 9."""
    laptop.power_on()
    laptop.step = "START"
    if laptop.passphrase:
        laptop.secret(laptop.passphrase)
    # 2: the keyboard test, with letters and signs no passphrase holds here.
    typed = "abcXYZ 0123 !@#$%^&*()-=[];,./"
    code, seen = laptop.raw(f"echo '{typed}'")
    check(code == 0 and seen == typed + "\n", "START 2: the echo is not what was typed", seen)
    # 6
    screens, _ = laptop.play(items(parts["START.6"]))
    check(lines(screens[0]) == ["0"], "START 6: ulimit -c is not 0", screens[0])
    # 9
    laptop.insert("AGC-PUBLIC")
    for command in commands(parts, "START.9"):
        laptop.type(command)
    for command in also:
        laptop.type(command)
    # 10
    screens, _ = laptop.play(items(parts["START.10"]))
    check(screens[0].split()[:1] == [laptop.paper_hash], "START 10: not the paper's sha256", screens[0])
    # 11: grep ends 1 when it finds nothing, which is the good case.
    command, = commands(parts, "START.11")
    seen = laptop.type(command, status=1)
    check(seen == "", "START 11: a library is missing", seen)
    # 12
    umount, = commands(parts, "START.12")
    laptop.type(umount)
    laptop.pull("AGC-PUBLIC")
    laptop.insert(*sticks)
    # 13: the guide's one line against a stand-in lsblk (USB stick mounted; the laptop's own disk mounted; nothing mounted).
    command, = commands(parts, "START.13")
    for mounted, want in (("/dev/sdb1", ["OK"]), ("/dev/sdb1 /dev/nvme0n1p2", ["/dev/nvme0n1p2", "STOP"]), ("", ["STOP"])):
        fake = ('lsblk() { case "$*" in *MOUNTPOINT*) for d in ' + mounted + '; do echo "$d /somewhere"; done; echo "/dev/sda ";; '
                '*sdb1) echo; echo usb;; *) echo; echo nvme;; esac; }')
        code, seen = laptop.raw(f"( {fake}\n{command}\n)")
        check(lines(seen) == want, f"START 13: with {mounted or 'nothing'} mounted the line says {lines(seen)}, not {want}", seen)


# ---- sittings 2 and 3 (and, on the practice stick, inside sitting 1) ------------------------------------------------------------------------

def key_sitting(laptop, parts, section, sticks, practice=None, started=False):
    """`practice` is None for the sitting itself; in sitting 1 it is (the two ORIG/SPARE lines, the umount line). `started`: START is already done."""
    role = {"S2": "foundation", "S3": "founder"}[section]
    public = {"S2": "foundation.hybrid.pub", "S3": "checkpoint.hybrid.pub"}[section]
    store = f"{role}-testnet.store"
    kind = {"S2": "foundation-payment", "S3": "checkpoint"}[section]
    tag = ("S1:" if practice else "") + section

    def step(n):
        laptop.step = f"{tag}.{n}"
        print(f"  {tag} step {n}", flush=True)
        return items(parts[f"{section}.{n}"])

    def swapped(script):
        """The practice differences of sitting 1 step 3."""
        out = []
        for what, value in script:
            if practice and what == "cmd":
                for name, line in zip(("ORIG=", "SPARE="), practice[0]):
                    if value.startswith(name):
                        value = line
                if value.startswith("umount "):
                    value = practice[1]
            out.append((what, value))
        return out

    variables_lines = [c for c in commands(parts, f"{section}.1") if c.startswith(("ORIG=", "SPARE="))]
    laptop.secret("practice-" + secrets.token_hex(24))
    if not started:
        start(laptop, parts, sticks)
    orig, spare = ((laptop.media / "AGC-PRACT" / line.rsplit("/", 1)[1] for line in practice[0]) if practice
                   else (laptop.media / s for s in sticks))
    variables = {"ORIG": str(orig), "SPARE": str(spare)}
    comment = COMMENT

    script = swapped(step(1))
    screens, _ = laptop.play(script)
    check(lines(screens[0]) == [f"{orig}:", f"{spare}:"], f"{tag}.1: the two folders are not empty", screens[0])

    script = step(2)
    command, = [v for w, v in script if w == "cmd"]
    prompts_of_a_new_store(laptop, command, orig / store, variables)
    screens, _ = laptop.play(script)
    exactly(screens[0], r"made a hybrid key: .*", rf"agc-hybrid-v1 [0-9a-f]+ [0-9a-f]+ {role} {comment}", r"SHA256:\S+")
    fingerprint = lines(screens[0])[-1]
    step(3)

    screens, _ = laptop.play(step(4))
    check(lines(screens[0]) == [f"{fingerprint} {role} {comment}"], f"{tag}.4: not the paper's fingerprint and `{role} {comment}`", screens[0])

    laptop.play(swapped(step(5)))
    check(laptop.shell is None, f"{tag}.5 does not end with the laptop off")

    step(6)
    start(laptop, parts, sticks)
    # "Type the ORIG= and SPARE= lines of step 1 again (this time ls lists two files in each)."
    for command in swapped([("cmd", c) for c in variables_lines]):
        laptop.type(command[1])
    seen = laptop.type("ls $ORIG $SPARE")
    said = lines(seen)  # `ls` orders by the locale, so each folder's two names are compared as a set.
    check(len(said) == 6 and said[0] == f"{orig}:" and said[3] == f"{spare}:" and set(said[1:3]) == set(said[4:]) == {public, store},
          f"{tag}.6: not two files in each", seen)

    seven = step(7)
    typed = [v for w, v in seven if w == "cmd"]
    d, p, s, test = typed
    screens, _ = laptop.play(seven)
    check(lines(screens[0]) == [f"{orig} 128"], f"{tag}.7: not the stick's folder and 128", screens[0])
    exactly(screens[1], rf"fingerprint {re.escape(fingerprint)} {role}")
    check(lines(screens[2]) == ["MATCH"], f"{tag}.7: not MATCH", screens[2])
    prompt_of_a_store(laptop, s, {**variables, "D": str(orig)})

    # "Test the backup: type D=$SPARE, then the last three lines of step 7 again. Screen: the same, with the spare stick's folder."
    eight = step(8)
    d_spare, = [v for w, v in eight if w == "cmd" and v.startswith("D=")]
    laptop.type(d_spare)
    seen = laptop.type(p)
    check(lines(seen) == [f"{spare} 128"], f"{tag}.8: not the spare stick's folder and 128", seen)
    exactly(laptop.type(s), rf"fingerprint {re.escape(fingerprint)} {role}")
    seen = laptop.type(test)
    check(lines(seen) == ["MATCH"], f"{tag}.8: not MATCH", seen)

    def signed(screens):
        # Sitting 2's screen names the one warning; sitting 3's says "one or more lines starting warning:". What is to be signed comes before the
        # warning for a checkpoint and after it for a payment.
        shown = (rf"to be signed on LocalNet: {kind}", r"+(?!warning:|wrote )\w+: .*")
        exactly(screens[0], *{"S2": (r"warning: --no-policy-check.*", *shown), "S3": (*shown, r"+warning:.*")}[section], r"wrote .*")
        exactly(screens[1], rf"{kind} on LocalNet \(genesis [0-9a-f]+\): .*accepts its 1 signature\(s\).*", r"fields: .*")

    nine = step(9)
    sign, = [v for w, v in nine if w == "cmd" and "--key-file" in v]
    screens, _ = laptop.play(nine)
    signed(screens)
    prompt_of_a_store(laptop, sign.replace("~/test.hex", "~/probe.hex"), {**variables, "ONES": "01" * 32})
    check(not (laptop.home / "probe.hex").exists(), f"{tag}.9: a wrong passphrase wrote a file")

    # "repeat the last three commands of step 9 (rm, the signature, verify) with $SPARE in place of $ORIG."
    step(10)
    again = [v.replace("$ORIG", "$SPARE") for w, v in nine if w == "cmd"][-3:]
    check(again[0].startswith("rm ") and "--key-file $SPARE/" in again[1] and " verify " in again[2], f"{tag}.10: step 9's last three commands moved")
    laptop.type(again[0])
    signed([laptop.type(again[1]), laptop.type(again[2])])

    eleven = step(11)
    if not practice:
        script = [v for w, v in eleven if w == "cmd"]
        cp_home, sync, umount, mkdir, cp_public, fp, ls = script
        for command in (cp_home, sync, umount):
            laptop.type(command)
        laptop.pull(*sticks)
        laptop.insert("AGC-PUBLIC")
        for command in (mkdir, cp_public):
            laptop.type(command)
        seen = laptop.type(fp)
        check(lines(seen) == [f"{fingerprint} {role} {comment}"], f"{tag}.11: not the paper's fingerprint", seen)
        seen = laptop.type(ls)
        check(public in lines(seen) and all(n.endswith(".pub") for n in lines(seen)), f"{tag}.11: AGC-PUBLIC holds more than .pub files", seen)

    twelve = swapped(step(12))
    laptop.play(twelve)
    check(laptop.shell is None, f"{tag}.12 does not end with the laptop off")
    return fingerprint


# ---- the city seed (sitting 4, and its rehearsal in sitting 1 step 4) -----------------------------------------------------------------------

def table_hash(path):
    data = path.read_bytes()
    check(len(data) == TABLE_BYTES, f"{path.name} is {len(data)} bytes, not {TABLE_BYTES}")
    return hashlib.sha256(data).hexdigest()


def seed_made(seen):
    exactly(seen, r"made a city-key seed store\..*", r"seed store: .*", r"network: testnet", rf"cities: 0\.\.{CITIES} \({CITIES} cities\)",
             r"kind: rehearsal", r"seed-id: \S{16}")
    return lines(seen)[-1].split()[-1]


def table_made(seen, seed_id, name):
    said = lines(seen)
    for done in (500, CITIES):
        check(f"derived {done} of {CITIES} cities" in said, f"no `derived {done} of {CITIES} cities`", seen)
    exactly(seen, r"+derived \d+ of \d+ cities", r"part: .*", r"network: testnet", r"cities: .*", r"kind: rehearsal", rf"seed-id: {seed_id}",
             rf"[0-9a-f]{{64}}  {re.escape(name)}")


def joined(seen, path):
    digest_of = table_hash(path)
    exactly(seen, rf"wrote {TABLE_BYTES} bytes .*", rf"{digest_of}  {re.escape(path.name)}", r"table: .*", r"kind: rehearsal")
    return digest_of


def checked(seen, digest_of):
    exactly(seen, rf"sha256 {digest_of}", rf"ok: {CITIES} rows of 64 bytes, every half distinct")


def verified(seen, seed_id):
    exactly(seen, rf"+verified \d+ of {CITIES} cities", rf"ok: cities 0\.\.{CITIES} of .* equal what seed {seed_id} derives for testnet")


def rehearsal(command):
    """Sitting 4's line as a rehearsal: the flag, and every file name the seed reaches ends `.rehearsal`."""
    names = {"testnet-city-table.bin.sha256": "testnet-city-table.bin.rehearsal.sha256.rehearsal",
             "testnet-city-table.bin": "testnet-city-table.bin.rehearsal", "testnet-city.seedstore": "testnet-city.seedstore.rehearsal",
             "testnet-city.part": "testnet-city.part.rehearsal"}
    command = re.sub("|".join(re.escape(n) for n in names), lambda m: names[m.group(0)], command)
    return command.replace(" city-seed-make ", " city-seed-make --rehearsal ")


def sitting_1_city(laptop, parts):
    laptop.step = "S1.4"
    print("  S1 step 4", flush=True)
    laptop.secret("practice-" + secrets.token_hex(24))
    start(laptop, parts, ["AGC-PRACT"])
    laptop.step = "S1.4"
    mkdir, make, table, join, look, verify = commands(parts, "S1.4")
    laptop.type(mkdir)
    seed_id = seed_made(laptop.type(make))
    table_made(laptop.type(table), seed_id, "practice.part.rehearsal")
    digest_of = joined(laptop.type(join), laptop.home / "city" / "practice-table.rehearsal")
    checked(laptop.type(look), digest_of)
    verified(laptop.type(verify), seed_id)


def sitting_4(laptop, parts):
    sticks = ["AGC-SEED-1", "AGC-SEED-2"]
    orig, spare = (laptop.media / s for s in sticks)
    variables = {"ORIG": str(orig), "SPARE": str(spare)}

    def step(n):
        laptop.step = f"S4.{n}"
        print(f"  S4 step {n}", flush=True)
        return [(w, rehearsal(v) if w == "cmd" else v) for w, v in items(parts[f"S4.{n}"])]

    def only(n):
        return [v for w, v in step(n) if w == "cmd"]

    laptop.secret("practice-" + secrets.token_hex(24))
    start(laptop, parts, sticks)
    one = only(1)
    for command in one:
        laptop.type(command)

    two = step(2)
    make, = [v for w, v in two if w == "cmd"]
    prompts_of_a_new_store(laptop, make, orig / "testnet-city.seedstore.rehearsal", variables)
    screens, _ = laptop.play(two)
    seed_id = seed_made(screens[0])
    step(3)
    laptop.play(step(4))

    five = step(5)
    derive, = [v for w, v in five if w == "cmd"]
    prompt_of_a_store(laptop, derive, variables)
    screens, _ = laptop.play(five)
    table_made(screens[0], seed_id, "testnet-city.part.rehearsal")

    table = laptop.home / "city" / "testnet-city-table.bin.rehearsal"
    screens, _ = laptop.play(step(6))
    digest_of = joined(screens[0], table)
    step(7)
    screens, _ = laptop.play(step(8))
    checked(screens[0], digest_of)

    sync, umount, mkdir, cp, sync_2, umount_public, off = only(9)
    for command in (sync, umount):
        laptop.type(command)
    laptop.pull(*sticks)
    laptop.insert("AGC-PUBLIC")
    for command in (mkdir, cp, sync_2, umount_public, off):
        laptop.type(command)
    check(laptop.shell is None, "S4.9 does not end with the laptop off")

    # "START again. At START step 9, also type mkdir ~/city and cp ... Then ... type the ORIG= and SPARE= lines of step 1 again."
    ten = only(10)
    start(laptop, parts, sticks, also=ten)
    laptop.step = "S4.10"
    for command in one:
        if command.startswith(("ORIG=", "SPARE=")):
            laptop.type(command)

    screens, _ = laptop.play(step(11))
    check(screens[0].split()[:1] == [digest_of], "S4.11: not the table hash on the paper", screens[0])
    screens, _ = laptop.play(step(12))
    checked(screens[0], digest_of)

    thirteen = step(13)
    verify, = [v for w, v in thirteen if w == "cmd"]
    prompt_of_a_store(laptop, verify, variables)
    screens, _ = laptop.play(thirteen)
    verified(screens[0], seed_id)
    # "The same command with $SPARE in place of $ORIG: the backup opens. Screen: the same."
    step(14)
    verified(laptop.type(verify.replace("$ORIG", "$SPARE")), seed_id)

    sync, umount, ls = only(15)
    for command in (sync, umount):
        laptop.type(command)
    laptop.pull(*sticks)
    laptop.insert("AGC-PUBLIC")
    seen = laptop.type(ls)
    want = {"testnet-city-table.bin.rehearsal", "testnet-city-table.bin.rehearsal.sha256.rehearsal"}
    check(set(lines(seen)) == want | {"foundation.hybrid.pub", "checkpoint.hybrid.pub"},
          "S4.15: AGC-PUBLIC does not hold exactly the two .pub files, the table and its .sha256", seen)
    laptop.play(step(16))
    check(laptop.shell is None, "S4.16 does not end with the laptop off")


# ---- the run ----------------------------------------------------------------------------------------------------------------------------

def refuse_to_run(tool):
    """Refuses before anything is written."""
    check(os.getuid() != 0, "refused: run this as an ordinary user, not as root")
    check(tool.is_file(), f"refused: {tool} is not a file")
    for line in Path("/proc/mounts").read_text().splitlines():
        where = line.split()[1]
        check(not Path(where).name.startswith("AGC-"), f"refused: a ceremony stick is mounted at {where}: pull it out and put it away first")
    temp = Path(tempfile.gettempdir()).resolve()
    check(temp.parts[1:2] not in (("media",), ("mnt",)) and temp.parts[1:3] != ("run", "media"),
          f"refused: the temporary directory {temp} is on removable or mounted media")


def interface_up():
    """The tool's own rule: any interface but loopback that is not down."""
    for net in Path("/sys/class/net").iterdir():
        if net.is_dir() and (net / "type").read_text().strip() != "772":
            if (net / "operstate").read_text().strip() not in ("down", "notpresent", "lowerlayerdown"):
                return net.name
    return None


def run(tool, online):
    refuse_to_run(tool)
    text = GUIDE.read_text()
    faults = check_guide(text)
    check(not faults, "the guide and this script disagree:\n  " + "\n  ".join(faults))
    up = interface_up()
    check(online or up is None, f"refused: the network interface {up} is up. Disconnect the network, or give --online-machine: the tool then gets "
                                "--i-am-offline-anyway, which a real sitting must never use")
    parts = parse(text)
    work = Path(tempfile.mkdtemp(prefix="agc-practice-")).resolve()
    check(re.fullmatch(r"[A-Za-z0-9._/-]+", str(work)), f"refused: the temporary directory's name has spaces or signs: {work}")

    def clean():
        for stick in (work / "media").glob("*"):
            stick.chmod(0o700)
        shutil.rmtree(work, ignore_errors=True)

    atexit.register(clean)
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(1))
    laptop = Laptop(tool, work, online and up is not None)
    print(f"tool sha256 {laptop.paper_hash}\ntemporary directory {work}" + (f"\nnetwork: {up} is up, --i-am-offline-anyway is added" if laptop.online else ""))
    began = time.monotonic()

    # Sitting 1: sittings 2 and 3 on the practice stick, with the differences its step 3 lists, then the city rehearsal.
    three = parts["S1.3"]
    spans = three.split("`")[1::2]
    orig_spare = [s for s in spans if re.match(r"(ORIG|SPARE)=", s)]
    check(len(orig_spare) == 4 and f'"{COMMENT}"' in spans, "S1.3 no longer lists the practice differences as this script reads them")
    umount, = [s for s in spans if s.startswith("umount /")]
    start(laptop, parts, ["AGC-PRACT"])  # S1.1: this START counts for sitting 2's step 1 too
    laptop.step = "S1.2"
    for command in commands(parts, "S1.2"):
        laptop.type(command)
    key_sitting(laptop, parts, "S2", ["AGC-PRACT"], (orig_spare[:2], umount), started=True)
    key_sitting(laptop, parts, "S3", ["AGC-PRACT"], (orig_spare[2:], umount))
    sitting_1_city(laptop, parts)
    laptop.step = "S1.5"
    for command in commands(parts, "S1.5"):
        laptop.type(command)
    shutil.rmtree(laptop.drawer / "AGC-PRACT")

    foundation = key_sitting(laptop, parts, "S2", ["AGC-FND-1", "AGC-FND-2"])
    founder = key_sitting(laptop, parts, "S3", ["AGC-CHK-1", "AGC-CHK-2"])
    check(foundation != founder, "S3.3: the checkpoint fingerprint is the Foundation's")
    sitting_4(laptop, parts)

    took = time.monotonic() - began
    slow = {}
    for _, command, seconds in laptop.timings:
        slow[command] = max(slow.get(command, 0), seconds)
    print("\nlongest run of each command:")
    for command, seconds in sorted(slow.items(), key=lambda kv: -kv[1]):
        print(f"  agc_sign {command:<18} {seconds:8.1f} s")
    by_sitting = {}
    for where, _, seconds in laptop.timings:
        name = "START" if where == "START" else "sitting " + where[1]
        by_sitting[name] = by_sitting.get(name, 0) + seconds
    print("time in agc_sign:")
    for name, seconds in by_sitting.items():
        print(f"  {name:<10} {seconds / 60:6.1f} min")
    print(f"PASS: sittings 1 to 4 ran as the guide writes them, {len(laptop.timings)} agc_sign commands, {took / 60:.1f} minutes. "
          "NOT run: START steps 1, 3, 4, 5, 7 and 8, real sticks, the live system.")


def main():
    ap = argparse.ArgumentParser(description="the practice run of the testnet key sittings")
    ap.add_argument("tool", nargs="?", type=Path, help="the built agc_sign")
    ap.add_argument("--online-machine", action="store_true", help="this machine has a network: give the tool --i-am-offline-anyway")
    ap.add_argument("--check-guide", action="store_true", help="read the guide only: has it drifted from this script?")
    ap.add_argument("--guide", type=Path, help="with --check-guide alone: another guide file")
    a = ap.parse_args()
    if a.check_guide:
        if a.tool or a.online_machine:
            ap.error("--check-guide takes no tool")
        faults = check_guide((a.guide or GUIDE).read_text())
        for fault in faults:
            print(f"FAIL: {fault}", file=sys.stderr)
        return 1 if faults else 0
    if a.guide or not a.tool:
        ap.error("give the path of agc_sign (a run takes its commands from the repository's own guide)")
    try:
        run(a.tool.resolve(), a.online_machine)
    except Fail as e:
        print(f"FAIL: {e}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
