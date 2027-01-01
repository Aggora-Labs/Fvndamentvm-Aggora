#!/usr/bin/env python3
"""Story 27.6: THE TWO-MACHINE SESSION. One command runs the attack legs between two machines, so that a person is needed for one sitting only.

  python3 testnet/scripts/two_host_session.py plan        starts NOTHING: the legs in order, the processes, ports, memory and the command that runs them
  python3 testnet/scripts/two_host_session.py preflight   reads both machines and refuses, by name, what must not start (a busy machine first); on free
                                                          machines ONE short-lived container then proves that the victim's side reaches the honest peer
  python3 testnet/scripts/two_host_session.py run         the preflight, then every planned leg: started, stopped and checked; one table at the end
  python3 testnet/scripts/two_host_session.py probe       this machine's state as JSON (what `preflight` reads on the other side)
  python3 testnet/scripts/two_host_session.py reach       the short-lived container alone (what `preflight` runs on the other side)

THE GATE-CHAINING LEG (`gate_chain_external.py`) needs more of this side: the honest node mines the chain every node starts from, its chain directories
are copied to the victim's machine, and its command shell (a tmux session here) makes it DIAL the victim in the leg's red control, through a second
front of the shaper that an `ssh -L` leads on to the victim's container.

WHO RUNS WHAT. The session runs on the machine of the ONE honest peer (a node here, behind `link_shaper.py`). The victim and the attackers run on the
other machine, in the containers of `addr_net.py`; the legs are `attack_matrix.py`'s, with `--honest-peer`. It reaches that machine over `ssh`
(`--victim-ssh NAME --victim-repo PATH`, a clone at the same commit with its binaries built), and leads the peer's gRPC and HTTP ports there with
`ssh -R`: only one machine needs to be able to log in to the other. WITHOUT `--victim-ssh` both sides are this machine: the dry run.
The victim dials the honest peer directly (TCP 28110, no tunnel), so a firewall on the honest machine must accept that port from the victim machine,
also from the containers on one machine. SIGTERM, SIGINT or SIGHUP stops everything that was started, as a normal end does.

A session is judged twice. THE SCHEDULE: each planned leg started and stopped as planned, and nothing was left. THE LEGS: each leg's own verdict; an
honest peer banned or boxed on a slow link is a failure. Exit status: 0 both good, 1 a leg failed, 2 refused, a leg invalid or not run, or the
schedule was not kept. A leg the plan marks NOT RUN is listed, and is not a fault of the schedule.

WHAT A RESULT DOES NOT SHOW. One operator; the link shaper is a user-space shaper, and a shaper measures a shaper; the attackers are beside the victim,
not across the link (the gate-chaining ones are on its own loopback, so no address limit holds them). The honest block's time starts before the block is mined, so it holds the tunnel round trips of the mining. `[CANDIDATE]`.
"""
from __future__ import annotations

import argparse
import contextlib
import ipaddress
import json
import os
import shlex
import shutil
import signal
import socket
import subprocess
import sys
import threading
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(HERE))
import addr_net as AN  # noqa: E402
import attack_matrix as M  # noqa: E402
import gate_chain_external as GX  # noqa: E402
import hostile_serve as HS  # noqa: E402
import hostplan as HP  # noqa: E402
import link_shaper as LS  # noqa: E402

# Numbers live in dicts (test_liveness.Guard). The load and memory limits are estimates, and every one has an option.
CFG = {"start_load_share": 0.5, "stop_load_share": 0.75, "stop_samples": 3, "mem_floor_mb": 1500, "honest_need_mb": 2000, "sample_every_s": 5,
       "near_bound": 0.8, "repeats": 2, "grpc": 28111, "http": 28112, "real_p2p": 28113, "tunnel_base": 30200, "up_wait_s": 120, "tunnel_wait_s": 30,
       "red_front": 28114, "forward": 30210,      # the gate leg's red control: the shaper's second front, and where `ssh -L` leads to the victim
       "leg_timeout_s": 3600, "stop_wait_s": 300}
BUSY_PROGRAMS = ("agc_node", "agc_miner", "agc_hostile_peer", "xmrig", "monerod", "cargo", "cargo-nextest", "rustc")
BUSY_SCRIPTS = ("attack_matrix.py", "hostile_serve.py", "push_squat.py", "pow_legs.py", "list_activation_e2e.py", "two_host_session.py", "testnet_rehearsal.py", "long_rehearsal.py", "unittest", "pytest")
BUSY_SESSION_PREFIXES = ("agc",)      # the harness's own tmux sessions
PROFILES = ("LAN", "HOME", "THIN", "FAR")      # LAN is the baseline: the shaper relays and counts and shapes nothing
HONEST_SESSION = "agc-2h-honest"      # the tmux session of the honest node's command shell
PREFIX_DIR = "scratch-tmp/agc-gate-prefix"      # under the home directory of the victim's side: the chain its nodes start from
# `minutes` is an [ESTIMATE] of one run, used for the schedule's arithmetic only. `console`: the leg needs the honest node's chain and command shell.
LEGS = (
    {"name": "stream-pin-2h", "matrix": "stream-pin", "minutes": 6,
     "what": "header streams that are never read, against the victim; one honest block mined on the honest peer"},
    {"name": "gate-chain-2h", "matrix": "gate-chain", "minutes": 15, "console": True,
     "what": "hostile identities that serve headers and hold the block requests, while the victim dials the honest peer"},
    {"name": "outbound-eviction-2h", "matrix": "identity-churn", "minutes": 9,
     "what": "identity churn against the victim while it holds one outbound connection to the honest peer"},
)
ONE_MACHINE_RESULTS = ("testnet/results/story-20-22/RESULTS.md", "testnet/results/story-20-22/connection-legs.md")


# The connection the probe container makes: one TCP connect, within ten seconds.
REACH = "import socket, sys; socket.create_connection((sys.argv[1], int(sys.argv[2])), 10).close()"
STOP = {"signal": None, "held": 0}      # the signal that ends the session, and how many parts that must not be cut short are under way


class Refused(Exception):
    pass


def on_stop_signal(num: int, _frame) -> None:
    """SIGTERM, SIGINT or SIGHUP ends the session like Ctrl-C. Only the first one does: a second never cuts the stop short."""
    first, STOP["signal"] = STOP["signal"] is None, num
    if first and not STOP["held"]:
        raise KeyboardInterrupt


@contextlib.contextmanager
def unbroken():
    """A part that runs whole (a start and the keeping of its handle, a stop): a signal that arrives inside ends the session after it."""
    before = STOP["signal"]
    STOP["held"] += 1
    try:
        yield
    finally:
        STOP["held"] -= 1
    if before is None and STOP["signal"] is not None and not STOP["held"]:
        raise KeyboardInterrupt


# ---------------------------------------------------------------------------------------------------------------------------------------------
# pure parts
# ---------------------------------------------------------------------------------------------------------------------------------------------
def planned(legs: list[str], profiles: list[str]) -> list[dict]:
    """The runs, in order: leg by leg, each on the baseline first. A leg with no two-machine mode is planned as NOT RUN, never dropped."""
    known = [x["name"] for x in LEGS]
    bad = [x for x in legs if x not in known] + [p for p in profiles if p not in PROFILES]
    if bad or not legs or not profiles:
        raise Refused(f"unknown or empty selection {bad}: legs {known}, profiles {list(PROFILES)}")
    return [{"id": f"{x['name']}.{p}", "leg": x["name"], "matrix": x["matrix"], "profile": p, "repeat": 0, "minutes": x["minutes"],
             "console": x.get("console", False), "not_run": x.get("not_run")} for x in LEGS if x["name"] in legs for p in PROFILES if p in profiles]


def with_repeats(plan: list[dict], at: int, seconds: float | None, bound_s: float | None) -> list[dict]:
    """A run that read close to its bound shows no spread from one sample: it is run twice more, right after."""
    run = plan[at]
    if run["repeat"] or seconds is None or not bound_s or seconds < CFG["near_bound"] * bound_s:
        return plan
    extra = [{**run, "repeat": n, "id": f"{run['id']}.again{n}"} for n in range(1, CFG["repeats"] + 1)]
    return plan[:at + 1] + extra + plan[at + 1:]


def program_of(argv: list[str]) -> str:
    """What a command line runs: the program's name, or for a Python the script's (the module's with `-m`)."""
    if not argv or not argv[0]:
        return ""
    name = os.path.basename(argv[0])
    if not name.startswith("python"):
        return name
    rest = argv[1:]
    for i, a in enumerate(rest):
        if a == "-m":
            return rest[i + 1] if i + 1 < len(rest) else name
        if a == "-c":
            return name
        if not a.startswith("-"):
            return os.path.basename(a)
    return name


def busy_processes(procs: list[tuple[int, list[str]]], skip: set[int], also: tuple[str, ...] = ()) -> list[str]:
    names = {*BUSY_PROGRAMS, *BUSY_SCRIPTS, *also}
    return [f"{program_of(argv)} (pid {pid})" for pid, argv in procs if pid not in skip and program_of(argv) in names]


def busy_problems(label: str, s: dict, need_mb: int, load_share: float) -> list[str]:
    """Why this machine is too busy to start on (empty: it is free)."""
    bad = []
    limit = load_share * s["cores"]
    if s["load1"] > limit:
        bad.append(f"{label} is busy: load {s['load1']:.1f} is over {limit:.1f} ({s['cores']} cores)")
    if s["mem_available_mb"] < need_mb:
        bad.append(f"{label} is busy: {s['mem_available_mb']} MB of memory free, {need_mb} MB needed")
    bad += [f"{label} is busy: {p} is running" for p in s["busy"]]
    bad += [f"{label} is busy: tmux session {x} is alive" for x in s["sessions"] if x.startswith(BUSY_SESSION_PREFIXES)]
    return bad


def victim_need_mb() -> int:
    return M.CFG["nodes"] * AN.PLAN["mb_per_node"] + AN.PLAN["mb_base"]


def preflight_problems(victim: dict, honest: dict, same_machine: bool, require_file: str | None, load_share: float, console: bool = False) -> list[str]:
    """Everything that stops a session before anything is started, each named. `victim` and `honest` are `probe`'s readings."""
    if same_machine:
        bad = busy_problems("this machine", victim, victim_need_mb() + CFG["honest_need_mb"], load_share)
    else:
        bad = busy_problems("the victim's machine", victim, victim_need_mb(), load_share) + busy_problems("this machine", honest, CFG["honest_need_mb"], load_share)
    if victim["containers"] is None:
        bad.append(f"the victim's machine: docker cannot be read ({victim['docker_error']})")
    else:
        bad += [f"the victim's machine: {x}" for x in AN.check_no_leftovers(victim["containers"], victim["networks"])]
        if not victim["image"]:
            bad.append(f"the victim's machine: the image {AN.IMAGE} is missing (one with ss, ip and python3; AGC_ADDR_IMAGE names another)")
    bad += [f"the victim's machine: {name} is not built" for name in ("agc_node", "agc_miner", "agc_hostile_peer") if not victim["sha256"].get(name)]
    if not honest["sha256"].get("agc_node"):
        bad.append("this machine: agc_node is not built")
    elif victim["sha256"].get("agc_node") and victim["sha256"]["agc_node"] != honest["sha256"]["agc_node"]:
        bad.append("the two agc_node binaries differ: copy the victim machine's build, or build the same commit the same way")
    if console:      # the gate-chaining leg
        bad += [f"{label}: tmux is missing (the gate-chaining leg drives a node's command shell)"
                for label, side in (("the victim's machine", victim), ("this machine", honest)) if not side.get("tmux")]
        if not honest["sha256"].get("agc_miner"):
            bad.append("this machine: agc_miner is not built (the honest node mines the gate-chaining leg's chain)")
    if victim["head"] != honest["head"]:
        bad.append(f"the two clones are not at one commit: {victim['head'][:12]} there, {honest['head'][:12]} here")
    for p in honest["ports_in_use"]:
        holder = honest.get("port_holders", {}).get(str(p))
        bad.append(f"this machine: port {p} is in use" + (f" by {holder}" if holder else " (this user cannot see by which process)"))
    if require_file and not victim.get("require_file_present"):
        bad.append(f"the victim's machine: {require_file} is not there, so it is not yet given to this session")
    return bad


class LoadStop:
    """The stop rule of a running leg: the one-minute load over the limit for N samples in a row, or the free memory under the floor once."""

    def __init__(self, load_limit: float, mem_floor_mb: int, in_a_row: int) -> None:
        self.load_limit, self.mem_floor_mb, self.in_a_row = load_limit, mem_floor_mb, in_a_row
        self.over, self.reason, self.samples = 0, None, []

    def add(self, at: float, load1: float, mem_mb: int, rss_kb: int | None = None) -> str | None:
        self.samples.append({"at": round(at, 1), "load1": load1, "mem_available_mb": mem_mb, "honest_node_rss_kb": rss_kb})
        self.over = self.over + 1 if load1 > self.load_limit else 0
        if self.reason is None and self.over >= self.in_a_row:
            self.reason = f"load {load1:.1f} over {self.load_limit:.1f} for {self.over} samples in a row"
        if self.reason is None and mem_mb < self.mem_floor_mb:
            self.reason = f"free memory {mem_mb} MB under {self.mem_floor_mb} MB"
        return self.reason

    def peak(self) -> tuple[float | None, int | None]:
        return (max((s["load1"] for s in self.samples), default=None), min((s["mem_available_mb"] for s in self.samples), default=None))


def link_crossed(stats: dict | None, every: bool = False) -> bool:
    """The victim really reached the honest peer through the shaper: bytes went both ways through its first front. With `every`, through each front
    (the second is the gate leg's red control: the honest node dialled the victim through it)."""
    fronts = (stats or {}).get("fronts") or []
    crossed = [f.get("to_node_bytes", 0) > 0 and f.get("from_node_bytes", 0) > 0 for f in fronts]
    return bool(crossed) and (all(crossed) if every else crossed[0])


def run_verdict(leg: dict | None, stopped: str | None, died: list[str], stats: dict | None) -> dict:
    """The verdict of one run. A run that was stopped, gave no result, lost its peer or shaper, or never crossed the shaper is never a pass."""
    if stopped:
        return {"verdict": "not_run", "reasons": [stopped]}
    if died:
        return {"verdict": "invalid", "reasons": [f"{' and '.join(died)} died during the leg"]}
    if not leg or not leg.get("verdict"):
        return {"verdict": "not_run", "reasons": ["the leg wrote no result"]}
    if leg["verdict"] != "not_run" and not link_crossed(stats, every=leg["verdict"] == "pass"):
        return {"verdict": "invalid", "reasons": ["the shaper counted no traffic both ways: the victim did not reach the honest peer through it",
                                                  *leg.get("reasons", [])]}
    return {"verdict": leg["verdict"], "reasons": leg.get("reasons", [])}


def link_counts(stats: dict | None) -> list[dict]:
    """The shaper's counters without its addresses: a result file may be published."""
    return [{k: f.get(k) for k in ("connections", "to_node_bytes", "from_node_bytes")} for f in (stats or {}).get("fronts") or []]


def leftover_problems(containers: list[str], networks: list[str], ports_in_use: list[int], alive: list[str], holders: dict | None = None) -> list[str]:
    held = [f"port {p} is still in use" + (f" by {holders[str(p)]}" if str(p) in (holders or {}) else "") for p in ports_in_use]
    return AN.check_no_leftovers(containers, networks) + held + [f"{x} is still running" for x in alive]


def schedule_problems(plan: list[dict], rows: list[dict]) -> list[str]:
    """Did each planned leg start and stop as planned? One row per planned run, in the plan's order; a run the plan marks NOT RUN was not started."""
    want, got = [p["id"] for p in plan], [r["id"] for r in rows]
    if want != got:
        return [f"the runs made {got} are not the plan {want}"]
    bad = []
    for p, r in zip(plan, rows):
        if p["not_run"]:
            if r.get("started"):
                bad.append(f"{p['id']}: planned as NOT RUN, but started")
            continue
        if not r.get("started"):
            bad.append(f"{p['id']}: never started ({'; '.join(r.get('reasons', []))})")
        elif not r.get("stopped"):
            bad.append(f"{p['id']}: started and not stopped")
        elif r["verdict"] == "not_run":
            bad.append(f"{p['id']}: the leg did not run ({'; '.join(r.get('reasons', []))})")
        bad += [f"{p['id']}: left behind: {x}" for x in r.get("leftovers", [])]
    return bad


def exit_code(plan: list[dict], rows: list[dict]) -> int:
    ran = [r for p, r in zip(plan, rows) if not p["not_run"]]
    if any(r["verdict"] == "fail" for r in ran):
        return 1
    return 2 if schedule_problems(plan, rows) or any(r["verdict"] != "pass" for r in ran) else 0


def one_machine_figures(texts: dict[str, str]) -> dict:
    """{matrix leg: "block s / bound s"} as the recorded one-machine result tables write them. A missing file or row is an error, never a blank."""
    out = {}
    for x in LEGS:
        if not x["matrix"]:
            continue
        for name in ONE_MACHINE_RESULTS:
            if name not in texts:
                raise Refused(f"{name} is missing: the one-machine figures are read from it")
        for text in (texts[n] for n in ONE_MACHINE_RESULTS):
            for line in text.splitlines():
                cells = [c.strip() for c in line.strip().strip("|").split("|")]
                if len(cells) > 6 and cells[0] == x["matrix"] and "/" in cells[5]:
                    out[x["matrix"]] = cells[5]
        if x["matrix"] not in out:
            raise Refused(f"no row for {x['matrix']} in {', '.join(ONE_MACHINE_RESULTS)}")
    return out


def table(rows: list[dict], figures: dict) -> str:
    out = ["| leg | profile | one machine: block / bound (s) | two-machine session: block (s) | bound (s) | verdict |", "|---|---|---|---|---|---|"]
    for r in rows:
        num = lambda v: "-" if v is None else f"{v:g}"      # noqa: E731
        out.append(f"| {r['id']} | {r['profile']} | {figures.get(r['matrix'], '-')} | {num(r.get('honest_block_s'))} | {num(r.get('bound_s'))} "
                   f"| {r['verdict'].upper().replace('_', ' ')} |")
    return "\n".join(out)


def gate_text(plan: list[dict], require_file: str | None) -> str:
    """What the owner of the victim's machine is told before the session."""
    minutes = sum(p["minutes"] for p in plan)
    return (f"A two-machine session wants your machine for about {minutes} minutes [ESTIMATE]: {sum(not p['not_run'] for p in plan)} runs. "
            "Finish what runs, start nothing else (no build, no test, no miner), stop the test network (testnet/scripts/down.sh) and your timers"
            + (f", then create {require_file} with your commit and the time" if require_file else "") + ", and wait until the session says it is done.")


def honest_argv(node_bin: Path, node_dir: Path, address: str, console: bool = False) -> list[str]:
    """The honest peer: gRPC, HTTP and the real p2p listener on 127.0.0.1; it advertises the shaper on `address`, on the containers' p2p port.
    With `console` it has its command shell (it then needs a terminal)."""
    a = [str(node_bin), "-b", str(node_dir), "--network", "localnet", *([] if console else ["--non-interactive-mode"]), "--disable-splash-screen", "--grpc-enabled",
         "--grpc-address", f"/ip4/127.0.0.1/tcp/{CFG['grpc']}"]
    for k, v in (("p2p.transport.type", "tcp"), ("p2p.transport.tcp.listener_address", f"/ip4/127.0.0.1/tcp/{CFG['real_p2p']}"),
                 ("p2p.public_addresses", f"/ip4/{address}/tcp/{AN.PORTS['p2p']}"), ("p2p.allow_test_addresses", "true"), ("use_libtor", "false"),
                 ("http_wallet_query_service.port", CFG["http"]), ("http_wallet_query_service.listen_ip", "127.0.0.1")):
        a += ["-p", f"base_node.{k}={v}"]
    return a + ["-p", "auto_update.check_interval=0"]


def peer_record(pk: str, node_id: str, address: str, profile: str, grpc_port: int, http_port: int) -> dict:
    """What the victim's side is told of the honest peer. `from` adds the containers' gateway: on one machine the peer's own calls come from it."""
    gateway = str(ipaddress.ip_network(AN.SUPERNET_V4)[1])
    return {"pk": pk, "node_id": node_id, "v4": address, "from": [gateway], "profile": profile, "grpc": f"127.0.0.1:{grpc_port}",
            "http": f"http://127.0.0.1:{http_port}"}


def leg_script(repo: str, python: str, run_dir: str, matrix: str, peer: dict) -> str:
    """The shell line of one leg on the victim's side: it forgets an earlier result, records its own pid (so that it can be stopped) and becomes the leg."""
    d, result = shlex.quote(run_dir), shlex.quote(f"{run_dir}/{matrix}.json")
    return (f"cd {shlex.quote(repo)} && mkdir -p {d} && rm -f {result} {d}/leg.pid && echo $$ > {d}/leg.pid && "
            f"exec {shlex.quote(python)} testnet/scripts/attack_matrix.py --leg {shlex.quote(matrix)} --out {d} --honest-peer {shlex.quote(json.dumps(peer))}")


def check_address(text: str) -> str:
    try:
        ip = ipaddress.IPv4Address(text)
    except ValueError as e:
        raise Refused(f"--honest-address {text!r} is not an IPv4 address") from e
    if ip.is_loopback or ip.is_unspecified:
        raise Refused(f"--honest-address {ip}: the victim cannot reach a loopback or unspecified address")
    return str(ip)


def safe_run_dir(path: Path) -> Path:
    """Directories under it are deleted on every run."""
    real = path.resolve()
    if "agc-two-host" not in real.parts or real == REPO or real in REPO.parents:
        raise Refused(f"refusing --run-dir {real}: its path must contain a directory named agc-two-host")
    return real


# ---------------------------------------------------------------------------------------------------------------------------------------------
# reading a machine
# ---------------------------------------------------------------------------------------------------------------------------------------------
def read_processes() -> tuple[list[tuple[int, list[str]]], set[int]]:
    """Every process's command line, and this one with its ancestors (they are not somebody else's work)."""
    procs, parents = [], {}
    for p in Path("/proc").glob("[0-9]*"):
        try:
            argv = [x.decode(errors="replace") for x in (p / "cmdline").read_bytes().split(b"\0") if x]
            parents[int(p.name)] = int((p / "stat").read_text().rsplit(")", 1)[1].split()[1])
        except (OSError, IndexError, ValueError):
            continue
        procs.append((int(p.name), argv))
    mine, pid = set(), os.getpid()
    while pid > 0 and pid not in mine:
        mine.add(pid)
        pid = parents.get(pid, 0)
    return procs, mine


def tmux_sessions() -> list[str]:
    """The tmux sessions, without the one this command runs in."""
    try:
        names = subprocess.run(["tmux", "ls", "-F", "#{session_name}"], capture_output=True, text=True, timeout=30, check=False).stdout.split()
        if os.environ.get("TMUX"):
            own = subprocess.run(["tmux", "display-message", "-p", "#S"], capture_output=True, text=True, timeout=30, check=False).stdout.strip()
            names = [n for n in names if n != own]
    except (OSError, subprocess.SubprocessError):
        return []
    return names


def listening(ports: list[tuple[str, int]]) -> list[int]:
    """Which of these (address, port) pairs cannot be bound, so something holds them."""
    held = []
    for host, port in ports:
        with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as s:
            s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
            try:
                s.bind((host, port))
            except OSError:
                held.append(port)
    return held


def port_holders(ports: list[int]) -> dict[str, str]:
    """{"port": "program (pid N)"} for each of these ports that a process this user can see listens on."""
    sockets = {}
    for table_file in ("/proc/net/tcp", "/proc/net/tcp6"):
        try:
            lines = Path(table_file).read_text().splitlines()[1:]
        except OSError:
            continue
        for f in (ln.split() for ln in lines):
            if len(f) > 9 and f[3] == "0A" and int(f[1].rsplit(":", 1)[1], 16) in ports:      # 0A: listening
                sockets[f"socket:[{f[9]}]"] = str(int(f[1].rsplit(":", 1)[1], 16))
    out: dict[str, str] = {}
    for p in Path("/proc").glob("[0-9]*") if sockets else ():
        try:
            held = {sockets[x] for x in (os.readlink(fd) for fd in (p / "fd").iterdir()) if x in sockets}
            argv = [x.decode(errors="replace") for x in (p / "cmdline").read_bytes().split(b"\0") if x]
        except OSError:
            continue
        for port in held:
            out[port] = ", ".join(filter(None, [out.get(port), f"{program_of(argv)} (pid {p.name})"]))
    return out


def honest_ports() -> list[tuple[str, int]]:
    return [("127.0.0.1", CFG[k]) for k in ("grpc", "http", "real_p2p", "red_front", "forward")] + [("0.0.0.0", AN.PORTS["p2p"])]


def probe(require_file: str | None = None, also_busy: tuple[str, ...] = ()) -> dict:
    """This machine, as the preflight judges it. It only reads."""
    procs, mine = read_processes()
    out = {"cores": os.cpu_count() or 1, "load1": os.getloadavg()[0], "mem_available_mb": AN.mem_available_mb(), "busy": busy_processes(procs, mine, also_busy),
           "sessions": tmux_sessions(), "tmux": bool(shutil.which("tmux")), "ports_in_use": listening(honest_ports()),
           "head": subprocess.run(["git", "-C", str(REPO), "rev-parse", "HEAD"], capture_output=True, text=True, check=False).stdout.strip(),
           "sha256": {}, "containers": None, "networks": None, "image": False, "docker_error": None,
           "require_file_present": bool(require_file) and Path(require_file).expanduser().exists()}
    out["port_holders"] = port_holders(out["ports_in_use"])
    for f in (AN.BIN / "agc_node", AN.BIN / "agc_miner", AN.EX / "agc_hostile_peer"):
        if f.exists():
            out["sha256"][f.name] = M.HS.sha256(f)
    try:
        out["containers"], out["networks"] = AN.all_prefixed()
        out["image"] = AN.docker("image", "inspect", AN.IMAGE, check=False).returncode == 0
    except AN.Fail as e:
        out["containers"], out["docker_error"] = None, str(e)[:200]
    return out


def container_reach(address: str, port: int) -> str | None:
    """On the victim's machine: can a container on the legs' own network open a TCP connection to the honest peer? None if it can, else why not."""
    name = f"{AN.PREFIX}reach"
    made = False
    try:
        with unbroken():
            AN.ensure_network()
            made = True
        r = AN.docker("run", "--rm", "--name", name, "--label", f"{AN.LABEL_K}={AN.LABEL_V}", "--network", AN.NET, AN.IMAGE,
                      "python3", "-c", REACH, address, str(port), check=False, timeout=90)
    finally:
        if made:      # a network that was there already is not ours to remove
            with unbroken():
                AN.rm_container(name)
                AN.rm_network(AN.NET)
    if r.returncode == 0:
        return None
    lines = r.stderr.strip().splitlines()
    why = lines[-1][:300] if lines else f"exit {r.returncode}"
    if r.returncode == 125:      # docker's own failure: nothing was tried
        raise Refused(f"the victim's machine: docker could not run the probe container: {why}")
    return why


def reach_problem(side: "Side", address: str) -> str | None:
    """Before any leg: a listener stands here where the shaper will, and a container on the victim's side connects to it. None if it did."""
    port = AN.PORTS["p2p"]
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as s:
        s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        try:
            s.bind((address, port))
            s.listen(4)
        except OSError as e:
            return f"this machine: cannot listen on {address}:{port} ({e}): --honest-address must be an address of this machine"
        why = side.reach(address, port)
        if why is None:
            s.settimeout(5)
            try:
                s.accept()[0].close()
            except OSError:
                why = "something answered, but it was not this machine"
    if why is None:
        return None
    source = "the victim machine" if side.ssh else f"the containers ({AN.SUPERNET_V4}; on one machine they are the victim machine)"
    return (f"a container on the victim's side cannot open a TCP connection to the honest peer at {address}:{port} ({why}). A firewall on the honest "
            f"machine (this one) must accept TCP port {port} from {source}; also check --honest-address")


# ---------------------------------------------------------------------------------------------------------------------------------------------
# the two sides
# ---------------------------------------------------------------------------------------------------------------------------------------------
class Side:
    """The victim's side: this machine, or another over `ssh`. Every command is one shell line, the same on both."""

    def __init__(self, ssh: str | None, repo: str | None) -> None:
        if ssh and (not HP.NAME_RE.match(ssh.split("@")[-1]) or not repo or not HP.PATH_RE.match(repo)):
            raise Refused("--victim-ssh needs a plain host name and --victim-repo a plain path to the clone there")
        self.ssh, self.repo = ssh, repo if ssh else str(REPO)
        self.python = "python3" if ssh else sys.executable

    def argv(self, line: str) -> list[str]:
        return ["ssh", "-o", "BatchMode=yes", "-o", "ServerAliveInterval=5", "-o", "ServerAliveCountMax=3", self.ssh, line] if self.ssh else ["bash", "-c", line]

    def sh(self, line: str, timeout: float = 300) -> subprocess.CompletedProcess:
        try:
            # its own session: a second Ctrl-C at the terminal must not kill the command that stops the leg
            return subprocess.run(self.argv(line), capture_output=True, text=True, timeout=timeout, check=False, start_new_session=True)
        except subprocess.TimeoutExpired as e:
            raise Refused(f"the victim's side did not answer within {timeout:.0f} s") from e

    def put(self, source: Path, relative: str) -> None:
        """Copy a file to `relative` under the home directory of the victim's side."""
        target = f'"$HOME"/{shlex.quote(relative)}'
        try:
            r = subprocess.run(self.argv(f"mkdir -p \"$(dirname {target})\" && cat > {target}"), input=source.read_bytes(), capture_output=True,
                               timeout=300, check=False, start_new_session=True)
        except subprocess.TimeoutExpired as e:
            raise Refused("the victim's side did not take the file within 300 s") from e
        if r.returncode != 0:
            raise Refused(f"the copy to the victim's side failed ({r.returncode}): {r.stderr.decode(errors='replace').strip()[-300:]}")

    def tool(self, script: str, *args: str) -> str:
        return f"cd {shlex.quote(self.repo)} && {shlex.quote(self.python)} testnet/scripts/{script} " + " ".join(shlex.quote(a) for a in args)

    def probe(self, require_file: str | None, also_busy: tuple[str, ...]) -> dict:
        if not self.ssh:
            return probe(require_file, also_busy)
        args = [*(["--require-file", require_file] if require_file else []), *(x for n in also_busy for x in ("--busy", n))]
        r = self.sh(self.tool("two_host_session.py", "probe", *args))
        if r.returncode != 0:
            raise Refused(f"the probe on {self.ssh} failed ({r.returncode}): {r.stderr.strip()[-400:]}")
        return json.loads(r.stdout)

    def reach(self, address: str, port: int) -> str | None:
        if not self.ssh:
            return container_reach(address, port)
        r = self.sh(self.tool("two_host_session.py", "reach", "--honest-address", address), 240)
        if r.returncode != 0:
            raise Refused(f"the connection probe on {self.ssh} failed ({r.returncode}): {r.stderr.strip()[-400:]}")
        return json.loads(r.stdout)["why"]

    def client_address(self) -> str:
        """This machine's address as the victim's machine sees it."""
        r = self.sh("echo $SSH_CONNECTION", 60)
        if r.returncode != 0 or not r.stdout.split():
            raise Refused("cannot read this machine's address from the ssh connection: give --honest-address")
        return r.stdout.split()[0]


def own_address() -> str:
    """The address of this machine's default route (no packet is sent)."""
    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as s:
        try:
            s.connect(("192.0.2.1", 9))
        except OSError as e:
            raise Refused(f"no default route ({e}): give --honest-address") from e
        return s.getsockname()[0]


def stop_process(p: subprocess.Popen | None, wait_s: float) -> None:
    if p is None or p.poll() is not None:
        return
    p.terminate()
    try:
        p.wait(timeout=wait_s)
    except subprocess.TimeoutExpired:
        p.kill()
        p.wait(timeout=30)


class HonestPeer:
    """The honest node and its shaper on this machine, a fresh node with an empty chain each run."""

    def __init__(self, base: Path, address: str, profile: str) -> None:
        self.dir, self.address, self.profile = base / "honest", address, profile
        self.stats_file = base / "shaper.json"
        self.node = self.shaper = None
        self.logs: list = []

    def _spawn(self, argv: list[str], log: str) -> subprocess.Popen:
        out = open(self.dir.parent / log, "w")
        self.logs.append(out)
        return subprocess.Popen(argv, stdin=subprocess.DEVNULL, stdout=out, stderr=subprocess.STDOUT, env={**os.environ, "HOME": str(self.dir)},
                                start_new_session=True)      # a Ctrl-C reaches the session, which stops these in its own order

    def start(self) -> tuple[str, str]:
        """Returns (public key, node id) once the node answers and the shaper listens."""
        shutil.rmtree(self.dir, ignore_errors=True)
        self.dir.mkdir(parents=True)
        self.stats_file.unlink(missing_ok=True)
        pk = AN.init_node(self.dir)
        ident = (self.dir / "localnet" / "config" / "base_node_id.json").read_text()
        node_id = json.loads("\n".join(ln for ln in ident.splitlines() if not ln.lstrip().startswith("//")))["node_id"]
        self.start_node()
        self.start_shaper()
        return pk, node_id

    def start_node(self) -> None:
        with unbroken():
            self.node = self._spawn(honest_argv(AN.BIN / "agc_node", self.dir, self.address), "honest-node.log")

    def fronts(self) -> list[str]:
        return ["--front", f"{self.address}:{AN.PORTS['p2p']}=127.0.0.1:{CFG['real_p2p']}"]

    def start_shaper(self) -> None:
        with unbroken():
            self.shaper = self._spawn([sys.executable, str(HERE / "link_shaper.py"), "--profile", self.profile, "--stats", str(self.stats_file),
                                       *self.fronts()], "shaper.log")
        self.wait_up(lambda: AN.tip_at(f"http://127.0.0.1:{CFG['http']}") and self.stats_file.exists())

    def wait_up(self, ready) -> None:
        end = time.monotonic() + CFG["up_wait_s"]
        while not ready():
            if self.died() or time.monotonic() > end:
                raise Refused(f"the honest peer or its shaper did not come up (see the logs in {self.dir.parent})")
            time.sleep(0.5)

    def died(self) -> list[str]:
        return [name for name, p in (("the honest node", self.node), ("the link shaper", self.shaper)) if p is not None and p.poll() is not None]

    def rss_kb(self) -> int | None:
        try:
            return M._status_kb(Path(f"/proc/{self.node.pid}/status").read_text(), "VmRSS")
        except (OSError, TypeError, AttributeError):
            return None

    def stats(self) -> dict | None:
        try:
            return json.loads(self.stats_file.read_text())
        except (OSError, ValueError):
            return None

    def stop(self) -> None:
        stop_process(self.shaper, 30)      # the shaper writes its last counters as it ends
        stop_process(self.node, 60)
        for f in self.logs:
            f.close()

    def alive(self) -> list[str]:
        return [name for name, p in (("the honest node", self.node), ("the link shaper", self.shaper)) if p is not None and p.poll() is None]


class ConsolePeer(HonestPeer):
    """The honest peer of the gate-chaining leg: the node runs in a tmux window, for its command shell; before the shaper opens, it mines the chain
    every node starts from, that chain is kept in `prefix.tar`, and it mines its own blocks above it. `red_target` is where the shaper's second front
    leads: the victim's listener."""

    def __init__(self, base: Path, address: str, profile: str, red_target: str) -> None:
        super().__init__(base, address, profile)
        self.red_target, self.console, self.node_pid = red_target, None, None
        self.prefix = base / "prefix.tar"
        self.chain: dict = {}

    def start_node(self) -> None:
        argv = honest_argv(AN.BIN / "agc_node", self.dir, self.address, console=True)
        line = f"exec env HOME={shlex.quote(str(self.dir))} " + " ".join(shlex.quote(x) for x in argv)
        console = GX.Console(HONEST_SESSION, line)
        with unbroken():
            console.start(self.dir.parent / "honest-node.log")
            self.console, self.node_pid = console, console.pid()
        self.wait_up(lambda: AN.tip_at(f"http://127.0.0.1:{CFG['http']}"))

    def stop_node(self) -> None:
        if self.console is None:
            return
        if self.node_pid and self.console.alive():
            with contextlib.suppress(ProcessLookupError):
                os.kill(self.node_pid, signal.SIGTERM)
            end = time.monotonic() + 60
            while self.console.alive() and time.monotonic() < end:
                time.sleep(0.2)
            if self.console.alive():
                with contextlib.suppress(ProcessLookupError):
                    os.kill(self.node_pid, signal.SIGKILL)
        self.console.kill()
        self.console = self.node_pid = None

    def mine(self, blocks: int) -> str:
        """Mine on the honest node and return the hash of its new tip."""
        node, end = {"grpc": f"127.0.0.1:{CFG['grpc']}", "i": 0}, time.monotonic() + CFG["up_wait_s"]
        while True:
            try:
                want = AN.mine(node, blocks)[-1]["hash"]
                break
            except AN.Fail:      # its gRPC may not be up yet; a part of the blocks mined is not tried again
                tip = AN.tip_at(f"http://127.0.0.1:{CFG['http']}")
                if time.monotonic() > end or (tip or {}).get("height"):
                    raise
                time.sleep(1)
        self.wait_up(lambda: (AN.tip_at(f"http://127.0.0.1:{CFG['http']}") or {}).get("hash") == want)
        return want

    def start_shaper(self) -> None:
        prefix_hash = self.mine(HS.PREFIX_BLOCKS)
        self.stop_node()      # its database is copied while nothing writes to it
        data = GX.chain_dir(self.dir)
        AN.run(["tar", "-C", str(data), "-cf", str(self.prefix), *GX.PARTS])
        self.start_node()
        self.chain = {"prefix_hash": prefix_hash, "honest_tip": self.mine(HS.HONEST_BLOCKS)}
        super().start_shaper()
        self.console.open_shell(CFG["up_wait_s"])

    def fronts(self) -> list[str]:
        return [*super().fronts(), "--reverse-front", f"127.0.0.1:{CFG['red_front']}={self.red_target}"]

    def dial(self, pk: str, first: bool) -> None:
        self.console.cmds(GX.dial_commands(pk, f"/ip4/127.0.0.1/tcp/{CFG['red_front']}", first))

    def died(self) -> list[str]:
        gone = self.console is not None and not self.console.alive()
        return (["the honest node"] if gone else []) + (["the link shaper"] if self.shaper is not None and self.shaper.poll() is not None else [])

    def rss_kb(self) -> int | None:
        try:
            return M._status_kb(Path(f"/proc/{self.node_pid}/status").read_text(), "VmRSS")
        except (OSError, TypeError):
            return None

    def stop(self) -> None:
        stop_process(self.shaper, 30)
        self.stop_node()
        for f in self.logs:
            f.close()

    def alive(self) -> list[str]:
        up = self.console is not None and self.console.alive()
        return (["the honest node"] if up else []) + (["the link shaper"] if self.shaper is not None and self.shaper.poll() is None else [])


class Relay:
    """Passes a leg's output through, and makes the honest node dial the victim from the leg's `dial` line until its `stop` line."""

    def __init__(self, stream, dial) -> None:
        self.stream, self.dial, self.lock = stream, dial, threading.Lock()
        self.want: str | None = None
        self.added: set[str] = set()
        self.dials, self.errors, self.done = 0, [], threading.Event()
        self.reader = threading.Thread(target=self._read, daemon=True)
        self.dialler = threading.Thread(target=self._dial, daemon=True)
        self.wake = threading.Event()
        self.reader.start()
        self.dialler.start()

    def line(self, text: str) -> None:
        if not text.startswith(GX.MARK):
            sys.stdout.write(text)
            sys.stdout.flush()
            return
        word, _, rest = text[len(GX.MARK):].strip().partition(" ")
        pk = None
        if word == "dial":
            try:
                pk = str(json.loads(rest)["pk"])
            except (ValueError, KeyError, TypeError):
                pk = ""
            if not GX.HEX64.match(pk):      # it goes into a command shell
                self.errors.append("the leg asked for a dial with no plain public key")
                return
        with self.lock:
            self.want = pk
        self.wake.set()

    def _read(self) -> None:
        for text in self.stream:
            try:
                self.line(text)
            except OSError:      # the terminal is gone: the leg's lines are still read, or it would block
                pass

    def _dial(self) -> None:
        while not self.done.is_set():
            with self.lock:
                pk = self.want
            if pk:
                try:
                    self.dial(pk, pk not in self.added)
                    self.added.add(pk)
                    self.dials += 1
                except Exception as e:      # noqa: BLE001. Recorded; the leg judges the link from the victim's own log
                    self.errors.append(str(e)[:200])
            self.wake.wait(GX.CFG["dial_every_s"])
            self.wake.clear()

    def close(self) -> None:
        self.done.set()
        self.wake.set()
        self.reader.join(timeout=30)
        self.dialler.join(timeout=60)


def open_forward_tunnel(side: Side, target: str) -> subprocess.Popen:
    """This machine's `forward` port leads to the victim's listener `target`, over its own ssh connection."""
    argv = HP.tunnel_argv({"name": "victim", "ssh": side.ssh}, [], reverse=False)
    argv[-1:-1] = ["-L", f"127.0.0.1:{CFG['forward']}:{target}"]
    p = subprocess.Popen(argv, stdin=subprocess.DEVNULL, start_new_session=True)
    end = time.monotonic() + CFG["tunnel_wait_s"]
    try:
        while not listening([("127.0.0.1", CFG["forward"])]):      # ssh holds the port once the forward stands
            if p.poll() is not None or time.monotonic() > end:
                raise Refused(f"the tunnel to the victim's listener on {side.ssh} did not open (port {CFG['forward']} in use here?)")
            time.sleep(0.2)
    except BaseException:
        with unbroken():
            stop_process(p, 10)
        raise
    return p


def open_reverse_tunnel(side: Side) -> tuple[subprocess.Popen, int, int]:
    ports = (CFG["tunnel_base"], CFG["tunnel_base"] + 1)
    specs = [{"host": "victim", "local_port": CFG[k], "remote_port": there} for k, there in zip(("grpc", "http"), ports)]
    p = subprocess.Popen(HP.tunnel_argv({"name": "victim", "ssh": side.ssh}, specs, reverse=True), stdin=subprocess.DEVNULL, start_new_session=True)
    check = shlex.quote(f"import urllib.request; urllib.request.urlopen('http://127.0.0.1:{ports[1]}/get_agc_tip', timeout=3)")
    end = time.monotonic() + CFG["tunnel_wait_s"]
    try:
        while side.sh(f"python3 -c {check}", 60).returncode != 0:
            if p.poll() is not None or time.monotonic() > end:
                raise Refused(f"the tunnel to {side.ssh} did not open (ports {ports} in use there?)")
            time.sleep(1)
    except BaseException:      # a signal too: the caller never gets this process, so it is stopped here
        with unbroken():
            stop_process(p, 10)
        raise
    return p, *ports


def stop_line(repo: str, run_dir: str) -> str:
    """The shell line that stops a leg. A leg stopped as soon as it is started may not have written its pid yet: it is waited for."""
    pid = shlex.quote(f"{run_dir}/leg.pid")
    return f"cd {shlex.quote(repo)} && for i in $(seq 50); do [ -s {pid} ] && break; sleep 0.2; done && kill -TERM $(cat {pid})"


def one_run(entry: dict, side: Side, a, address: str, row: dict, samples: list) -> None:
    """Start the honest peer and its shaper, run the leg against it, stop everything and look for what was left. Fills `row`, whatever happens."""
    base = safe_run_dir(a.run_dir) / entry["id"]
    base.mkdir(parents=True, exist_ok=True)
    run_dir = f"{a.out}/{a.session}/{entry['id']}"
    cores = os.cpu_count() or 1
    watch = LoadStop(a.stop_load if a.stop_load is not None else CFG["stop_load_share"] * cores, a.mem_floor_mb, CFG["stop_samples"])
    console = entry.get("console", False)
    forward, relay, prefix_name = None, None, f"{PREFIX_DIR}/{a.session}-{entry['id']}.tar"
    if console:
        peer = ConsolePeer(base, address, entry["profile"], f"127.0.0.1:{CFG['forward']}" if side.ssh else GX.target_p2p())
    else:
        peer = HonestPeer(base, address, entry["profile"])
    leg_proc, tunnel, leg, died, stopped = None, None, None, [], None
    try:
        pk, node_id = peer.start()
        grpc, http = CFG["grpc"], CFG["http"]
        if side.ssh:
            tunnel, grpc, http = open_reverse_tunnel(side)
        record = peer_record(pk, node_id, address, entry["profile"], grpc, http)
        if console:
            if side.ssh:
                forward = open_forward_tunnel(side, GX.target_p2p())
            side.put(peer.prefix, prefix_name)
            record["gate"] = {**peer.chain, "prefix": prefix_name}
        low = watch.add(0.0, os.getloadavg()[0], AN.mem_available_mb(), peer.rss_kb())
        if low:
            raise Refused(f"not started, by the load rule: {low}")
        with unbroken():
            leg_proc = subprocess.Popen(side.argv(leg_script(side.repo, side.python, run_dir, entry["matrix"], record)), start_new_session=True,
                                        **({"stdout": subprocess.PIPE, "text": True, "errors": "replace"} if console else {}))
            if console:
                relay = Relay(leg_proc.stdout, peer.dial)
            row["started"] = time.strftime("%Y-%m-%d %H:%M:%S %z")
        t0 = time.monotonic()
        while leg_proc.poll() is None:
            stopped = watch.add(time.monotonic() - t0, os.getloadavg()[0], AN.mem_available_mb(), peer.rss_kb())
            stopped = f"stopped by the load rule: {stopped}" if stopped else None
            if not stopped and time.monotonic() - t0 > CFG["leg_timeout_s"]:
                stopped = f"stopped: the leg did not end within {CFG['leg_timeout_s']} s"
            died = peer.died()
            if stopped or died:
                break
            time.sleep(CFG["sample_every_s"])
        died = died or peer.died()
        if leg_proc.poll() is not None and not stopped:
            r = side.sh(f"cd {shlex.quote(side.repo)} && cat {shlex.quote(run_dir + '/' + entry['matrix'] + '.json')}")
            leg = json.loads(r.stdout) if r.returncode == 0 else None
    except (Refused, AN.Fail, OSError, ValueError) as e:
        stopped = f"{type(e).__name__}: {e}"[:600]
    except KeyboardInterrupt:
        stopped = "stopped: the session got a signal"
        raise
    finally:
        with unbroken():      # a second signal does not cut this short
            asked = False
            if leg_proc is not None and leg_proc.poll() is None:      # the leg's own teardown runs on the signal
                try:
                    r = side.sh(stop_line(side.repo, run_dir), 60)
                    if r.returncode != 0:
                        raise Refused(f"the stop failed ({r.returncode}): {r.stderr.strip()[-200:]}")
                    asked = True
                except (Refused, OSError) as e:
                    AN.say(f"{entry['id']}: the leg could not be stopped cleanly: {e}")      # the peer below is still stopped
                    leg_proc.kill()
            stop_process(tunnel, 10)
            stop_process(forward, 10)
            peer.stop()      # at once, while the leg is still tearing down: a teardown takes minutes
            if asked:
                try:
                    leg_proc.wait(timeout=CFG["stop_wait_s"])
                except subprocess.TimeoutExpired as e:
                    AN.say(f"{entry['id']}: the leg could not be stopped cleanly: {e}")
                    leg_proc.kill()
            if relay is not None:
                relay.close()
                row["honest_dials"], row["honest_dial_errors"] = relay.dials, len(relay.errors)
            if console:
                try:
                    side.sh(f'rm -f "$HOME"/{shlex.quote(prefix_name)}', 60)
                except Refused as e:
                    AN.say(f"{entry['id']}: the copied chain stays on the victim's side: {e}")
            if leg_proc is not None:
                row["stopped"] = time.strftime("%Y-%m-%d %H:%M:%S %z")
            samples.append({"id": entry["id"], "samples": watch.samples})
            row["load_peak"], row["mem_available_mb_min"] = watch.peak()
            row.update(run_verdict(leg, stopped, died, peer.stats()))
            if leg:
                block = leg.get("honest_block") or {}
                row.update({"honest_block_s": block.get("seconds"), "bound_s": block.get("bound_s"), "leg_result": leg})
            row["link"] = link_counts(peer.stats())
            if leg_proc is not None:
                after = side.probe(None, ())
                held = listening(honest_ports())
                row["leftovers"] = leftover_problems(after["containers"] or [], after["networks"] or [], held, peer.alive(), port_holders(held))
                row["leftovers"] += [f"tmux session {x} is left on the victim's machine" for x in after.get("sessions", []) if x == GX.SESSION]
                if after["containers"] is None:
                    row["leftovers"].append(f"docker could not be read after the run: {after['docker_error']}")
                if after["containers"] or after["networks"]:      # the preflight saw none: what is there now is this run's
                    side.sh(side.tool("addr_net.py", "down"))


def cmd_run(plan: list[dict], side: Side, a) -> int:
    address = check_address(a.honest_address or (side.client_address() if side.ssh else own_address()))
    victim, honest = side.probe(a.require_file, tuple(a.busy)), probe(None, tuple(a.busy))
    if not side.ssh:
        honest = victim
    bad = preflight_problems(victim, honest, not side.ssh, a.require_file, a.start_load_share, any(p["console"] and not p["not_run"] for p in plan))
    if not bad:      # last: it makes a container, so only on machines that passed everything else
        why = reach_problem(side, address)
        bad = [why] if why else []
    if bad:
        print("REFUSED, nothing was started:\n  " + "\n  ".join(bad), file=sys.stderr)
        return 2
    if a.command == "preflight":
        print(f"preflight: ok; {len(plan)} runs planned, the honest peer at {address}")
        return 0
    figures = one_machine_figures({n: (REPO / n).read_text() for n in ONE_MACHINE_RESULTS if (REPO / n).exists()})
    out = REPO / a.out / a.session
    out.mkdir(parents=True, exist_ok=True)
    session = {"session": a.session, "commit": honest["head"], "same_machine": not side.ssh}      # no address or host name: the file may be published
    rows, samples, i, halt = [], [], 0, None
    try:
        while i < len(plan):
            entry = plan[i]
            row = {k: entry[k] for k in ("id", "leg", "matrix", "profile", "repeat")} | {"commit": honest["head"], "verdict": "not_run", "reasons": []}
            rows.append(row)
            if entry["not_run"]:
                row["reasons"] = [entry["not_run"]]
            elif halt:
                row["reasons"] = [halt]
            else:
                AN.say(f"== {entry['id']} ({i + 1} of {len(plan)})")
                try:
                    one_run(entry, side, a, address, row, samples)
                except KeyboardInterrupt:      # what was started is stopped (one_run); the rest of the plan is recorded as not run
                    STOP["signal"] = STOP["signal"] or signal.SIGINT
                (out / f"{entry['id']}.json").write_text(json.dumps(row, indent=1, default=str) + "\n")
                plan = with_repeats(plan, i, row.get("honest_block_s"), row.get("bound_s"))
                if STOP["signal"] is not None:
                    halt = "not made: the session got a signal and stopped"
                elif any(M.NEVER_CONNECTED in str(x) for x in row["reasons"]):      # the next run would wait as long for the same nothing
                    halt = (f"not made: in {entry['id']} the victim never connected to its honest peer, and a later run would fail the same way "
                            "(check the firewall on the honest machine and --honest-address)")
            AN.say(f"{entry['id']}: {row['verdict']}: {row['reasons']}")
            i += 1
    finally:
        problems = schedule_problems(plan, rows)
        session.update({"planned": [p["id"] for p in plan], "schedule_problems": problems,
                        "runs": [{k: v for k, v in r.items() if k != "leg_result"} for r in rows]})
        (out / "session.json").write_text(json.dumps(session, indent=1, default=str) + "\n")
        (out / "load.json").write_text(json.dumps(samples, default=str) + "\n")
        (out / "table.md").write_text("What this does not show: one operator; a user-space link shaper; the attackers are beside the victim.\n\n"
                                      + table(rows, figures) + "\n")
    print(table(rows, figures))
    started = sum(bool(r.get("started") and r.get("stopped")) for r in rows)
    print(f"\nschedule: {'OK' if not problems else 'NOT KEPT'}: {started} of {sum(not p['not_run'] for p in plan)} runs started and stopped, "
          f"{sum(bool(p['not_run']) for p in plan)} planned as NOT RUN; results in {out}")
    for x in problems:
        print(f"  {x}")
    return exit_code(plan, rows)


def plan_text(plan: list[dict], a) -> str:
    where = f"--victim-ssh {a.victim_ssh} --victim-repo {a.victim_repo or 'PATH'} " if a.victim_ssh else ""
    lines = ["Two-machine session. This command starts nothing.", "",
             f"This machine: 1 agc_node (ports {CFG['grpc']}, {CFG['http']}, {CFG['real_p2p']} on 127.0.0.1) and 1 link_shaper.py (port {AN.PORTS['p2p']} "
             f"on the honest peer's address); about {CFG['honest_need_mb']} MB free needed.",
             f"The victim's machine: {M.CFG['nodes']} containers of addr_net.py (all but the victim are stopped), the hostile containers, agc_miner; "
             f"about {victim_need_mb()} MB free needed."
             + (f" The gate-chaining leg instead: 2 node containers and 1 hostile one in the target's network, a tmux session {GX.SESSION}; on this machine "
                f"agc_miner, a tmux session {HONEST_SESSION} and ports {CFG['red_front']} and {CFG['forward']}." if any(p["console"] for p in plan) else "")
             + (f" Ports {CFG['tunnel_base']} and {CFG['tunnel_base'] + 1} there lead back to the peer (ssh -R)." if a.victim_ssh else
                " Both are this machine (dry run)."),
             f"The firewall on this machine must accept TCP {AN.PORTS['p2p']} from the victim's machine (on one machine: from the containers); "
             "one short-lived container proves it before any leg.", "", "Runs, in order:"]
    for i, p in enumerate(plan, 1):
        what = f"NOT RUN: {p['not_run']}" if p["not_run"] else f"attack_matrix.py --leg {p['matrix']}, about {p['minutes']} min [ESTIMATE]"
        lines.append(f"  {i:2}. {p['id']:28} {what}")
    lines += ["", f"In all about {sum(p['minutes'] for p in plan)} minutes [ESTIMATE]; a run near its bound is made twice more.", "",
              "Tell the owner of the victim's machine:", "  " + gate_text(plan, a.require_file), "", "Run it with:",
              f"  python3 testnet/scripts/two_host_session.py run {where}--legs {','.join(a.legs)} --profiles {','.join(a.profiles)}"
              + (f" --require-file {shlex.quote(a.require_file)}" if a.require_file else "")]
    return "\n".join(lines)


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("command", choices=("plan", "preflight", "run", "probe", "reach"))
    ap.add_argument("--victim-ssh", help="the ssh name of the victim's machine (none: both sides are this machine)")
    ap.add_argument("--victim-repo", help="the path of the clone on that machine")
    ap.add_argument("--honest-address", help="this machine's IPv4 address as the victim reaches it (default: read from the ssh connection or the default route)")
    ap.add_argument("--legs", default=",".join(x["name"] for x in LEGS))
    ap.add_argument("--profiles", default=",".join(PROFILES), help="link_shaper.py profiles")
    ap.add_argument("--require-file", help="a file that must exist on the victim's machine before anything starts: its owner's consent")
    ap.add_argument("--busy", action="append", default=[], help="one more program or script name that means a machine is busy (repeatable)")
    ap.add_argument("--start-load-share", type=float, default=CFG["start_load_share"], help="refuse to start over this share of the cores (load)")
    ap.add_argument("--stop-load", type=float, help="stop a leg over this load on this machine (default: a share of its cores)")
    ap.add_argument("--mem-floor-mb", type=int, default=CFG["mem_floor_mb"], help="stop a leg under this much free memory on this machine")
    ap.add_argument("--out", default="testnet/results/two-host", help="results directory, relative to each clone")
    ap.add_argument("--session", default=time.strftime("%Y%m%d-%H%M%S"), help="the name of this session's directory under --out")
    ap.add_argument("--run-dir", type=Path, default=Path.home() / "scratch-tmp" / "agc-two-host", help="the honest node's data and logs")
    a = ap.parse_args(argv)
    if a.command == "probe":
        print(json.dumps(probe(a.require_file, tuple(a.busy))))
        return 0
    try:
        a.legs, a.profiles = a.legs.split(","), [p.upper() for p in a.profiles.split(",")]
        plan = planned(a.legs, a.profiles)
        if not all(p in LS.PROFILES for p in a.profiles):
            raise Refused("a profile is not in link_shaper.PROFILES")
        if not HP.PATH_RE.match(a.out) or os.path.isabs(a.out) or ".." in Path(a.out).parts or not HP.NAME_RE.match(a.session):
            raise Refused("--out must be a plain path inside the clone, --session a plain name")
        if a.command == "plan":
            print(plan_text(plan, a))
            return 0
        STOP.update({"signal": None, "held": 0})
        # SIGINT too: a shell's background job starts with it ignored. A closed terminal ends like Ctrl-C.
        for sig in (signal.SIGTERM, signal.SIGINT, signal.SIGHUP):
            signal.signal(sig, on_stop_signal)
        if a.command == "reach":
            print(json.dumps({"why": container_reach(check_address(a.honest_address or ""), AN.PORTS["p2p"])}))
            return 0
        return cmd_run(plan, Side(a.victim_ssh, a.victim_repo), a)
    except KeyboardInterrupt:
        AN.say("two_host_session: stopped by a signal")
        return 2
    except (Refused, AN.Fail) as e:
        print(f"two_host_session: {e}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
