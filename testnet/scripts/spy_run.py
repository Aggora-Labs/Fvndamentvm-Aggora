#!/usr/bin/env python3
"""Story 22.22 (D-836): the spy's live run. On the running private network (up.sh) it funds one wallet, builds N real payments from N distinct
notes, starts `agc_hostile_peer spy` against EVERY node, writes the ground truth BEFORE it submits anything, offers each payment to a known node
and mines each block on a known node, then stops the spy and runs its scorer.

  testnet/scripts/spy_run.py --out testnet/results/story-22-22 [--payments 120] [--blocks 30] [--seed 2222]

Story 22.25 (D-836): the same measurement on Story 20.7's address network (ten containers with distinct addresses), the spy in its own labelled
container with its own address. The network is brought up and taken down outside this file; this file removes only its own spy container.

  grep MemAvailable /proc/meminfo                         # before the start: pass it in MB as --mem-before-mb, or the RAM line leaves the network out
  testnet/scripts/up.sh --mode addr --nodes 10
  testnet/scripts/spy_run.py --mode addr --out testnet/results/story-22-25/run1 --seed 22251 --mem-before-mb <MB>
  testnet/scripts/down.sh --mode addr                     # always, however the run ends
  testnet/scripts/spy_run.py --compare testnet/results/story-22-22/report.json --runs <three or more run directories> [--out <comparison.json>]

Writes truth.json, spy_log.jsonl, report.json and run.json into --out. It never overwrites an earlier run. Tear the network down after (down.sh).
It measures ONE machine (loopback, or one Docker bridge): the report says what that does not show. [CANDIDATE].
"""
from __future__ import annotations

import argparse
import hashlib
import json
import random
import subprocess
import sys
import threading
import time
from pathlib import Path

SCRIPTS = Path(__file__).resolve().parent
sys.path.insert(0, str(SCRIPTS))

import addr_net as AN  # noqa: E402  (Story 20.7: the address plan, the label guards, the checks)

# Story 22.25: the spy's own address, in a /16 that no node, hostile or honest container uses. In dicts, as addr_net.py keeps its own numbers.
SPY_HOST = {"v4_range": 7, "v4_host": 10, "v6_range": 3, "v6_host": 128}
LEAST = {"addr_runs": 3, "ram_sample_s": 1, "addr_nodes": 10}      # addr_nodes: the report's text says ten containers
# what the runs of one comparison must share (their `run.json`): another build or another setting is another measurement
SAME_IN_EVERY_RUN = ("sha256", "relay_constants_of_the_node_binary", "nodes", "payments_submitted", "blocks_measured", "poll_ms", "submit_gap_s",
                     "block_gap_s")

PAYMENT_BATCHES = 5          # the payments go in over this many blocks, so the pool holds some while the spy polls
MIN_PAYMENTS, MIN_BLOCKS = 100, 20      # the spec's least volumes
SPARE_NOTES = 8
COINBASE_TAG = "33" * 32
OUTPUTS = ("truth.json", "spy_log.jsonl", "report.json", "run.json")


def origins(count: int, nodes: int, rng: random.Random) -> list[int]:
    """`count` origins over `nodes` nodes, each node as often as the next (to one), in a shuffled order."""
    out = [i % nodes for i in range(count)]
    rng.shuffle(out)
    return out


def assign_origins(payments: int, blocks: int, nodes: int, seed: int) -> tuple[list[int], list[int]]:
    """The origin of every payment and of every block, from the seed alone."""
    rng = random.Random(seed)
    return origins(payments, nodes, rng), origins(blocks, nodes, rng)


def spy_target(pk: str, p2p) -> str:
    addr = str(p2p) if str(p2p).startswith("/") else f"/ip4/127.0.0.1/tcp/{p2p}"
    return f"{pk}@{addr}"


def opening_tip(tip: int, last_fund: int, maturity: int, epoch_len: int) -> int:
    """The tip to build the stock at: every funding coinbase matured, and the next block the FIRST of an epoch (so a stock built here can be
    mined in any of the epoch's blocks)."""
    least = max(tip, last_fund + maturity)
    return (least // epoch_len + 1) * epoch_len - 1


def batches(items: list, parts: int) -> list[list]:
    size = -(-len(items) // parts)
    return [items[i:i + size] for i in range(0, len(items), size)]


def truth_doc(nodes: int, payments: list[dict], blocks: list[dict]) -> dict:
    return {"nodes": nodes, "payments": [{"id": p["id"], "origin": p["origin"]} for p in payments],
            "blocks": [{"id": b["id"], "origin": b["origin"]} for b in blocks if b.get("id")],
            "planned_block_origins": [b["origin"] for b in blocks]}


def write_json(path: Path, value) -> None:
    tmp = path.with_suffix(path.suffix + ".tmp")
    tmp.write_text(json.dumps(value, indent=1) + "\n")
    tmp.replace(path)


def wait_connected(proc: subprocess.Popen, out_file: Path, nodes: int, timeout: float) -> None:
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        for line in out_file.read_text().splitlines():
            if line.startswith("{") and json.loads(line).get("spy") == "connected":
                if json.loads(line)["nodes"] != nodes:
                    raise RuntimeError(f"the spy is connected to {line}, not to all {nodes} nodes")
                return
        if proc.poll() is not None:
            raise RuntimeError(f"the spy exited {proc.returncode} before it connected")
        time.sleep(0.2)
    raise RuntimeError(f"the spy did not connect within {timeout:.0f} s")


# ---------------------------------------------------------------------------------------------------------------------------------------------
# Story 22.25: the address network
# ---------------------------------------------------------------------------------------------------------------------------------------------
class AddrNet:
    """The running address network (`addrnet.json`) in the shape agc_live's readers expect: gRPC is the port published on 127.0.0.1, HTTP and p2p
    are the container's own address."""

    def __init__(self, record: dict) -> None:
        self.record = record
        self.nodes = [{"i": x["i"], "name": x["name"], "pk": x["pk"], "v4": x["v4"], "dir": x["dir"], "http": x["http"], "grpc": x["host_grpc"],
                       "p2p": f"/ip4/{x['v4']}/tcp/{record['ports']['p2p']}"} for x in record["node"]]
        self.n = len(self.nodes)

    def pk(self, i: int) -> str:
        return self.nodes[i]["pk"]


def spy_address() -> dict:
    v4 = f"10.{240 + SPY_HOST['v4_range']}.0.{SPY_HOST['v4_host']}"
    v6 = f"fd20:{0x7a00 + SPY_HOST['v6_range']:x}::{SPY_HOST['v6_host']:x}"
    return {"j": -2, "name": f"{AN.PREFIX}spy", "v4": v4, "v6": v6, "v4_range": AN.v4_range_of(v4), "v6_range": AN.v6_range_of(v6)}


def spy_argv(tool: str, net, log: str, stop: str, poll_ms: int) -> list[str]:
    """`agc_hostile_peer [...] spy`, one `--node` a node, in node order (the position is the node's number in the log)."""
    argv = [tool, "spy"]
    for i in range(net.n):
        argv += ["--node", spy_target(net.pk(i), net.nodes[i]["p2p"])]
    return argv + ["--log", log, "--stop-file", stop, "--poll-ms", str(poll_ms), "--max-secs", "1800"]


def spy_container_argv(net, spy_dir: Path, log: Path, stop: Path, poll_ms: int) -> list[str]:
    """The `docker run` of the spy: named and labelled as every object of addr_net.py, at its own address, seeing ONLY its own log directory (not the
    node data, not the wallet, not the ground truth)."""
    h = spy_address()
    docker_args = AN.hostile_docker_args(h, h["name"])
    run_mount = f"{AN.RUN}:{AN.RUN}:ro"        # a hostile container reads the victim's config from it; the spy needs nothing of a node's
    at = docker_args.index(run_mount)
    docker_args[at - 1:at + 1] = ["-v", f"{spy_dir}:{spy_dir}"]
    tool_args = spy_argv("/agc/bin/agc_hostile_peer", net, str(log), str(stop), poll_ms)
    return ["docker", *docker_args, tool_args[0], "--listen-ip", h["v4"], *tool_args[1:]]


def peer_graph(per_node: dict[str, list], plan: list[dict], p2p_port: int) -> dict:
    """Who each node holds a p2p connection with, from its own `ss`: node numbers, whether the spy is one of them, and any address that is neither."""
    number = {x["v4"]: x["i"] for x in plan}
    spy = spy_address()["v4"]
    out = {}
    for x in plan:
        seen = {c[2] for c in AN.p2p_connections(per_node.get(x["name"], []), p2p_port)}
        out[str(x["i"])] = {"nodes": sorted({number[a] for a in seen if a in number}), "spy": spy in seen,
                            "others": sorted(a for a in seen if a not in number and a != spy)}
    return out


def graph_failures(with_the_spy: dict) -> list[str]:
    """A node the spy does not reach at its own address, a node with no other node as a peer, or one that holds a peer which is neither."""
    bad = [f"node {i} holds no connection from the spy's own address" for i, row in with_the_spy.items() if not row["spy"]]
    bad += [f"node {i} holds no connection to another node" for i, row in with_the_spy.items() if not row["nodes"]]
    return bad + [f"node {i} holds unplanned peers {row['others']}" for i, row in with_the_spy.items() if row["others"]]


def mine_addr(net, node: int, blocks: int, coinbase: tuple[str, str] | None = None) -> list[dict]:
    """agc_miner against one node of the address network (no monerod there: the miner uses its canned Monero template, as `addr_net.mine` does)."""
    argv = [str(AN.BIN / "agc_miner"), "--fail-fast", "--grpc", f"http://127.0.0.1:{net.nodes[node]['grpc']}", "--network", "localnet", "--miner-index", str(node),
            "--blocks", str(blocks)]
    if coinbase:
        argv += ["--coinbase-pk", coinbase[0], "--coinbase-tag", coinbase[1]]
    r = AN.run(argv, check=False, timeout=max(120, 60 * blocks))
    rows = [json.loads(x) for x in r.stdout.splitlines() if x.startswith("{")]
    if r.returncode != 0 or len(rows) != blocks:
        raise AN.Fail(f"agc_miner against node {node}: {len(rows)} of {blocks} block(s), exit {r.returncode}: {r.stderr[-400:]}")
    return rows


class RamWatch:
    """The lowest MemAvailable of the host while it runs (the machine is shared, so the peak read from it is approximate)."""

    def __init__(self, before_mb: int | None) -> None:
        self.before = before_mb or AN.mem_available_mb()
        self.low = AN.mem_available_mb()
        self._stop = threading.Event()
        self._thread = threading.Thread(target=self._loop, daemon=True)
        self._thread.start()

    def _loop(self) -> None:
        while not self._stop.wait(LEAST["ram_sample_s"]):
            self.low = min(self.low, AN.mem_available_mb())

    def peak_mb(self) -> int:
        self._stop.set()
        self._thread.join()
        return max(0, self.before - self.low)


def does_not_show_addr() -> list[str]:
    return [
        "one machine, one kernel, one Docker bridge: no real latency, loss or routing (no netem was added), so first-seen still measures local scheduling",
        "the spy holds one connection to EVERY node; a real attacker holds connections to only a fraction of the nodes",
        "the result is for the relay policy printed under relay_policy; Story 22.19 (relay order) is not built and Story 22.26b (a stem phase) is not ruled",
        "the pool is polled through method 6 only; the method 7 and method 9 probes of DW-1401 and DW-1400 were not run",
        "nothing here is a claim about a real network; Ege reads the figure before any sentence of Story 22.29a quotes it",
        "[CANDIDATE]: nothing here is external review, and nothing clears I-9",
    ]


def addr_report(scored: dict) -> dict:
    """The scorer's report with its loopback-run `does_not_show` list (written in 22.22's tool) replaced by this network's; no figure is touched."""
    return {**scored, "network": "address mode: ten containers with distinct addresses on one bridge of one machine", "does_not_show": does_not_show_addr()}


# ---------------------------------------------------------------------------------------------------------------------------------------------
# Story 22.25: the comparison, computed from the result files
# ---------------------------------------------------------------------------------------------------------------------------------------------
KINDS = ("payments", "blocks")
FIGURES = ("items", "heard", "right", "share_right", "false_attributions", "baseline_chance", "baseline_all_relay_at_once",
           "control_shuffled_origins", "control_oracle", "median_lead_of_first_over_second_ns")


def compare(loopback: dict, runs: list[tuple[str, dict]]) -> dict:
    """The loopback report beside every address-mode report, per kind: each figure, and the difference of the hit rate in percentage points. A
    report that lacks a figure (a control above all) is a KeyError, never a blank cell."""
    if len(runs) < LEAST["addr_runs"]:
        raise ValueError(f"at least {LEAST['addr_runs']} address-mode runs are needed (one run is one sample), got {len(runs)}")
    out = {}
    for kind in KINDS:
        base = {f: loopback[kind][f] for f in FIGURES}
        rows = [{"run": name, **{f: r[kind][f] for f in FIGURES}} for name, r in runs]
        shares = [x["share_right"] for x in rows]
        pooled = sum(x["right"] for x in rows) / sum(x["items"] for x in rows)
        out[kind] = {"loopback": base, "address_runs": rows, "address_share_min": min(shares), "address_share_max": max(shares),
                     "address_share_pooled": pooled, "difference_points_by_run": [round(100 * (x - base["share_right"]), 1) for x in shares],
                     "difference_points_pooled": round(100 * (pooled - base["share_right"]), 1)}
    return out


def check_runs(runs: list[tuple[str, dict]]) -> None:
    """What `--compare` accepts: complete address-mode runs (their `run.json`) of the same binaries and settings, with green address checks and
    distinct seeds."""
    seeds = {}
    for name, record in runs:
        if "spy_address" not in record:
            raise ValueError(f"{name} is not an address-mode run")
        if record["payment_states_after_the_run"].get("included", 0) != record["payments_submitted"]:
            raise ValueError(f"{name} is a partial run: {record['payment_states_after_the_run']}")
        if any(record["address_checks_after"].values()):
            raise ValueError(f"{name} failed its address checks after the run: {record['address_checks_after']}")
        if record["seed"] in seeds:
            raise ValueError(f"{name} has the seed of {seeds[record['seed']]}: one sample is not counted twice")
        seeds[record["seed"]] = name
        differ = [k for k in SAME_IN_EVERY_RUN if record.get(k) != runs[0][1].get(k)]
        if differ:
            raise ValueError(f"{name} differs from {runs[0][0]} in {differ}: unlike runs are not pooled")


def render_table(comparison: dict) -> str:
    """One markdown table: loopback (22.22) in the first column, one column a run."""
    pct = lambda v: f"{100 * v:.1f} %"      # noqa: E731
    names = [x["run"] for x in comparison["payments"]["address_runs"]]
    lines = ["| | Loopback (22.22) | " + " | ".join(f"Address {n}" for n in names) + " |", "|---|" + "---|" * (len(names) + 1)]
    for kind in KINDS:
        columns = [comparison[kind]["loopback"], *comparison[kind]["address_runs"]]
        for label, cell in (
            ("right / items", lambda c: f"**{c['right']} / {c['items']} ({pct(c['share_right'])})**"),
            ("heard / items", lambda c: f"{c['heard']} / {c['items']}"),
            ("false attributions", lambda c: str(c["false_attributions"])),
            ("baseline: chance", lambda c: pct(c["baseline_chance"])),
            ("baseline: all relay at once", lambda c: pct(c["baseline_all_relay_at_once"])),
            ("control: shuffled origins", lambda c: pct(c["control_shuffled_origins"])),
            ("control: oracle", lambda c: pct(c["control_oracle"])),
            ("median lead of first over second", lambda c: "n/a" if c["median_lead_of_first_over_second_ns"] is None
             else f"{c['median_lead_of_first_over_second_ns'] / 1e6:.1f} ms"),
        ):
            lines.append(f"| {kind.capitalize()}: {label} | " + " | ".join(cell(c) for c in columns) + " |")
    for kind in KINDS:
        k = comparison[kind]
        lines.append(f"\n{kind.capitalize()}: address runs {pct(k['address_share_min'])} to {pct(k['address_share_max'])}, pooled "
                     f"{pct(k['address_share_pooled'])}; pooled minus loopback {k['difference_points_pooled']:+.1f} points "
                     f"(by run: {', '.join(f'{d:+.1f}' for d in k['difference_points_by_run'])}).")
    return "\n".join(lines) + "\n"


def run_compare(a: argparse.Namespace) -> None:
    load = lambda p: json.loads(Path(p).read_text())      # noqa: E731
    if a.out and Path(a.out).exists():
        raise SystemExit(f"{a.out} exists: name a new --out")
    check_runs([(Path(d).name, load(Path(d) / "run.json")) for d in a.runs])
    got = compare(load(a.compare), [(Path(d).name, load(Path(d) / "report.json")) for d in a.runs])
    if a.out:
        write_json(Path(a.out), got)
    print(render_table(got))


def run(a: argparse.Namespace) -> None:
    import agc_live as L        # reads the node's constants from the built agc_node at import
    if a.payments < MIN_PAYMENTS or a.blocks < MIN_BLOCKS:
        raise L.Fail(f"the measurement needs at least {MIN_PAYMENTS} payments and {MIN_BLOCKS} blocks")
    out = Path(a.out).resolve()
    out.mkdir(parents=True, exist_ok=True)
    if any((out / name).exists() for name in OUTPUTS):
        raise L.Fail(f"{out} already holds a run: name a new --out")
    tool, load = L.BIN / "examples" / "agc_hostile_peer", L.BIN / "examples" / "agc_load"
    for needed in (tool, load, L.PAY, L.MINER):
        if not needed.exists():
            raise L.Fail(f"{needed} is missing: build the bins and examples")
    addr = a.mode == "addr"
    if addr:
        if L.BIN.resolve() != AN.BIN.resolve():
            raise L.Fail(f"address mode runs the binaries of {AN.BIN}: unset AGC_NODE_BIN_DIR")
        if AN.container_labels(spy_address()["name"]) is not None:
            raise L.Fail(f"a container {spy_address()['name']} already exists: another run, or one left behind")
        net = AddrNet(AN.read_record())
        if net.n != LEAST["addr_nodes"]:
            raise L.Fail(f"the measurement is of {LEAST['addr_nodes']} containers, the network has {net.n}")
        plan = AN.plan_addresses(net.n)
        checks_before = AN.run_checks(plan)
        ram = RamWatch(a.mem_before_mb)
        mine = lambda node, count, coinbase=None: mine_addr(net, node, count, coinbase)      # noqa: E731
    else:
        net = L.A.Net()
        mine = lambda node, count, coinbase=None: L.mine(net, node, count, coinbase=coinbase)      # noqa: E731
    n = net.n
    work = Path(a.work).resolve()
    work.mkdir(parents=True)
    began = time.time()

    wallet = work / "payer.agcw"
    key = L.pay("new", "--wallet", str(wallet))
    L.say(f"funding {a.payments + SPARE_NOTES} coinbases")
    funded = mine(0, a.payments + SPARE_NOTES, (key["pk"], COINBASE_TAG))[-1]["height"]
    tip = L.agc_tip(net, 0)["height"]
    target = opening_tip(tip, funded, L.MATURITY, L.EPOCH_LEN)
    if target > tip:
        mine(0, target - tip)
    start_tip = L.require_single_tip(net, "before the stock", timeout=a.settle)

    L.say(f"proving {a.payments} payments")
    t0 = time.monotonic()
    r = subprocess.run([str(load), "build", "--wallet", str(wallet), "--node", L.grpc_of(net, 0), "--out-dir", str(work / "stock"),
                        "--payments", str(a.payments), "--half", "--threads", str(a.threads)], capture_output=True, text=True, timeout=3600)
    if r.returncode != 0:
        raise L.Fail(f"agc_load build failed: {r.stderr.strip()[-800:]}")
    build_s = time.monotonic() - t0
    index = json.loads((work / "stock" / "index.json").read_text())

    # ---- the truth, before anything is submitted --------------------------------------------------------------
    payment_origins, block_origins = assign_origins(len(index["payments"]), a.blocks, n, a.seed)
    payments = []
    for entry, origin in zip(index["payments"], payment_origins):
        file = Path(entry["file"])
        file = file if file.is_absolute() else work / "stock" / file
        payments.append({"id": hashlib.sha256(file.read_bytes()).hexdigest(), "origin": origin, "file": str(file)})
    blocks = [{"origin": o, "id": None} for o in block_origins]
    write_json(out / "truth.json", truth_doc(n, payments, blocks))

    stop = work / "stop"
    log = out / "spy_log.jsonl"
    if addr:
        spy_dir = work / "spy"
        spy_dir.mkdir()
        stop, spy_log = spy_dir / "stop", spy_dir / "spy_log.jsonl"
        argv = spy_container_argv(net, spy_dir, spy_log, stop, a.poll_ms)
        graph = {"before_the_spy": peer_graph({x["name"]: AN.ss_of(x["name"]) for x in plan}, plan, net.record["ports"]["p2p"])}
    else:
        spy_log = log
        argv = spy_argv(str(tool), net, str(log), str(stop), a.poll_ms)
    spy_out, spy_err = work / "spy.stdout", work / "spy.stderr"
    with spy_out.open("w") as so, spy_err.open("w") as se:
        spy = subprocess.Popen(argv, stdout=so, stderr=se)
        try:
            wait_connected(spy, spy_out, n, timeout=120)
            time.sleep(a.warmup)
            if addr:
                graph["with_the_spy"] = peer_graph({x["name"]: AN.ss_of(x["name"]) for x in plan}, plan, net.record["ports"]["p2p"])
                bad = graph_failures(graph["with_the_spy"])
                if bad:
                    raise L.Fail(f"the network is not the planned one with the spy at {spy_address()['v4']}: {bad}")

            def mine_one(slot: int) -> None:
                row = mine(blocks[slot]["origin"], 1)[-1]
                blocks[slot].update(id=row["hash"], height=row["height"])
                write_json(out / "truth.json", truth_doc(n, payments, blocks))
                L.require_single_tip(net, f"block {slot}", timeout=a.settle, want=row["hash"])
                time.sleep(a.block_gap)

            slot = 0
            for batch in batches(payments, PAYMENT_BATCHES):
                L.say(f"batch {slot + 1}: {len(batch)} payments")
                for p in batch:
                    got = L.pay("submit", "--payment", p["file"], "--node", L.grpc_of(net, p["origin"]))
                    if got.get("result") != "accepted":
                        raise L.Fail(f"a payment was refused by node {p['origin']}: {got}")
                    time.sleep(a.submit_gap)
                time.sleep(2 * a.poll_ms / 1000)       # the pool holds the batch while the spy polls every node at least once
                mine_one(slot)
                slot += 1
            L.say(f"mining the other {a.blocks - slot} blocks")
            while slot < a.blocks:
                mine_one(slot)
                slot += 1
            time.sleep(2 * a.poll_ms / 1000)
        finally:
            stop.touch()
            try:
                spy.wait(timeout=120)
            except subprocess.TimeoutExpired:
                spy.kill()
                spy.wait()
            if addr:
                if spy_log.exists():
                    log.write_bytes(spy_log.read_bytes())      # first: a failed removal must not lose the log
                AN.rm_container(spy_address()["name"])        # guarded: our name AND our label; a no-op once `--rm` has removed it
    if spy.returncode != 0:
        raise L.Fail(f"the spy exited {spy.returncode}: {spy_err.read_text()[-1500:]}")

    included = {}
    for p in payments:
        got = L.pay("status", "--payment", p["file"], "--node", L.grpc_of(net, 0))
        included[got["state"]] = included.get(got["state"], 0) + 1
    scored = subprocess.run([str(tool), "spy-score", "--log", str(log), "--truth", str(out / "truth.json")], capture_output=True, text=True, timeout=300)
    if scored.returncode != 0:
        raise L.Fail(f"the scorer exited {scored.returncode}: {scored.stderr[-1500:]}")
    if addr:
        write_json(out / "report.json", addr_report(json.loads(scored.stdout)))
    else:
        (out / "report.json").write_text(scored.stdout)
    revision = subprocess.run(["git", "-C", str(SCRIPTS), "rev-parse", "HEAD"], capture_output=True, text=True).stdout.strip()
    record = {
        "tree": f"uncommitted tree on {revision}", "nodes": n, "network": "localnet, one machine, loopback", "seed": a.seed,
        "payments_submitted": len(payments), "payment_states_after_the_run": included, "blocks_measured": len(blocks),
        "first_measured_height": start_tip["height"] + 1, "last_measured_height": blocks[-1]["height"], "poll_ms": a.poll_ms,
        "submit_gap_s": a.submit_gap, "block_gap_s": a.block_gap, "proving_s": round(build_s, 1), "wall_s": round(time.time() - began, 1),
        "mine_retries": None if addr else len(L.MINE_RETRIES),      # mine_addr does not retry
    }
    if addr:
        peers = {x["name"]: AN.ss_of(x["name"]) for x in plan}
        record.update({
            "network": "localnet, one machine, ten containers with distinct addresses on one Docker bridge, no netem, no monerod",
            "addresses": [{"node": x["i"], "v4": x["v4"], "range": x["v4_range"]} for x in plan], "spy_address": spy_address()["v4"],
            "peer_graph": graph, "address_checks_before": {k: v["violations"] for k, v in checks_before.items()},
            "address_checks_after": {"no_loopback": AN.check_no_loopback(peers, net.record["ports"]["p2p"]),
                                     "planned_ranges": AN.check_planned_ranges(plan, AN.actual_addresses())},
            "relay_constants_of_the_node_binary": {k: v for k, v in L.K.items() if "RELAY" in k or k == "AGC_PEER_SYNC_POLL_INTERVAL_MS"},
            "sha256": {p.name: hashlib.sha256(p.read_bytes()).hexdigest() for p in (AN.BIN / "agc_node", tool)},
            "wall_s": round(time.time() - began, 1), "peak_ram_mb_host": ram.peak_mb(), "mem_available_before_mb": ram.before,
            "mem_before_given": a.mem_before_mb is not None,
        })
    write_json(out / "run.json", record)
    if addr and any(record["address_checks_after"].values()):
        raise L.Fail(f"the address checks failed after the run (the results are written; do not read them): {record['address_checks_after']}")
    if included.get("included", 0) != len(payments):
        raise L.Fail(f"not every payment was mined: {included} (the results are written; read them as a partial run)")
    L.say(f"done: {out / 'report.json'}")


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--out")
    ap.add_argument("--mode", choices=("loopback", "addr"), default="loopback")
    ap.add_argument("--mem-before-mb", type=int, help="address mode: MemAvailable before the network was started, for the peak RAM line")
    ap.add_argument("--compare", help="22.22's loopback report.json: print the table beside --runs and measure nothing")
    ap.add_argument("--runs", nargs="+", help="with --compare: the address-mode run directories")
    ap.add_argument("--work", help="wallets and payment files (default: a new directory under TMPDIR)")
    ap.add_argument("--payments", type=int, default=120)
    ap.add_argument("--blocks", type=int, default=30)
    ap.add_argument("--seed", type=int, default=2222)
    ap.add_argument("--threads", type=int, default=3, help="prover threads of agc_load")
    ap.add_argument("--poll-ms", type=int, default=3000)
    ap.add_argument("--submit-gap", type=float, default=0.3)
    ap.add_argument("--block-gap", type=float, default=1.0)
    ap.add_argument("--warmup", type=float, default=5.0)
    ap.add_argument("--settle", type=float, default=120.0)
    a = ap.parse_args()
    if a.compare or a.runs:
        if not (a.compare and a.runs):
            ap.error("--compare and --runs go together")
        run_compare(a)
        return 0
    if not a.out:
        ap.error("--out is required")
    if not a.work:
        import tempfile
        a.work = str(Path(tempfile.mkdtemp(prefix="spy-22-25-" if a.mode == "addr" else "spy-22-22-")) / "work")
    run(a)
    return 0


if __name__ == "__main__":
    sys.exit(main())
