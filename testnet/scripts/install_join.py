#!/usr/bin/env python3
"""Run the commands of docs/install-and-join.md, as written, in an empty container, against a small private network. LocalNet test tooling, `[CANDIDATE]`.

The commands come from the guide itself (the fenced blocks marked `<!-- join:NAME -->`), so the guide and this test cannot drift apart. The only
change made to them is what the guide tells a reader to change: the network name and the first contacts.

    python3 testnet/scripts/install_join.py                 the whole run (an hour is normal: the node is built inside the container)
    python3 testnet/scripts/install_join.py --save-built T  also keep the container after its build as image T
    python3 testnet/scripts/install_join.py --reuse-built T  start from that image and skip the install and the build: PARTIAL, never a PASS

The newcomer is the pinned Ubuntu image with nothing installed. It passes only if it reaches the tip (height and hash) of a chain of at least
MIN_BLOCKS blocks, keeps up with it, and does so again after the guide's stop, start and start-over commands.

What is added around the guide, and only that: the two nodes of the private network and their miner (`agc_miner`, built in the newcomer's clone after
the guide's build), and a git redirect so that the guide's `git clone` of the public repository gets the commit under test (`--from-github`: no
redirect, the public repository's `main`). Needs docker and the network. It removes its own containers, network and image, and nothing else.
The build takes a few GiB. Where docker runs on this machine (a VM too), that is this machine's memory: do not run it beside other builds.
"""
from __future__ import annotations

import argparse
import json
import queue
import re
import shutil
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
GUIDE = REPO / "docs" / "install-and-join.md"
STEPS = ("packages", "build", "network", "setup", "start", "watch", "stop", "wipe")     # the guide's blocks, in the guide's order
SUBSTITUTED = ("NETWORK=testnet", "SEEDS='\"PUBLIC_KEY::/ip4/ADDRESS/tcp/18189\"'")     # the two lines a reader changes
CLONE_URL = "https://github.com/Aggora-Labs/Fvndamentvm-Aggora.git"
BLOCK = re.compile(r"^<!-- join:([a-z]+) -->\n```sh\n(.*?)^```$", re.M | re.S)
FENCE = re.compile(r"^```(\w*)$", re.M)

PREFIX, LABEL, NET = "agc-join-", "org.agc.join=1", "agc-join-net"
BASE_IMAGE = PREFIX + "base:run"
# Not a private range: a node drops private addresses of peers. The network is --internal, so nothing leaves it. Each node has its own /16, as two
# first contacts should: a node raises `range_concentrated` when more than half of the peers it called share one.
SUBNET = "11.80.0.0/14"
IP = {"a": "11.80.0.10", "b": "11.81.0.10", "new": "11.82.0.10"}
MIN_BLOCKS, MORE_BLOCKS = 30, 5
NEED_FREE_GIB = 6
NODE_DIR = "/srv/node"


class Fail(Exception):
    pass


def say(msg: str) -> None:
    print(f"[{time.strftime('%H:%M:%S')}] {msg}", flush=True)


# ---- the guide ----------------------------------------------------------------------------------------------------------------
def blocks(text: str, tag: str = "join", steps: tuple[str, ...] = STEPS) -> dict[str, str]:
    """A guide's marked blocks by name. Refuses a shell block without a marker (it would never be tested), a repeat and a wrong order."""
    marked = re.compile(BLOCK.pattern.replace("join:", tag + ":"), BLOCK.flags)
    found = [(m.group(1), m.group(2)) for m in marked.finditer(text)]
    names = [n for n, _ in found]
    if names != list(steps):
        raise Fail(f"the guide's marked blocks are {names}, the run expects {list(steps)}")
    opened = FENCE.findall(text)[0::2]     # every second fence line opens a block
    if len(opened) != len(found) or any(lang != "sh" for lang in opened):
        raise Fail(f"the guide has {len(opened)} fenced blocks, {len(found)} of them marked: every block must be a marked ```sh block")
    return dict(found)


def substitute(block: str, network: str, seeds: str) -> str:
    """The guide's `network` block with the reader's two values: exactly those two lines change."""
    lines = block.split("\n")
    for old, new in zip(SUBSTITUTED, (f"NETWORK={network}", f"SEEDS='\"{seeds}\"'")):
        if lines.count(old) != 1:
            raise Fail(f"the guide's network block does not hold the line {old!r} exactly once")
        lines[lines.index(old)] = new
    return "\n".join(lines)


def http_port(start_block: str) -> int:
    m = re.search(r"http_wallet_query_service\.port=(\d+)", start_block)
    if not m:
        raise Fail("the guide's start block names no HTTP port")
    return int(m.group(1))


def at_tip(mine: dict | None, theirs: dict | None, at_least: int) -> bool:
    """Is `mine` at the tip `theirs`, healthy, on a chain of at least `at_least` blocks?"""
    return bool(mine and theirs and mine.get("has_tip") and mine.get("health") == "healthy" and theirs.get("height", 0) >= at_least
                and (mine.get("height"), mine.get("hash")) == (theirs.get("height"), theirs.get("hash")))


# ---- docker ----------------------------------------------------------------------------------------------------------------
def docker(*args: str, check: bool = True, timeout: float = 600, data: str | None = None) -> str:
    r = subprocess.run(["docker", *args], capture_output=True, text=True, timeout=timeout, input=data)
    if check and r.returncode != 0:
        raise Fail(f"docker {' '.join(args)[:200]} failed ({r.returncode}): {(r.stderr or r.stdout).strip()[-2000:]}")
    return r.stdout


def inside(container: str, script: str, user: str = "root", check: bool = True, timeout: float = 600) -> str:
    # The braces make bash read the whole script before it runs any of it, so no command can swallow the rest from standard input.
    return docker("exec", "-i", "-u", user, container, "bash", "-e", "-o", "pipefail", "-s", data=f"{{\n{script}\n}} </dev/null\n", check=check, timeout=timeout)


def paste(path: str, mark: str) -> str:
    """What the reader's shell is given for one block. The mark is printed only if the block succeeded: also a block joined with `&&` ends the shell
    when one of its commands fails."""
    return f"set -e -o pipefail\n. {path} </dev/null\necho {mark}\n"


class Shell:
    """One terminal of the reader: the blocks run one after another in the same shell, so variables and the directory carry over, as they do for them."""

    def __init__(self, container: str, user: str, log: Path):
        self.container, self.user, self.log = container, user, log
        self.proc = subprocess.Popen(["docker", "exec", "-i", "-u", user, "-e", f"HOME=/home/{user}", "-e", "TERM=dumb", "-w", f"/home/{user}", container,
                                      "bash", "--noprofile", "--norc"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        self.lines: queue.Queue = queue.Queue()
        threading.Thread(target=self._read, daemon=True).start()

    def _read(self) -> None:
        for raw in self.proc.stdout:
            self.lines.put(raw.decode("utf-8", "replace"))
        self.lines.put(None)

    def run(self, name: str, script: str, timeout: float = 600) -> str:
        """Paste one block. Any command of it that fails ends the run."""
        say(f"guide block `{name}`")
        docker("exec", "-i", "-u", self.user, self.container, "sh", "-c", f"cat > /tmp/join-{name}.sh", data=script)
        mark = f"@@end-{name}-{time.monotonic_ns()}"
        self.proc.stdin.write(paste(f"/tmp/join-{name}.sh", mark).encode())
        self.proc.stdin.flush()
        out, end = [], time.monotonic() + timeout
        with self.log.open("a") as log:
            log.write(f"\n===== {self.user}: {name} =====\n{script}----- output -----\n")
            while True:
                try:
                    line = self.lines.get(timeout=max(1.0, end - time.monotonic()))
                except queue.Empty:
                    raise Fail(f"block `{name}` did not finish within {timeout:.0f} s; the end of its output:\n{''.join(out[-30:])}") from None
                if line is None:
                    raise Fail(f"block `{name}` failed; the end of its output:\n{''.join(out[-40:])}")
                if line.strip() == mark:
                    return "".join(out)
                out.append(line)
                log.write(line)
                log.flush()


# ---- the private network and the run ----------------------------------------------------------------------------------------
def tip(container: str, port: int) -> dict | None:
    out = inside(container, f"curl -s -m 5 http://127.0.0.1:{port}/get_agc_tip || true\n", check=False)
    try:
        return json.loads(out)
    except ValueError:
        return None


def wait_for_tip(container: str, port: int, at_least: int, what: str, timeout: float = 600) -> float:
    """Wait until `container` is at the tip of seed node a. Returns the seconds it took."""
    start, mine, theirs = time.monotonic(), None, None
    while time.monotonic() - start < timeout:
        mine, theirs = tip(container, port), tip(PREFIX + "a", port)
        if at_tip(mine, theirs, at_least):
            took = time.monotonic() - start
            say(f"{what}: at the tip, height {mine['height']}, hash {mine['hash'][:16]}…, after {took:.0f} s")
            return took
        time.sleep(3)
    raise Fail(f"{what}: not at the tip within {timeout:.0f} s. Its tip: {mine}. The network's: {theirs}")


def start_seed(name: str, image: str, work: Path, port: int, peers: str, network: str = "localnet") -> tuple[str, str]:
    """A node of the private network, from the binary the guide built. Returns (public key, genesis id)."""
    c, ip = PREFIX + name, IP[name]
    docker("run", "-d", "--name", c, "--label", LABEL, "--network", NET, "--ip", ip, image, "sleep", "infinity")
    docker("cp", str(work / "bin"), f"{c}:/opt/agc")
    inside(c, f"""
/opt/agc/agc_node --network {network} --base-path {NODE_DIR} --init --non-interactive-mode >/dev/null
cfg={NODE_DIR}/{network}/config/config.toml
sed -i 's|^#public_addresses = \\["/ip4/172.2.3.4/tcp/18189",\\]$|public_addresses = ["/ip4/{ip}/tcp/18189"]|' $cfg
sed -i 's/^grpc_server_allow_methods = \\[/&\\n    "get_agc_template", "submit_agc_mined", "get_agc_tip",/' $cfg
grep -q '^public_addresses' $cfg
grep -q 'submit_agc_mined' $cfg
echo 'peer_seeds = [{peers}]' > {NODE_DIR}/{network}/config/seeds.toml
nohup /opt/agc/agc_node --network {network} --base-path {NODE_DIR} --non-interactive-mode -p base_node.http_wallet_query_service.port={port} > {NODE_DIR}/node.out 2>&1 &
""")
    key = re.search(r'"public_key":\s*"([0-9a-f]{64})"', inside(c, f"cat {NODE_DIR}/{network}/config/base_node_id.json\n")).group(1)
    genesis = inside(c, f"/opt/agc/agc_node --network {network} --print-genesis-id\n").strip()
    end = time.monotonic() + 120
    while not (tip(c, port) or {}).get("has_tip"):
        if time.monotonic() > end:
            raise Fail(f"node {name} did not start: {inside(c, f'tail -20 {NODE_DIR}/node.out' + chr(10))}")
        time.sleep(2)
    return key, genesis


def mine(blocks_wanted: int) -> None:
    out = inside(PREFIX + "a", f"/opt/agc/agc_miner --grpc http://127.0.0.1:18142 --network localnet --fail-fast --blocks {blocks_wanted}\n", timeout=900)
    say(f"mined {blocks_wanted} blocks on node a: " + out.strip().split("\n")[-1][:90] + "…")


def node_processes(container: str) -> int:
    """agc_node processes still alive (a finished one that nothing reaped yet does not count)."""
    return int(inside(container, "n=0; for s in /proc/[0-9]*/status; do if grep -q '^Name:[[:space:]]*agc_node$' $s 2>/dev/null && "
                                 "! grep -q '^State:[[:space:]]*Z' $s; then n=$((n+1)); fi; done; echo $n\n").strip())


def cleanup() -> None:
    for c in docker("ps", "-aq", "--filter", f"label={LABEL}", check=False).split():
        docker("rm", "-f", c, check=False)
    docker("network", "rm", NET, check=False)
    docker("rmi", BASE_IMAGE, check=False)


def available_gib(meminfo: str = "/proc/meminfo") -> float | None:
    """MemAvailable of the machine this runs on, or None where it cannot be read."""
    try:
        return int(re.search(r"^MemAvailable:\s+(\d+) kB", Path(meminfo).read_text(), re.M).group(1)) / 2**20
    except (OSError, AttributeError):
        return None


def release_image() -> str:
    return re.search(r"^RELEASE_IMAGE=(\S+)$", (REPO / "toolchain" / "release.env").read_text(), re.M).group(1)


def redirect_clone(container: str, work: Path) -> str:
    """The guide's `git clone` of the public repository gets the commit under test instead. Returns the commit."""
    bare = work / "agc.git"
    subprocess.run(["git", "init", "--quiet", "--bare", "--initial-branch=main", str(bare)], check=True)
    head = subprocess.run(["git", "-C", str(REPO), "rev-parse", "HEAD"], check=True, capture_output=True, text=True).stdout.strip()
    subprocess.run(["git", "-C", str(bare), "fetch", "--quiet", str(REPO), head], check=True)
    subprocess.run(["git", "-C", str(bare), "update-ref", "refs/heads/main", head], check=True)
    docker("cp", str(bare), f"{container}:/srv/agc.git")
    inside(container, f"""
chown -R root:root /srv/agc.git
printf '[url "file:///srv/agc.git"]\\n\\tinsteadOf = {CLONE_URL}\\n[safe]\\n\\tdirectory = *\\n' > /etc/gitconfig
""")
    dirty = subprocess.run(["git", "-C", str(REPO), "status", "--porcelain", "--", "node"], check=True, capture_output=True, text=True).stdout.strip()
    if dirty:
        say("WARNING: node/ has uncommitted changes; they are NOT in the build (the commit is)")
    return head


def run(args: argparse.Namespace) -> int:
    guide = blocks(Path(args.guide).read_text())
    port = http_port(guide["start"])
    mem = int(docker("info", "--format", "{{.MemTotal}}").strip())
    if mem < 3 * 2**30:
        raise Fail(f"docker has {mem / 2**30:.1f} GiB of memory; the build needs more than 3")
    free = available_gib()
    if free is not None and free < NEED_FREE_GIB and not args.force:
        raise Fail(f"this machine has {free:.1f} GiB free, under {NEED_FREE_GIB}: the build could get docker or another program killed (--force to go on)")
    work = Path(tempfile.mkdtemp(prefix="agc-join-"))
    log = Path(args.log) if args.log else work / "run.log"
    say(f"log: {log}")
    cleanup()
    new, user, image = PREFIX + "new", "reader", args.reuse_built or release_image()
    record: dict = {"image": image, "docker_memory_gib": round(mem / 2**30, 1), "partial": bool(args.reuse_built)}
    try:
        docker("network", "create", "--internal", "--label", LABEL, "--subnet", SUBNET, NET)
        docker("run", "-d", "--name", new, "--label", LABEL, image, "sleep", "infinity", timeout=1800)
        if not args.reuse_built:
            if not args.from_github:
                record["commit"] = redirect_clone(new, work)
            t = time.monotonic()
            say("guide block `packages` (as root)")
            with log.open("a") as f:
                f.write(inside(new, guide["packages"], timeout=1800))
            record["packages_s"] = round(time.monotonic() - t)
            inside(new, f"useradd --create-home --shell /bin/bash {user}\n")
            docker("commit", new, BASE_IMAGE, timeout=1800)     # the system with the packages: what the two network nodes run on
        shell = Shell(new, user, log)
        if not args.reuse_built:
            t = time.monotonic()
            shell.run("build", guide["build"], timeout=3 * 3600)
            record["build_s"] = round(time.monotonic() - t)
            record["disk_after_build"] = inside(new, f"du -shc /home/{user}/Fvndamentvm-Aggora /home/{user}/.cargo /home/{user}/.rustup | tail -1\n").split()[0]
            say(f"built in {record['build_s']} s, {record['disk_after_build']} on disk; now the network's miner (not part of the guide)")
            inside(new, f"""
export HOME=/home/{user}; . "$HOME/.cargo/env"; cd "$HOME/Fvndamentvm-Aggora/node"
git rev-parse HEAD
cargo build --release --locked -j 2 -p agc_node --bin agc_miner >>/tmp/miner-build.log 2>&1 || {{ tail -40 /tmp/miner-build.log; exit 1; }}
install -m 0755 target/release/agc_miner "$HOME/agc_miner"
""", user=user, timeout=3600)
            if args.save_built:
                docker("commit", new, args.save_built, timeout=1800)
                say(f"saved the built container as image {args.save_built}")
        (work / "bin").mkdir()
        docker("cp", f"{new}:/home/{user}/agc/bin/agc_node", str(work / "bin" / "agc_node"))
        docker("cp", f"{new}:/home/{user}/agc_miner", str(work / "bin" / "agc_miner"))

        seed_image = image if args.reuse_built else BASE_IMAGE
        key_a, genesis = start_seed("a", seed_image, work, port, "")
        seeds = f"{key_a}::/ip4/{IP['a']}/tcp/18189"
        start_seed("b", seed_image, work, port, f'"{seeds}"')
        mine(MIN_BLOCKS)
        wait_for_tip(PREFIX + "b", port, MIN_BLOCKS, "node b")

        docker("network", "connect", "--ip", IP["new"], NET, new)
        network = substitute(guide["network"], "localnet", seeds)
        shell.run("network", network)
        setup = shell.run("setup", guide["setup"])
        if genesis not in setup.split():
            raise Fail(f"the newcomer's genesis id is not the network's ({genesis}):\n{setup}")
        shell.run("start", guide["start"])
        record["join_s"] = round(wait_for_tip(new, port, MIN_BLOCKS, "newcomer, from empty"))

        mine(MORE_BLOCKS)
        wait_for_tip(new, port, MIN_BLOCKS + MORE_BLOCKS, "newcomer, following")
        watch = shell.run("watch", guide["watch"])
        theirs = tip(PREFIX + "a", port)
        for wanted in (theirs["hash"], '"health":"healthy"', '"alerts":[]', '"height":10'):
            if wanted not in watch:
                raise Fail(f"the guide's watch commands do not show {wanted}:\n{watch}")
        say("watch output:\n" + watch.strip())

        shell.run("stop", guide["stop"], timeout=120)
        if node_processes(new) != 0:
            raise Fail("the node is still running after the guide's stop commands")
        mine(MORE_BLOCKS)
        shell.run("start", guide["start"])
        record["restart_s"] = round(wait_for_tip(new, port, MIN_BLOCKS + 2 * MORE_BLOCKS, "newcomer, after stop and start"))

        shell.run("stop", guide["stop"], timeout=120)
        shell.run("wipe", guide["wipe"])
        inside(new, f"test ! -e /home/{user}/agc/localnet/data\n")
        shell.run("start", guide["start"])
        record["start_over_s"] = round(wait_for_tip(new, port, MIN_BLOCKS + 2 * MORE_BLOCKS, "newcomer, after start over"))
        # A start-over keeps settings, first contacts and identity, and the node follows afterwards.
        mine(MORE_BLOCKS)
        wait_for_tip(new, port, MIN_BLOCKS + 3 * MORE_BLOCKS, "newcomer, following after start over")
        record["height"] = tip(new, port)["height"]
        record["node_dir_size"] = inside(new, f"du -sh /home/{user}/agc\n").split()[0]
        record["verdict"] = "PARTIAL: the install and build blocks were not run" if args.reuse_built else "PASS"
        say(json.dumps(record))
        return 0
    finally:
        if args.keep:
            say(f"--keep: containers {PREFIX}* and network {NET} are left; remove with: docker rm -f $(docker ps -aq --filter label={LABEL})")
        else:
            cleanup()
        for copied in ("bin", "agc.git"):     # the programs and the repository copy are large; the log stays
            shutil.rmtree(work / copied, ignore_errors=True)
        say(f"log: {log}")


def main(argv: list[str]) -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--guide", default=str(GUIDE))
    ap.add_argument("--log", help="where the output of every block goes (default: a new temporary directory)")
    ap.add_argument("--from-github", action="store_true", help="let the guide's git clone fetch the public repository (its main), not the commit under test")
    ap.add_argument("--keep", action="store_true", help="leave the containers for a look")
    ap.add_argument("--force", action="store_true", help="run although this machine is low on memory")
    ap.add_argument("--save-built", metavar="IMAGE")
    ap.add_argument("--reuse-built", metavar="IMAGE")
    try:
        return run(ap.parse_args(argv))
    except Fail as e:
        say(f"FAIL: {e}")
        return 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
