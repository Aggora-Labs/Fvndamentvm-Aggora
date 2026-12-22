#!/usr/bin/env python3
"""Story 19.21 (D-834, D-905 question 4, D-919 item 8): the RELEASE CHECK of the procedure for a change in Monero or P2Pool, and the reader of its role table.
`[CANDIDATE]`; nothing here clears I-9.

  testnet/scripts/monero_release_check.py slots [--require-names]
  testnet/scripts/monero_release_check.py run --network stagenet|testnet --monerod PATH --monerod-sha256 HEX --hash-source TEXT --address ADDRESS [--out FILE] [--work DIR]

`slots` lists every role slot of docs/operations/monero-p2pool-change-procedure.md that still reads `<named by the founder>`; with --require-names it exits 1 while any is open (the hold
carried by DW-1070 and, if the room agrees, by Stories 1.12 and 6.1: Open Question 1 of Story 19.21).

`run` is AGC's merge-mining verification run against a real Monero testnet or stagenet block TEMPLATE. ON THE SERVER ONLY (a daemon sync and a RandomX solve are not for
the working machine; `CARGO_BUILD_JOBS=4`, `free -g` first, nothing else running). Steps, each recorded in the JSON it writes:
  1. refuse unless the monerod binary's sha256 is --monerod-sha256 (a human compared that hash with Monero's signed list, and --hash-source says where; a download is never
     trusted), BEFORE any daemon starts; an unreadable or non-executable binary is its own NOT RUN, not a hash mismatch;
  2. refuse (NOT RUN) if the daemon's RPC or p2p port is already in use; start the daemon (--stagenet or --testnet, --prune-blockchain, its data directory under
     $AGC_TESTNET_CACHE so only the first run pays for the sync) and wait until it is synchronised, on the network that was asked for, at or above its target height (and with
     a peer if no peer is ahead), recording the time and the disk;
  3. ask it for a block template for --address (any address of that network: nothing is paid) and for the last real blocks and the blocks at its latest fork height;
  4. COPY the committed Story 19.12 fixture directory to a scratch directory (the committed one is never written; its digest is compared before and after);
  5. build the P2Pool driver from the pin and run the Story 19.12 generator on the scratch copy with the template (an in-process TestNet node, P2Pool's own tag and aux proof,
     the Story 19.11 solver at TestNet's floor, the node's own accept);
  6. read the generator's own accept and manifest;
  7. the negative controls (two damaged aux proofs the node must refuse, the nonce with one bit flipped that must miss the target) are made INSIDE that generator run;
  8. the real blocks are decoded by the `monero` crate's block decoder inside the same run (NOT by AGC's own coinbase output decoder, which is private to the node crate: DW-2331);
  9. write monero-release-check.json and print one verdict line: GREEN, RED, or NOT RUN. A run that did not reach step 6 is never a green: a wrong hash or an unsynchronised daemon is RED, any other early stop NOT RUN; any exception after
     the hash check is recorded as `stopped_because` and the run still writes its record.
The negative controls are judged by the REASON of their refusal: a control counts as refused only when the node's refusal names the aux-proof check.
What it shows and what it does not is section 9 of the document. No Monero block is mined or submitted.

Exit codes: 0 GREEN, 1 RED (or an open slot under --require-names), 3 NOT RUN, 2 a usage error. The numbers this file owns live in dicts (the liveness guard reads integer
literals as the node's)."""
from __future__ import annotations

import argparse
import datetime
import hashlib
import json
import os
import re
import shutil
import signal
import socket
import subprocess
import sys
import time
import urllib.request
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parent.parent
DOC = REPO / "docs" / "operations" / "monero-p2pool-change-procedure.md"
HELPERS_RS = REPO / "node/base_layer/core/src/proof_of_work/monero_rx/helpers.rs"
FIXTURE_DIR = REPO / "node/base_layer/core/tests/data/story_19_12"
PINS = REPO / "toolchain" / "pins.env"
DRIVER_BUILD = REPO / "testnet/tools/p2pool_mm_driver/build.sh"
RESULTS = REPO / "testnet/results/story-19-21"
OPEN_SLOT = "<named by the founder>"

# The numbers this file owns (harness choices, never the node's).
VERDICT_EXIT = {"GREEN": 0, "RED": 1, "NOT RUN": 3}
LIMITS = {
    "sync_poll_s": 30,
    "sync_timeout_s": 12 * 3600,
    "rpc_timeout_s": 120,
    "daemon_up_timeout_s": 180,
    "real_blocks": 8,                  # the last N blocks of the daemon whose blobs the monero crate's decoder reads
    "negative_controls": 2,            # the damaged aux proofs the generator must have refused (Story 19.12 generator, AGC_FLOOR_NEGATIVE_CONTROLS)
    "generator_timeout_s": 4 * 3600,   # the solve is a random draw: 60,000 hashes expected, a loaded machine took 25 minutes once (make_floor_fixture.sh)
    "solver_threads": 6,
}
PORTS = {"base": 29400}                # monerod p2p = base, rpc = base + 1: not 29300 (make_floor_fixture.sh) nor 28100 (up.sh)
DEFAULT_ENV = {"CARGO_BUILD_JOBS": "4"}
# What the node's own refusal of a damaged aux proof reads (node/base_layer/core/src/proof_of_work/monero_rx/helpers.rs `check_aux_chains`: every refusal there begins
# "Aux chain merkle proof rejected"). Compared case-insensitively. A control refused with any other text proves nothing about the aux-proof check. NOT error.rs's
# InvalidMerkleRoot ("did not contain a valid merkle root"): that is the COINBASE merkle-root check, which runs only after `check_aux_chains` returned Ok, so a damaged aux
# proof refused with it would mean the aux check let the damage through.
AUX_PROOF_REFUSALS = {"phrases": ("aux chain merkle proof rejected",)}
# The files the generator writes into its output directory: deleted from the scratch copy before the run, so a stale committed one can never feed the record.
GENERATOR_OUTPUTS = ("manifest.json", "floor_block.bin", "monero_template.json", "p2pool_driver_output.txt", "SHA256SUMS")


# ---------------------------------------------------------------- the document: pure readers


def leading_varint(blob_hex: str) -> int:
    """The first varint of a hex block blob: a Monero block header's major_version (one byte while it is below 128)."""
    value, shift = 0, 0
    for i in range(0, min(len(blob_hex), 20), 2):
        byte = int(blob_hex[i:i + 2], 16)
        value |= (byte & 0x7F) << shift
        if byte < 0x80:
            return value
        shift += 7
    raise ValueError(f"no complete varint at the start of the blob {blob_hex[:20]!r}")


def die(message: str, code: int = 2) -> None:
    print(message, file=sys.stderr)
    raise SystemExit(code)


def split_row(line: str) -> list[str]:
    return [c.strip() for c in line.strip().strip("|").split("|")]


def doc_tables(text: str) -> list[dict]:
    """Every markdown table of the document: {'section': int|None, 'header': [..], 'rows': [[..]]}; the section is the number of the `## N.` heading above it."""
    out, section, i, lines = [], None, 0, text.splitlines()
    while i < len(lines):
        m = re.match(r"^## (\d+)\.", lines[i])
        if m:
            section = int(m.group(1))
        if lines[i].startswith("|") and i + 1 < len(lines) and re.match(r"^\|[\s:|-]+\|\s*$", lines[i + 1]):
            header, rows, j = split_row(lines[i]), [], i + 2
            while j < len(lines) and lines[j].startswith("|"):
                rows.append(split_row(lines[j]))
                j += 1
            out.append({"section": section, "header": header, "rows": rows})
            i = j
            continue
        i += 1
    return out


def table_of(text: str, section: int) -> dict:
    found = [t for t in doc_tables(text) if t["section"] == section]
    if not found:
        die(f"the document has no table in section {section}")
    return found[0]


def roles(text: str) -> dict[str, dict]:
    """{role: {'holder': cell, 'deputy': cell}} from the table of section 2."""
    t = table_of(text, 2)
    for r in t["rows"]:
        if len(r) < len(t["header"]):
            die(f"the role table of section 2 has a row with {len(r)} cells, the header has {len(t['header'])}: row {r[0] if r else '(empty)'!r}")
    return {r[0]: {"holder": r[2], "deputy": r[3]} for r in t["rows"]}


def open_slots(text: str) -> list[tuple[str, str]]:
    """(role, 'holder'|'deputy') for every cell of the role table that is exactly `<named by the founder>` or empty, and the deputy of a role whose deputy is
    the holder (section 2: no role is held by one person alone, so a deputy who is the holder is no deputy)."""
    out = []
    for role, cells in roles(text).items():
        for col in ("holder", "deputy"):
            if cells[col] == OPEN_SLOT or not cells[col].strip():
                out.append((role, col))
        h, d = cells["holder"].strip(), cells["deputy"].strip()
        if h and h != OPEN_SLOT and h.casefold() == d.casefold():
            out.append((role, "deputy"))
    return out


def path_rows(text: str) -> list[dict]:
    """The rows of section 6's table, by column name."""
    t = table_of(text, 6)
    return [dict(zip(t["header"], r)) for r in t["rows"] if len(r) == len(t["header"])]


def lead_rows(text: str) -> list[dict]:
    """The rows of section 4's table: fork, release date, fork date and the days the document states."""
    t = table_of(text, 4)
    out = []
    for r in t["rows"]:
        d = dict(zip(t["header"], r))
        out.append({"fork": d["fork"], "release_date": d["release date"], "fork_date": d["fork date"], "stated_days": int(d["days"]),
                    "days": (datetime.date.fromisoformat(d["fork date"]) - datetime.date.fromisoformat(d["release date"])).days, "source": d["source"]})
    return out


def shortest_lead(rows: list[dict]) -> int:
    return min(r["days"] for r in rows)


# ---------------------------------------------------------------- the judge: pure


def _number(x):
    """An int or float that is not a bool, else None."""
    return x if isinstance(x, (int, float)) and not isinstance(x, bool) else None


def judge(run: dict) -> tuple[str, list[str]]:
    """(verdict, reasons) of one run's record. GREEN only when every check of section 9 holds; a run that stopped before the generator is NOT RUN."""
    red: list[str] = []
    if run.get("not_run"):
        return "NOT RUN", [run.get("stopped_because") or "the run did not start (no reason recorded)"]
    if run.get("binary_sha256_actual") != run.get("binary_sha256_expected"):
        return "RED", [f"the monerod binary's sha256 is {run.get('binary_sha256_actual')}, not the {run.get('binary_sha256_expected')} that was passed: refused before any daemon started"]
    if not run.get("synchronized"):
        return "RED", ["the daemon is not synchronised: a template from a daemon behind its peers is no evidence" + (f" ({run['stopped_because']})" if run.get("stopped_because") else "")]
    if run.get("reached_step", 0) < 6:
        return "NOT RUN", [f"the run stopped at step {run.get('reached_step', 0)} ({run.get('stopped_because', 'no reason recorded')}): it never reached the generator's accept"]
    if not run.get("generator_accepted"):
        red.append("the generator printed no accept: the node did not take the header (or the generator failed; read generator.log)"
                   + (f" ({run['stopped_because']})" if run.get("stopped_because") else f" (exit {run.get('generator_exit')!r})"))
    controls = run.get("negative_controls") or []
    if len(controls) < LIMITS["negative_controls"]:
        red.append(f"the negative controls are missing: {len(controls)} reported, {LIMITS['negative_controls']} needed (a green could be a check that accepts everything)")
    for c in controls:
        if not isinstance(c, dict):
            red.append(f"a negative control record is not an object: {c!r}")
            continue
        name, text = c.get("control"), c.get("refused_with")
        if c.get("accepted") is True:
            red.append(f"the negative control {name!r} was ACCEPTED by the node")
        elif c.get("accepted") is not False:
            red.append(f"the negative control {name!r} does not say whether the node accepted it")
        elif not isinstance(text, str) or not text.strip():
            red.append(f"the negative control {name!r} was not refused by name")
        elif not any(phrase in text.lower() for phrase in AUX_PROOF_REFUSALS["phrases"]):
            red.append(f"the negative control {name!r} was refused for another reason, {text!r}: that proves nothing about the aux-proof check "
                       "(if the gRPC status does not carry the node's reason text, this is the finding)")
    if not run.get("flipped_nonce_missed_target"):
        red.append("the same proof with one bit of the nonce flipped still reached the target (or was not measured)")
    missing = run.get("real_blocks_missing") or []
    if missing:
        red.append(f"the daemon served no blob for the requested real block heights {missing}: they were not decoded")
    blocks = run.get("real_blocks") or []
    if not blocks:
        red.append("no real block of the daemon was decoded")
    requested = run.get("real_blocks_requested")
    if isinstance(requested, list):
        reported = {b.get("height") for b in blocks if isinstance(b, dict)}
        unreported = sorted(h for h in requested if h not in missing and h not in reported)
        if unreported:
            red.append(f"the generator reported no decode for the served real block heights {unreported}: a subset decoded is not all of them")
    for b in blocks:
        if not isinstance(b, dict):
            red.append(f"a real block record is not an object: {b!r}")
        elif not b.get("decoded"):
            red.append(f"the monero crate's decoder refused the real block at height {b.get('height')}: {b.get('error')}")
    if not run.get("committed_fixture_unchanged", False):
        red.append("the committed fixture directory is not byte for byte as it was")
    mv, mx = run.get("network_major_version"), run.get("known_max")
    if _number(mv) is None or _number(mx) is None:
        red.append("the network's major_version or the node's known maximum was not read")
    elif mv > mx:
        red.append(f"the network's major_version {mv} is above MONERO_MAJOR_VERSION_KNOWN_MAX {mx}: read what it changes (section 10) before a release ships")
    return ("RED", red) if red else ("GREEN", [])


def record_from_generator(code, manifest) -> dict:
    """The generator's part of the record, from its exit code and its manifest (a dict, or None when none was written). Pure. A missing or mistyped field reads as
    NOT accepted, never as a TypeError: a stale or damaged manifest can only turn the run RED."""
    m = manifest if isinstance(manifest, dict) else {}
    achieved, target = _number(m.get("achieved_difficulty")), _number(m.get("target_difficulty"))
    flipped = _number(m.get("flipped_nonce_bit0_achieved_difficulty"))
    raw_controls, raw_blocks = m.get("negative_controls"), m.get("real_blocks")
    accepted = (type(code) is int and code == 0 and isinstance(manifest, dict) and achieved is not None and target is not None and achieved > 0 and achieved >= target
                and isinstance(raw_controls, list))
    return {
        "generator_exit": code,
        "generator_accepted": accepted,
        "agc_genesis_id": m.get("genesis_id") if isinstance(m.get("genesis_id"), str) else None,
        "target_difficulty": target,
        "achieved_difficulty": achieved,
        "flipped_nonce_missed_target": flipped is not None and target is not None and flipped < target,
        "negative_controls": [c for c in raw_controls if isinstance(c, dict)] if isinstance(raw_controls, list) else [],
        "real_blocks": [b for b in raw_blocks if isinstance(b, dict)] if isinstance(raw_blocks, list) else [],
        "p2pool_tag": m.get("p2pool_tag") if isinstance(m.get("p2pool_tag"), str) else None,
        "monero_transactions_in_block": _number(m.get("monero_transactions_in_block")),
    }


def sync_state(info: dict, network: str) -> tuple[str, str]:
    """('ready' | 'wait' | 'wrong_network', why) from a daemon's get_info. Ready needs: the network that was asked for, synchronised, a height at or above its target height, and
    (when the target height is 0, meaning no peer is ahead) at least one outgoing connection, so that a daemon with no peers is never taken for a synchronised one."""
    if not info:
        return "wait", "the daemon has not answered get_info yet"
    nettype = info.get("nettype")
    if nettype != network:
        return "wrong_network", f"the daemon reports nettype {nettype!r}, not {network!r}: the binary or its data directory is for another network"
    height, target = info.get("height"), info.get("target_height")
    if not info.get("synchronized") or _number(height) is None or height <= 0:
        return "wait", "the daemon is not synchronised yet"
    if _number(target) is None or height < target:
        return "wait", f"the daemon's height {height} is below its target height {target}"
    if target == 0 and not (_number(info.get("outgoing_connections_count")) or 0) >= 1:
        return "wait", "the daemon reports no peer ahead but also no outgoing connection"
    return "ready", ""


def binary_problem(binary: Path) -> str | None:
    """Why a --monerod path cannot be run, in its own words (never a hash mismatch), or None."""
    if not binary.is_file():
        return f"{binary} is not a file"
    if not os.access(binary, os.R_OK):
        return f"{binary} is not readable by this user, so its sha256 cannot be taken"
    if not os.access(binary, os.X_OK):
        return f"{binary} is not executable"
    return None


def port_in_use(port: int) -> bool:
    """True if 127.0.0.1:port cannot be bound (something listens there, or the bind is refused)."""
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as sock:
        sock.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)   # a port in TIME_WAIT after the last run is not busy; a listener still is (Linux)
        try:
            sock.bind(("127.0.0.1", port))
        except OSError:
            return True
    return False


# ---------------------------------------------------------------- the run


def sha256_file(p: Path) -> str:
    h = hashlib.sha256()
    with open(p, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def dir_digest(d: Path) -> str:
    """One digest of a directory's file names and contents."""
    h = hashlib.sha256()
    for p in sorted(x for x in d.rglob("*") if x.is_file()):
        h.update(str(p.relative_to(d)).encode() + b"\0" + sha256_file(p).encode() + b"\n")
    return h.hexdigest()


def dir_bytes(d: Path) -> int:
    """The bytes under d; a file the running daemon removed between the walk and the stat counts as 0."""
    total = 0
    for p in d.rglob("*"):
        try:
            if p.is_file():
                total += p.stat().st_size
        except FileNotFoundError:
            pass
    return total


def read_pins() -> dict[str, str]:
    out = {}
    for line in PINS.read_text().splitlines():
        m = re.match(r"^([A-Z0-9_]+)=(.*)$", line)
        if m:
            out[m.group(1)] = m.group(2).strip()
    return out


def known_max() -> int:
    m = re.search(r"pub const MONERO_MAJOR_VERSION_KNOWN_MAX: u64 = (\d+);", HELPERS_RS.read_text())
    if not m:
        raise SystemExit(f"cannot read MONERO_MAJOR_VERSION_KNOWN_MAX from {HELPERS_RS}")
    return int(m.group(1))


def guard_dir(p: Path, what: str) -> Path:
    """The path guards of make_floor_fixture.sh: never /, $HOME, the repository, inside it, or above either."""
    p, home, repo = p.resolve(), Path.home().resolve(), REPO.resolve()
    if p in (Path("/"), home, repo) or repo in p.parents:
        raise SystemExit(f"refusing {what}={p}: it is /, $HOME, the repository or inside it")
    if p in repo.parents or p in home.parents:
        raise SystemExit(f"refusing {what}={p}: it contains the repository or $HOME")
    return p


def rpc(port: int, method: str, params: dict | None = None) -> dict:
    body = json.dumps({"jsonrpc": "2.0", "id": "0", "method": method, "params": params or {}}).encode()
    req = urllib.request.Request(f"http://127.0.0.1:{port}/json_rpc", data=body, headers={"Content-Type": "application/json"})
    with urllib.request.urlopen(req, timeout=LIMITS["rpc_timeout_s"]) as r:
        return json.loads(r.read())


def other_rpc(port: int, path: str) -> dict:
    with urllib.request.urlopen(f"http://127.0.0.1:{port}/{path}", timeout=LIMITS["rpc_timeout_s"]) as r:
        return json.loads(r.read())


def stop(proc: subprocess.Popen | None) -> None:
    if proc is None or proc.poll() is not None:
        return
    try:
        os.killpg(proc.pid, signal.SIGTERM)
        try:
            proc.wait(timeout=LIMITS["daemon_up_timeout_s"])
        except subprocess.TimeoutExpired:
            os.killpg(proc.pid, signal.SIGKILL)
            proc.wait()
    except ProcessLookupError:  # it exited between poll() and killpg
        proc.wait()


def kill_group(proc: subprocess.Popen) -> None:
    """Kill a process started with start_new_session=True and everything it started (cargo, the test binary, the solver)."""
    try:
        os.killpg(proc.pid, signal.SIGKILL)
    except ProcessLookupError:
        pass
    proc.wait()


def finish(rec: dict, out: Path) -> int:
    verdict, reasons = judge(rec)
    rec["verdict"], rec["reasons"] = verdict, reasons
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(json.dumps(rec, indent=2, sort_keys=True) + "\n")
    print(f"monero_release_check: {verdict} network={rec.get('network')} monerod_sha256={rec.get('binary_sha256_actual')} "
          f"major_version={rec.get('network_major_version')} known_max={rec.get('known_max')} record={out}" + ("".join(f"\n  - {r}" for r in reasons)))
    return VERDICT_EXIT[verdict]


def cmd_run(a: argparse.Namespace) -> int:
    stamp = datetime.datetime.now(datetime.timezone.utc).strftime("%Y%m%dT%H%M%SZ")
    cache = Path(os.environ.get("AGC_TESTNET_CACHE") or Path(os.environ.get("XDG_CACHE_HOME") or Path.home() / ".cache") / "agc-testnet")
    work = guard_dir(Path(a.work) if a.work else Path.home() / "scratch-tmp" / "monero-release-check" / stamp, "work")
    datadir = guard_dir(cache / "monero-release-check" / a.network, "data dir")
    out = Path(a.out) if a.out else RESULTS / f"monero-release-check-{a.network}-{stamp}.json"
    pins = read_pins()
    binary = Path(a.monerod)
    expected = a.monerod_sha256.strip().lower()
    if not re.fullmatch(r"[0-9a-f]{64}", expected):
        die(f"--monerod-sha256 must be 64 hexadecimal characters, got {a.monerod_sha256!r}", 2)
    try:
        km = known_max()
    except SystemExit as e:  # recorded, never a run with no record: the judge reads a None known maximum as RED
        km = None
        print(e, file=sys.stderr)
    rec: dict = {"story": "19.21 (D-834): the release check [CANDIDATE]; nothing here clears I-9", "network": a.network, "started_utc": stamp, "reached_step": 0,
                 "binary_sha256_expected": expected, "binary_sha256_actual": None, "synchronized": False, "known_max": km,
                 "monerod_hash_source": a.hash_source, "p2pool_pin": f"{pins.get('P2POOL_VERSION')} {pins.get('P2POOL_COMMIT')}", "timings_s": {}}
    problem = binary_problem(binary)
    if problem:
        rec["not_run"], rec["stopped_because"] = True, problem
        return finish(rec, out)
    # 1. the binary is the one a person compared, BEFORE it runs
    rec["binary_sha256_actual"] = sha256_file(binary)
    if rec["binary_sha256_actual"] != rec["binary_sha256_expected"]:
        return finish(rec, out)
    rec["reached_step"] = 1
    p2p_port, rpc_port = PORTS["base"], PORTS["base"] + 1
    busy = [f"{name} port {port}" for name, port in (("p2p", p2p_port), ("rpc", rpc_port)) if port_in_use(port)]
    if busy:
        rec["not_run"] = True
        rec["stopped_because"] = f"{' and '.join(busy)} already in use on 127.0.0.1: another monerod or another run is on this machine; stop it, then run again"
        return finish(rec, out)
    proc = None
    try:
        version_lines = subprocess.run([str(binary), "--version"], capture_output=True, text=True, timeout=LIMITS["rpc_timeout_s"]).stdout.strip().splitlines()
        rec["monerod_version"] = version_lines[0] if version_lines else "unknown"
        work.mkdir(parents=True, exist_ok=True)
        datadir.mkdir(parents=True, exist_ok=True)
        # 2. the daemon, synchronised
        log = open(work / "monerod.log", "wb")
        proc = subprocess.Popen([str(binary), f"--{a.network}", "--prune-blockchain", "--data-dir", str(datadir), "--p2p-bind-ip", "127.0.0.1", "--p2p-bind-port", str(p2p_port),
                                 "--rpc-bind-ip", "127.0.0.1", "--rpc-bind-port", str(rpc_port), "--no-zmq", "--no-igd", "--non-interactive", "--disable-rpc-ban", "--log-level", "0"],
                                stdout=log, stderr=subprocess.STDOUT, start_new_session=True)
        began = time.time()
        info: dict = {}
        ready = False
        while time.time() - began < LIMITS["sync_timeout_s"]:
            if proc.poll() is not None:
                rec["stopped_because"] = f"monerod exited with {proc.returncode} (read {work / 'monerod.log'})"
                return finish(rec, out)
            try:
                info = rpc(rpc_port, "get_info").get("result", {})
            except Exception:
                info = {}
            state, why = sync_state(info, a.network)
            if state == "wrong_network":
                rec["not_run"], rec["stopped_because"] = True, why
                return finish(rec, out)
            if state == "ready":
                ready = True
                break
            time.sleep(LIMITS["sync_poll_s"])
        rec["timings_s"]["sync_wait"] = round(time.time() - began, 1)
        rec["daemon_data_bytes"] = dir_bytes(datadir)
        rec["synchronized"] = ready
        rec["stagenet_or_testnet_tip"] = {k: info.get(k) for k in ("height", "target_height", "top_block_hash", "nettype", "version", "synchronized", "outgoing_connections_count")}
        if not ready:
            rec["stopped_because"] = "the daemon did not synchronise on the asked network inside the time limit"
            return finish(rec, out)
        rec["reached_step"] = 2
        # 3. the template, the mempool, the real blocks
        t = rpc(rpc_port, "get_block_template", {"wallet_address": a.address, "reserve_size": 0})
        if t.get("result", {}).get("status") != "OK":
            rec["stopped_because"] = f"get_block_template answered {json.dumps(t)[:300]}"
            rec["not_run"] = True
            return finish(rec, out)
        pool = other_rpc(rpc_port, "get_transaction_pool_hashes")
        blob = t["result"]["blocktemplate_blob"]
        rec["network_major_version"] = leading_varint(blob)       # the template header's first varint
        rec["seed_hash"] = t["result"].get("seed_hash")
        rec["template_height"] = t["result"].get("height")
        rec["reached_step"] = 3
        hf = rpc(rpc_port, "hard_fork_info").get("result", {})
        rec["hard_fork_info"] = {k: hf.get(k) for k in ("version", "earliest_height", "enabled", "state")}
        tip = int(info["height"])
        heights = {tip - 1 - i for i in range(LIMITS["real_blocks"]) if tip - 1 - i > 0}
        if isinstance(hf.get("earliest_height"), int) and hf["earliest_height"] > 0:
            heights |= {h for h in (hf["earliest_height"] - 1, hf["earliest_height"], hf["earliest_height"] + 1) if 0 < h < tip}
        blocks, missing = [], []
        for h in sorted(heights):
            b = rpc(rpc_port, "get_block", {"height": h}).get("result", {})
            if b.get("blob"):
                blocks.append({"height": h, "blob": b["blob"]})
            else:
                missing.append(h)
        rec["real_blocks_requested"], rec["real_blocks_missing"] = sorted(heights), missing
        (work / "real_blocks.json").write_text(json.dumps(blocks))
        (work / "template.json").write_text(json.dumps({"note": "the real monerod template (Story 19.21)", "monerod": rec["monerod_version"], "template": t, "mempool": {"tx_hashes": pool.get("tx_hashes", [])}}))
        rec["mempool_transactions"] = len(pool.get("tx_hashes", []))
        stop(proc)
        proc = None
        # 4. the committed fixture is COPIED; its digest is taken before and after. What the generator writes is deleted from the copy, so a stale committed manifest can never
        #    feed the record if the generator writes none.
        before = dir_digest(FIXTURE_DIR)
        scratch = work / "fixture"
        if scratch.exists():
            shutil.rmtree(scratch)
        shutil.copytree(FIXTURE_DIR, scratch)
        for name in GENERATOR_OUTPUTS:
            (scratch / name).unlink(missing_ok=True)
        rec["reached_step"] = 4
        # 5. the driver (built from the pin) and the generator
        # a time limit (a hung fetch or compiler raises TimeoutExpired, recorded below as NOT RUN) and the server's job limit
        b = subprocess.run(["bash", str(DRIVER_BUILD)], capture_output=True, text=True, timeout=LIMITS["generator_timeout_s"],
                           env={**os.environ, **{k: v for k, v in DEFAULT_ENV.items() if k not in os.environ}})
        (work / "driver_build.log").write_text(b.stdout + "\n" + b.stderr)
        driver = next((ln.strip() for ln in reversed(b.stdout.splitlines()) if ln.strip()), "")
        driver = str(Path(driver).resolve()) if driver else ""   # the generator runs in REPO/node: a relative path would not resolve there
        if b.returncode != 0 or not driver or not os.access(driver, os.X_OK):
            rec["stopped_because"] = f"the P2Pool driver did not build (read {work / 'driver_build.log'})"
            rec["not_run"] = True
            return finish(rec, out)
        rec["reached_step"] = 5
        env = {**os.environ, **{k: v for k, v in DEFAULT_ENV.items() if k not in os.environ}, "AGC_FLOOR_TEMPLATE": str(work / "template.json"), "AGC_FLOOR_DRIVER": driver,
               "AGC_FLOOR_OUT": str(scratch), "AGC_FLOOR_THREADS": str(a.threads), "AGC_FLOOR_MIN_TXS": "0", "AGC_FLOOR_NEGATIVE_CONTROLS": "1",
               "AGC_FLOOR_REAL_BLOCKS": str(work / "real_blocks.json"),
               "AGC_FLOOR_COMMAND": f"testnet/scripts/monero_release_check.py run --network {a.network} (monerod sha256 {rec['binary_sha256_actual']}; P2Pool {rec['p2pool_pin']})"}
        began = time.time()
        code = None
        with open(work / "generator.log", "wb") as glog:
            # its own session: on a timeout (or any error) the WHOLE group is killed, so no orphaned solver keeps running
            g = subprocess.Popen(["cargo", "test", "--release", "--locked", "--no-default-features", "-p", "agc_node", "--lib", "write_the_story_19_12_floor_fixture", "--", "--ignored",
                                  "--nocapture", "--test-threads=1"], cwd=REPO / "node", env=env, stdout=glog, stderr=subprocess.STDOUT, start_new_session=True)
            try:
                code = g.wait(timeout=LIMITS["generator_timeout_s"])
            except subprocess.TimeoutExpired:
                kill_group(g)
                rec["generator_timed_out"] = True
                rec["stopped_because"] = f"the generator did not finish inside {LIMITS['generator_timeout_s']} s and its process group was killed"
            except BaseException:
                kill_group(g)
                raise
        rec["timings_s"]["generator"] = round(time.time() - began, 1)
        rec["reached_step"] = 6
        # 6. the generator's own accept, read from the manifest of the SCRATCH copy (the generator's outputs were deleted from it before the run)
        manifest = None
        manifest_path = scratch / "manifest.json"
        if manifest_path.is_file():
            try:
                manifest = json.loads(manifest_path.read_text())
            except ValueError as e:
                rec["manifest_error"] = repr(e)
        rec.update(record_from_generator(code, manifest))
        rec["committed_fixture_unchanged"] = dir_digest(FIXTURE_DIR) == before
        git = subprocess.run(["git", "status", "--short", "--", str(FIXTURE_DIR.relative_to(REPO))], cwd=REPO, capture_output=True, text=True)
        rec["git_status_of_the_committed_fixture"] = git.stdout.strip()
        return finish(rec, out)
    except Exception as e:  # RPC HTTPError/URLError/timeout, bad JSON, OSError: the run still ends with a record
        rec["stopped_because"] = repr(e)
        if rec["reached_step"] < 6:
            rec["not_run"] = True
        return finish(rec, out)
    finally:
        stop(proc)


def cmd_slots(a: argparse.Namespace) -> int:
    text = Path(a.doc).read_text()
    open_ = open_slots(text)
    print(f"open slots: {len(open_)} (a slot reads exactly {OPEN_SLOT})")
    for role, col in open_:
        print(f"  - {role}: {col}")
    if a.require_names and open_:
        print("the procedure is NOT staffed: DW-1070 stays ADDRESSED, slots open (the founder names the holders, his list item 5)", file=sys.stderr)
        return 1
    if not open_:
        print("every slot is named")
    return 0


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    sub = ap.add_subparsers(dest="cmd", required=True)
    s = sub.add_parser("slots", help="list the open role slots of the procedure")
    s.add_argument("--require-names", action="store_true", help="exit 1 while any slot is open")
    s.add_argument("--doc", default=str(DOC))
    r = sub.add_parser("run", help="the release check (on the server only)")
    r.add_argument("--network", required=True, choices=["stagenet", "testnet"])
    r.add_argument("--monerod", required=True, help="the monerod binary to run")
    r.add_argument("--monerod-sha256", required=True, help="its sha256, compared by a person with Monero's signed hash list")
    r.add_argument("--hash-source", required=True, help="where that hash came from, e.g. the signed hash list and its URL (written into the record)")
    r.add_argument("--address", required=True, help="a Monero address of the chosen network (nothing is paid to it)")
    r.add_argument("--out")
    r.add_argument("--work")
    r.add_argument("--threads", type=int, default=LIMITS["solver_threads"])
    a = ap.parse_args(argv)
    if a.cmd == "run" and a.threads < 1:
        ap.error(f"--threads must be at least 1, not {a.threads}: the generator would fail only after the daemon's sync")
    return cmd_slots(a) if a.cmd == "slots" else cmd_run(a)


if __name__ == "__main__":
    sys.exit(main())
