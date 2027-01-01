#!/usr/bin/env python3
"""Story 23.7 (D-844): every authority item, signed HYBRID, on the ten-process LocalNet. Run it through `authority_hybrid_e2e.sh` (the
`authority-hybrid` leg of agc_live.py, which ends it on the liveness checks).

Six items: an award, a cancellation, a Foundation payment, a term seal, a city re-key and a founder checkpoint. Each is signed with LocalNet's PUBLISHED,
worthless hybrid keys by the real tools (`agc_sign`, `agc_checkpoint`; `agc_pay` builds an award's terms). For each item, in this order:

  1. a copy with a FORGED Ed25519 half and a copy with a FORGED SLH-DSA half (for a re-key: of each of its two signatures) are offered to EVERY node;
     every node must refuse every copy for the signature. They go FIRST: a copy of a pending or applied item may be refused by a lookup (DW-1571),
     which proves nothing about the signature.
  2. the genuine item is offered to a node that does not mine, offered again to every other node (the relay has brought it, or the node takes it), mined,
     and every node must be on one tip, hold a block with the item's exact bytes and read the state it changed. A founder checkpoint is carried by no block:
     every node must answer ACCEPTED, then ALREADY_HELD.
  3. the same forged copies are offered to EVERY node again, now that the genuine item is applied (or held): every node must refuse every one, and its
     reason is recorded, whichever check it is.

AGREEMENT and ARITHMETIC only: loopback proves agreement, not propagation. `[CANDIDATE]`; the keys are published; nothing here is external review (I-9).
"""
from __future__ import annotations

import hashlib
import json
import secrets
import shutil
import subprocess
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import agc_attack  # noqa: E402  (the checkpoint tool's calls)
import agcnet as A  # noqa: E402

Fail = A.Fail
say = A.say
LIVE = None                 # the agc_live module that RUNS the leg (`__main__` when run as a script): set by `run`, so `mine` and the liveness checks share one state

SIG = 7_920                 # a hybrid signature: Ed25519 (64) then SLH-DSA-SHA2-128s (7,856), `mechanisms.md` section 1.5
ED = 64
AWARD_CITY, RATE_CITY, REKEY_CITY = 7, 11, 9
CHECKPOINT_SEED = b"AGC-LOCALNET-WORTHLESS-CKP-KEY-1"     # published, worthless (localnet_checkpoint_signer.rs)
CHECKPOINT_SLH_LABEL = b"AGC/v1/localnet-founder-slh"
ITEM_WAIT_S = 2.0           # for the relay to carry a pending item to the other nodes


# --------------------------------------------------------------------------------------------------------------
# keys, forgeries, tools
# --------------------------------------------------------------------------------------------------------------
def key_file(path: Path, ed_seed: bytes, slh_material: bytes) -> str:
    path.write_text(ed_seed.hex() + slh_material.hex() + "\n")
    path.chmod(0o600)
    return str(path)


def city_key_file(path: Path, city: int) -> str:
    """LocalNet's published city key (`authority_sig::localnet_city_secret`)."""
    c = city.to_bytes(4, "little")
    return key_file(path, hashlib.sha256(b"AGC/v1/localnet-city-key" + c).digest(), hashlib.sha512(b"AGC/v1/localnet-city-slh" + c).digest()[:48])


def forged(wire_hex: str, signature_at: int, half: str) -> str:
    """The item with one bit flipped inside ONE half of the signature that starts at `signature_at`; every other byte is the genuine item's."""
    b = bytearray(bytes.fromhex(wire_hex))
    if not 0 <= signature_at <= len(b) - SIG:
        raise Fail(f"no signature of {SIG} B at offset {signature_at} of a {len(b)} B item")
    b[signature_at + (40 if half == "ed25519" else ED + 1_000)] ^= 0x01
    return b.hex()


def trailing_signature(wire_hex: str, before: str = "") -> int:
    """The offset of the item's last signature, which ends the wire; `before` (hex) is what the format puts right in front of it, checked."""
    b = bytes.fromhex(wire_hex)
    at = len(b) - SIG
    pre = bytes.fromhex(before)
    if at < len(pre) or b[at - len(pre):at] != pre:
        raise Fail(f"the wire is not laid out as the leg expects: {b[max(0, at - 8):at].hex()} stands before the last signature, not {before}")
    return at


def tool(name: str) -> str:
    p = LIVE.BIN / name
    if not p.exists():
        raise Fail(f"{p} is missing: build with `cargo build --release -p agc_node --bins --examples --features localnet-foundation-signer,localnet-checkpoint-signer`")
    return str(p)


def sign(*args: str) -> str:
    # No terminal on standard input: agc_sign shows what it signs and does not wait for a typed answer.
    r = subprocess.run([tool("agc_sign"), *args], stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=600)
    if r.returncode != 0:
        raise Fail(f"agc_sign {args[0]} failed: {r.stderr.strip()[-600:]}")
    return r.stdout.strip()


def offer(net: A.Net, i: int, wire_hex: str, kind: str, work: Path) -> dict:
    """Offer an item to node `i` with `agc_sign submit`: the node's own answer."""
    f = work / f"offer-{kind}.hex"
    f.write_text(wire_hex + "\n")
    r = subprocess.run([tool("agc_sign"), "submit", "--grpc", LIVE.grpc_of(net, i), "--kind", kind, f"@{f}"], capture_output=True, text=True, timeout=120)
    return {"accepted": r.returncode == 0, "reply": (r.stdout if r.returncode == 0 else r.stderr).strip()[-400:]}


# --------------------------------------------------------------------------------------------------------------
# the steps every block-carried item takes
# --------------------------------------------------------------------------------------------------------------
def refuse_forgeries(net: A.Net, kind: str, variants: dict[str, tuple[str, str]], work: Path) -> dict:
    """`variants`: name -> (wire, the words the refusal must contain). Every node, every variant."""
    out: dict = {}
    for name, (wire, words) in variants.items():
        out[name] = {}
        for i in range(net.n):
            r = offer(net, i, wire, kind, work)
            out[name][str(i)] = r["reply"]
            if r["accepted"]:
                raise Fail(f"STOP RULE: node {i} ACCEPTED a {kind} with {name}: {r['reply']}")
            if "InvalidArgument" not in r["reply"] or words not in r["reply"]:
                raise Fail(f"node {i} refused a {kind} with {name}, but not for the signature (expected {words!r}): {r['reply']}")
        say(f"  {kind} with {name}: refused by all {net.n} nodes: {out[name]['0'][:150]}")
    return out


def refuse_after(net: A.Net, kind: str, variants: dict[str, tuple[str, str]], work: Path) -> dict:
    """The forged copies again, AFTER the genuine item: refused by every node, whatever check refuses first (the reply is recorded)."""
    out: dict = {}
    for name, (wire, _) in variants.items():
        out[name] = {}
        for i in range(net.n):
            r = offer(net, i, wire, kind, work)
            out[name][str(i)] = r["reply"]
            if r["accepted"]:
                raise Fail(f"STOP RULE: node {i} ACCEPTED a {kind} with {name} after the genuine one: {r['reply']}")
            if "InvalidArgument" not in r["reply"] and "AlreadyExists" not in r["reply"] and "FailedPrecondition" not in r["reply"]:
                raise Fail(f"node {i} gave no verdict on a {kind} with {name} after the genuine one: {r['reply']}")
        say(f"  {kind} with {name}, after the genuine one: refused by all {net.n} nodes: {out[name]['0'][-160:]}")
    return out


def land(a, net: A.Net, kind: str, wire_hex: str, work: Path, what: str) -> dict:
    """The genuine item: offered to a node that does not mine, offered to every other node, mined; one tip and the exact bytes on every node."""
    first = offer(net, a.submitter, wire_hex, kind, work)
    if not first["accepted"]:
        raise Fail(f"STOP RULE: node {a.submitter} refused the genuine {what}: {first['reply']}")
    time.sleep(ITEM_WAIT_S)
    verdicts = {str(a.submitter): "accepted: " + first["reply"]}
    for i in range(net.n):
        if i == a.submitter:
            continue
        r = offer(net, i, wire_hex, kind, work)
        if r["accepted"]:
            verdicts[str(i)] = "accepted: " + r["reply"]
        elif "ItemPending" in r["reply"]:     # the one reply of a node the relay reached; any other refusal stops the run
            verdicts[str(i)] = "holds it already (relayed): " + r["reply"]
        else:
            raise Fail(f"STOP RULE: node {i} refused the genuine {what}: {r['reply']}")
    block = LIVE.mine(net, a.miner, 1)[-1]
    tip = LIVE.require_single_tip(net, f"after the block with the {what}", timeout=120, want=block["hash"])
    holders = {i: LIVE.kept_blocks_hold(net, i, wire_hex) for i in range(net.n)}
    without = sorted(i for i, hs in holders.items() if not hs)
    if without:
        raise Fail(f"the {what}: nodes {without} hold no kept block with the item's exact bytes (mined at height {block['height']})")
    LIVE.require_healthy(net)
    say(f"  genuine {what}: in block {tip['height']}, one tip and the exact {len(wire_hex) // 2} B on all {net.n} nodes")
    return {"wire_bytes": len(wire_hex) // 2, "height": tip["height"], "block": tip["hash"], "submit_verdicts": verdicts,
            "kept_block_files": {str(i): hs for i, hs in holders.items()}}


def same_on_all(net: A.Net, what: str, read) -> dict:
    """`read(i)` on every node, all equal."""
    got = {i: read(i) for i in range(net.n)}
    if len({json.dumps(v, sort_keys=True) for v in got.values()}) != 1:
        raise Fail(f"{what}: the nodes read different states: {got}")
    return {"every_node": got[0], "nodes": net.n}


def award_table(net: A.Net, what: str) -> dict:
    """Every node's award table at the common tip: the same counts and the same digest."""
    tip = LIVE.require_single_tip(net, what, timeout=60)
    t = LIVE.require_awards_agree(LIVE.awards_on_all(net), tip["height"], what)
    return {k: t[k] for k in ("live", "settled", "tombstones", "releases_made", "digest", "tip_height")}


def tip_epoch(net: A.Net) -> int:
    return int(LIVE.pay("rekey-state", str(REKEY_CITY), "--node", LIVE.grpc_of(net, 0))["tip_epoch"])


# --------------------------------------------------------------------------------------------------------------
# the six items
# --------------------------------------------------------------------------------------------------------------
def run_award_and_cancel(a, net: A.Net, work: Path, res: dict) -> None:
    key = city_key_file(work / "city.key", AWARD_CITY)
    terms = work / "award.json"
    LIVE.pay("award", "--city", str(AWARD_CITY), "--total", str(LIVE.COIN), "--expiry-epoch", str(tip_epoch(net) + 6), "--out", str(terms))
    t = json.loads(terms.read_text())
    wire = sign("award", "--network", "localnet", "--terms", str(terms), "--key-file", key)
    at = trailing_signature(wire)
    say("award (a city's key)")
    before = award_table(net, "before the award")
    variants = {
        "a forged Ed25519 half": (forged(wire, at, "ed25519"), "does not verify under the city's own key"),
        "a forged SLH-DSA half": (forged(wire, at, "slh-dsa"), "does not verify under the city's own key")}
    step = {"forged": refuse_forgeries(net, "award", variants, work)}
    step["genuine"] = land(a, net, "award", wire, work, "award")
    step["forged_after"] = refuse_after(net, "award", variants, work)
    step["state"] = award_table(net, "after the award")
    if step["state"]["live"] != before["live"] + 1:
        raise Fail(f"the award's block did not register one live award: {before} -> {step['state']}")
    res["award"] = step

    say("cancellation (the same city's key)")
    wire = sign("cancel", "--network", "localnet", "--code", t["code"], "--city", str(AWARD_CITY), "--c", t["commitment"], "--key-file", key)
    at = trailing_signature(wire)
    before = step["state"]
    variants = {
        "a forged Ed25519 half": (forged(wire, at, "ed25519"), "does not verify under the city's own key"),
        "a forged SLH-DSA half": (forged(wire, at, "slh-dsa"), "does not verify under the city's own key")}
    step = {"forged": refuse_forgeries(net, "cancel", variants, work)}
    step["genuine"] = land(a, net, "cancel", wire, work, "cancellation")
    step["forged_after"] = refuse_after(net, "cancel", variants, work)
    step["state"] = award_table(net, "after the cancellation")
    if step["state"]["live"] != before["live"] - 1 or step["state"]["digest"] == before["digest"]:
        raise Fail(f"the cancellation's block did not close the award: {before} -> {step['state']}")
    res["cancellation"] = step


def run_foundation_payment(a, net: A.Net, work: Path, fkey: str, res: dict) -> None:
    say("Foundation payment (the Foundation's key)")
    tip = LIVE.require_single_tip(net, "before the payment", timeout=60)
    f0 = LIVE.require_foundation_agreement(net, tip["height"])
    seq = int(f0["paid"])
    wire = sign("foundation-pay", "--network", "localnet", "--key-file", fkey, "--seq", str(seq), "--amount", str(10 * LIVE.COIN), "--to-pk", "00" * 31 + "01",
                "--purpose", "Story 23.7 ten-process leg", "--expiry-height", str(tip["height"] + 1_000))
    at = trailing_signature(wire, before="0100" + "00000000")     # one signature, signer index 0
    words = "does not verify under that signer's key"
    variants = {
        "a forged Ed25519 half": (forged(wire, at, "ed25519"), words),
        "a forged SLH-DSA half": (forged(wire, at, "slh-dsa"), words)}
    step = {"forged": refuse_forgeries(net, "foundation-payment", variants, work)}
    step["genuine"] = land(a, net, "foundation-payment", wire, work, "Foundation payment")
    step["forged_after"] = refuse_after(net, "foundation-payment", variants, work)
    f1 = LIVE.require_foundation_agreement(net, step["genuine"]["height"])
    if int(f1["paid"]) != seq + 1:
        raise Fail(f"the Foundation's paid counter is {f1['paid']}, expected {seq + 1}")
    step["state"] = {"paid": f1["paid"], "balance": f1["balance"], "foundation_digest_on_every_node": f1["digest"]}
    res["foundation_payment"] = step


def run_term_seal(a, net: A.Net, work: Path, fkey: str, res: dict) -> None:
    say("term seal (the Foundation's key)")
    entries = work / "decision.csv"
    entries.write_text(f"rate,{RATE_CITY},{LIVE.COIN}\n")       # a city's rate LOWERED to 1 AGC a year: under the ceiling, and unlike its genesis rate
    out = work / "decision"
    sign("term-seal", "--network", "localnet", "--key-file", fkey, "--boundary", str(LIVE.K["DECISION_TERM_EPOCHS"]), "--revision", "1", "--entries", str(entries), "--out-dir", str(out))
    wire = (out / "seal.hex").read_text().strip()
    at = trailing_signature(wire, before="0100" + "00000000")
    words = "the seal's signatures"
    variants = {
        "a forged Ed25519 half": (forged(wire, at, "ed25519"), words),
        "a forged SLH-DSA half": (forged(wire, at, "slh-dsa"), words)}
    step = {"forged": refuse_forgeries(net, "term-seal", variants, work)}
    step["genuine"] = land(a, net, "term-seal", wire, work, "term seal")
    step["forged_after"] = refuse_after(net, "term-seal", variants, work)

    def read(i: int) -> dict:
        r = LIVE.pay("term", "--node", LIVE.grpc_of(net, i))
        return {"has_seal": r["has_seal"], "seal": r["seal"]}

    step["state"] = same_on_all(net, "the sealed decision", read)
    if step["state"]["every_node"]["has_seal"] is not True or step["state"]["every_node"]["seal"]["revision"] != 1:
        raise Fail(f"the seal is not on the chain: {step['state']}")
    res["term_seal"] = step


def run_rekey(a, net: A.Net, work: Path, fkey: str, res: dict) -> None:
    say("city re-key (the Foundation's key and the founder's)")
    founder = key_file(work / "founder.key", CHECKPOINT_SEED, hashlib.sha512(CHECKPOINT_SLH_LABEL).digest()[:48])
    new = key_file(work / "new-city.key", secrets.token_bytes(32), secrets.token_bytes(48))
    new_public = sign("city-key-public", "--network", "localnet", "--key-file", new).split()[0]
    batch = work / "rekey.hex"
    sign("rekey-make", "--network", "localnet", "--city", str(REKEY_CITY), "--new-key", new_public, "--revision", "1",
         "--not-after-epoch", str(tip_epoch(net) + 1), "--reason-code", "1", "--reason", "Story 23.7 ten-process leg", "--out", str(batch))
    shutil.copy(batch, work / "rekey-a.hex")
    shutil.copy(batch, work / "rekey-b.hex")
    sign("rekey-sign-foundation", "--network", "localnet", "--batch", str(work / "rekey-a.hex"), "--key-file", fkey)
    sign("rekey-sign-founder", "--network", "localnet", "--batch", str(work / "rekey-b.hex"), "--key-file", founder)
    sign("rekey-combine", str(work / "rekey-a.hex"), str(work / "rekey-b.hex"), "--out", str(work / "rekey-combined.hex"))
    wire = (work / "rekey-combined.hex").read_text().strip()
    # ... f u8 (1) ‖ index u32 ‖ the Foundation's signature ‖ k u8 (1) ‖ index u32 ‖ the founder's signature
    founder_at = trailing_signature(wire, before="01" + "00000000")
    foundation_at = founder_at - 5 - SIG
    if bytes.fromhex(wire)[foundation_at - 5:foundation_at] != bytes.fromhex("01" + "00000000"):
        raise Fail("the re-key wire is not laid out as the leg expects before its Foundation signature")
    variants = {
        "a forged Ed25519 half of the Foundation's signature": (forged(wire, foundation_at, "ed25519"), "re-key's Foundation signatures"),
        "a forged SLH-DSA half of the Foundation's signature": (forged(wire, foundation_at, "slh-dsa"), "re-key's Foundation signatures"),
        "a forged Ed25519 half of the founder's signature": (forged(wire, founder_at, "ed25519"), "re-key's founder signatures"),
        "a forged SLH-DSA half of the founder's signature": (forged(wire, founder_at, "slh-dsa"), "re-key's founder signatures")}
    step = {"forged": refuse_forgeries(net, "rekey", variants, work)}
    step["genuine"] = land(a, net, "rekey", wire, work, "re-key")
    step["forged_after"] = refuse_after(net, "rekey", variants, work)

    def read(i: int) -> dict:
        return LIVE.pay("rekey-state", str(REKEY_CITY), "--node", LIVE.grpc_of(net, i))["rekey"]

    step["state"] = same_on_all(net, "the city's re-key record", read)
    rec = step["state"]["every_node"]
    if not rec or rec["revision"] != 1 or rec["pending"] is not True:
        raise Fail(f"the re-key is not sealed and pending: {step['state']}")
    res["rekey"] = step


def run_checkpoint(a, net: A.Net, work: Path, res: dict) -> None:
    say("founder checkpoint (the founder's key)")
    tip = LIVE.require_single_tip(net, "before the checkpoint", timeout=60)
    height = tip["height"] - 2
    block = LIVE.hash_at(net, 0, height)
    wire = agc_attack.sign_checkpoint(height, block)
    # height 8 ‖ hash 32 ‖ n u8 (1) ‖ key 64 ‖ signature 7,920
    if bytes.fromhex(wire)[40] != 1:
        raise Fail("the checkpoint does not carry exactly one signature")
    at = trailing_signature(wire)
    step: dict = {"height": height, "hash": block, "wire_bytes": len(wire) // 2, "forged": {}}
    for name, half in (("a forged Ed25519 half", "ed25519"), ("a forged SLH-DSA half", "slh-dsa")):
        bad = forged(wire, at, half)
        step["forged"][name] = {}
        for i in range(net.n):
            r = agc_attack.submit_checkpoint(net, i, bad)
            step["forged"][name][str(i)] = r["raw"]
            if r["state"] != "REFUSED":
                raise Fail(f"STOP RULE: node {i} did not refuse a checkpoint with {name}: {r['raw']}")
            if "does not verify" not in r["raw"]:
                raise Fail(f"node {i} refused a checkpoint with {name}, but not for the signature: {r['raw']}")
        say(f"  checkpoint with {name}: refused by all {net.n} nodes: {step['forged'][name]['0'][:150]}")
    first, second = {}, {}
    for i in range(net.n):
        first[i] = agc_attack.submit_checkpoint(net, i, wire)
        if first[i]["state"] != "ACCEPTED" or first[i]["persisted"] is not True:
            raise Fail(f"STOP RULE: node {i} did not accept and keep the genuine checkpoint: {first[i]['raw']}")
        second[i] = agc_attack.submit_checkpoint(net, i, wire)
        if second[i]["state"] != "ALREADY_HELD":
            raise Fail(f"node {i} does not hold the checkpoint it accepted: {second[i]['raw']}")
    step["genuine"] = {"first": {str(i): r["raw"] for i, r in first.items()}, "second": {str(i): r["raw"] for i, r in second.items()}}
    say(f"  genuine checkpoint at height {height}: ACCEPTED and persisted on all {net.n} nodes, then ALREADY_HELD")
    step["forged_after"] = {}
    for name, half in (("a forged Ed25519 half", "ed25519"), ("a forged SLH-DSA half", "slh-dsa")):
        bad = forged(wire, at, half)
        step["forged_after"][name] = {}
        for i in range(net.n):
            r = agc_attack.submit_checkpoint(net, i, bad)
            step["forged_after"][name][str(i)] = r["raw"]
            if r["state"] != "REFUSED":
                raise Fail(f"STOP RULE: node {i} did not refuse a checkpoint with {name} while it holds the genuine one: {r['raw']}")
        say(f"  checkpoint with {name}, after the genuine one: refused by all {net.n} nodes")
    res["founder_checkpoint"] = step


# --------------------------------------------------------------------------------------------------------------
def keep_logs(net: A.Net) -> Path:
    """The stop rule asks for the node logs beside the report."""
    out = net.results / f"authority-hybrid-failure-logs-{time.strftime('%Y%m%dT%H%M%SZ', time.gmtime())}"
    out.mkdir(parents=True, exist_ok=True)
    for i in range(net.n):
        for src, name in ((LIVE.node_log(net, i), f"node{i}.base_layer.log"), (A.RUN / "logs" / f"node{i}.pane.log", f"node{i}.pane.log")):
            if src.exists():
                (out / name).write_bytes(src.read_bytes()[-200_000:])
    return out


def git(*args: str) -> str:
    return subprocess.run(["git", "-C", str(A.ROOT), *args], capture_output=True, text=True).stdout.strip()


def run(a, net: A.Net, res: dict, live) -> None:
    """The leg. `a.miner` mines; the genuine item is offered first to a node that does not."""
    global LIVE
    LIVE = live
    if net.n < 10:
        raise Fail(f"this leg's claim is about ten processes; the network has {net.n}")
    a.submitter = (a.miner + net.n // 2) % net.n
    work = A.RUN / "authority-hybrid"
    shutil.rmtree(work, ignore_errors=True)
    work.mkdir(parents=True)
    fkey = str(work / "foundation.key")
    Path(fkey).write_text(LIVE.foundation_key_file_text(1))
    Path(fkey).chmod(0o600)
    res.update({
        "scope": "LocalNet, ten processes on one host: loopback proves agreement, not propagation. Published, worthless keys. [CANDIDATE]; not external review (I-9).",
        "commit": git("rev-parse", "HEAD"),
        "uncommitted_files_under_node_testnet_scripts_genesis": len(git("status", "--porcelain", "--", "node", "testnet/scripts", "genesis").splitlines()),
        "binaries_sha256": {n: hashlib.sha256(Path(tool(n)).read_bytes()).hexdigest() for n in ("agc_node", "agc_sign", "agc_checkpoint", "examples/agc_pay")},
        "miner": a.miner, "submitter": a.submitter, "items": {}})
    try:
        blob = Path(tool("agc_node")).read_bytes()
        for seed in (LIVE.FOUNDATION_SEEDS[0], CHECKPOINT_SEED):
            if seed not in blob:
                raise Fail(f"agc_node lacks a LocalNet signer ({seed.decode()}): build it with both signer features (see authority_hybrid_e2e.sh)")
        LIVE.require_healthy(net)
        tip = LIVE.require_single_tip(net, "start", timeout=60)
        # Two epochs behind: the cities have an entitlement to award from, and the Foundation a balance.
        want = 2 * LIVE.EPOCH_LEN
        if tip["height"] < want:
            LIVE.mine(net, a.miner, want - tip["height"])
        LIVE.require_single_tip(net, "after the warm-up blocks", timeout=120)
        items = res["items"]
        run_award_and_cancel(a, net, work, items)
        run_foundation_payment(a, net, work, fkey, items)
        run_term_seal(a, net, work, fkey, items)
        run_rekey(a, net, work, fkey, items)
        run_checkpoint(a, net, work, items)
        LIVE.require_healthy(net)
        res["agreement"] = LIVE.agreement_at_every_height(net)
        say(f"all {net.n} nodes agree at every height 0..{res['agreement']['tip_height']}")
    except Exception:                           # a timeout or a bad reply keeps the logs too
        res["failure_logs"] = str(keep_logs(net))
        raise
