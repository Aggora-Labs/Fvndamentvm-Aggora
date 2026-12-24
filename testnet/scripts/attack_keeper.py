"""Keep an attack going past its own end. The attack tools run once and stop, some within seconds; a leg that asks what a restart does UNDER attack needs the
attack there when the node dies and when it comes back. The keeper reads how each hostile process was started (`/proc/<pid>/cmdline`), and starts it again with
the same words whenever it is gone. The loopback tools cannot be started twice (the target is past the fork by then), so they go on by themselves
(`--keep-attacking`) and say on stderr when an identity dials the target again. `restart_poison_legs.py` uses both."""
from __future__ import annotations

import subprocess
from pathlib import Path

TOOL = "agc_hostile_peer"


def is_attack(argv: list[str], in_containers: bool) -> bool:
    """PURE. On the address network an attack is the `docker run` of a container whose name says hostile; on loopback it is the tool itself."""
    if not argv:
        return False
    if in_containers:
        name = argv[argv.index("--name") + 1] if "--name" in argv[:-1] else ""
        return Path(argv[0]).name == "docker" and "run" in argv[1:2] and "hostile" in name
    return Path(argv[0]).name == TOOL


def running(in_containers: bool, proc: Path = Path("/proc")) -> list[tuple[str, ...]]:
    """The command line of every attack process of this machine now."""
    found = []
    for d in proc.iterdir():
        if d.name.isdigit():
            try:
                argv = (d / "cmdline").read_bytes().decode(errors="replace").split("\0")[:-1]
            except OSError:
                continue      # it ended while we looked
            if is_attack(argv, in_containers):
                found.append(tuple(argv))
    return found


def came_back(tool_stderr: str) -> dict:
    """PURE. What `--keep-attacking` wrote: how often an identity whose connection was gone dialled the target again, and how often it was let in."""
    lines = [ln for ln in tool_stderr.splitlines() if ln.startswith("keep-attacking: ")]
    return {"tries": len(lines), "let_in": sum(ln.endswith(" is connected again") for ln in lines)}


class Keeper:
    def __init__(self, in_containers: bool, now=running, start=None) -> None:
        self.in_containers, self.now = in_containers, now
        self.start = start or (lambda argv: subprocess.Popen(argv, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL))
        self.commands: list[tuple[str, ...]] = []
        self.ours: list = []
        self.started_again = self.looks = self.looks_up = 0

    def up(self) -> bool:
        """Whether an attack process is there; every command seen is remembered."""
        now = self.now(self.in_containers)
        self.commands += [c for c in dict.fromkeys(now) if c not in self.commands]
        return bool(now)

    def keep(self) -> bool:
        """Start again what is gone. Whether the attack was up BEFORE that: a look that finds it down counts as down."""
        now = self.now(self.in_containers)
        self.looks += 1
        self.looks_up += bool(now)
        for c in self.commands:
            if c not in now:
                self.ours.append(self.start(list(c)))
                self.started_again += 1
        return bool(now)

    def share_up(self) -> float:
        return round(self.looks_up / self.looks, 2) if self.looks else 0.0

    def stop(self) -> None:
        """End what this keeper started (a `docker run` passes the signal on; the network's teardown removes a container that stays)."""
        for p in self.ours:
            if p.poll() is None:
                p.terminate()
        for p in self.ours:
            try:
                p.wait(timeout=15)
            except subprocess.TimeoutExpired:
                p.kill()
