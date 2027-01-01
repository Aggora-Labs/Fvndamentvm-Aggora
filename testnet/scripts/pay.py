#!/usr/bin/env python3
"""Run the commands of docs/operations/pay.md, taken from the page, with the downloaded programs alone: mine a coin, pay it from one
wallet to another, see it arrive, and wait the depth the page names. LocalNet test tooling, `[CANDIDATE]`.

    python3 testnet/scripts/pay.py --archive OUT/agc-<commit>-linux-x86_64.tar.gz

The programs are the archive's and nothing else. The blocks marked `<!-- pay:NAME -->`, and those of mine-a-block.md that start the node and mine the
coin, are pasted into one shell of an empty Ubuntu container. What differs from a reader's use, and only that: the network names (LocalNet, where a
block costs no work, so that 1,440 blocks take minutes and not a day), the first contact, the height, the payee's address, and the passphrase on standard
input. The other blocks of the chain are mined by the run, paying a key that is nobody's. One JSON file (default testnet/results/story-28-6/pay.json)
holds the checks; one that did not run is "not run", never "passed". Exit status: 0 PASS, 1 FAIL, 2 NOT RUN. Needs docker (and python3).
"""
from __future__ import annotations

import json
import re
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import from_download as d  # noqa: E402
import mine_block as mb  # noqa: E402

REPO = Path(__file__).resolve().parents[2]
PAGE = REPO / "docs" / "operations" / "pay.md"
RESULT = REPO / "testnet" / "results" / "story-28-6" / "pay.json"
STEPS = ("prover", "address", "sweep", "hold", "send", "payee", "payer")
CHUNK = 200               # blocks a miner call: each call has its own time limit

CHECKS = {
    "download_unpacked": mb.CHECKS["download_unpacked"],
    "private_network": mb.CHECKS["private_network"],
    "payer_has_coins": "a mined coin, moved with the page's sweep, is in the payer's own list, and no coin of one-time keys is left",
    "sent": "send: the node accepted the payment, and the wallet said its fee and owed amount",
    "arrived": "the payee's list shows one coin of exactly the amount, arriving",
    "payer_shows_it": "the payer's sent shows the amount, the coins' face fell by amount, fee and owed, and status says Paid and not yet safe",
    "still_arriving_one_short": "one block short of the page's depth, the payee's coin is still arriving",
    "settled_at_the_depth": "at the page's depth the coin is settled and status no longer says it can be undone",
    "page_stops_node": mb.CHECKS["page_stops_node"],
    "everything_stopped": mb.CHECKS["everything_stopped"],
}


def page_depth(text: str) -> int:
    m = re.search(r"\*\*Wait until ([\d,]+) blocks are on top", text)
    if not m:
        raise d.Fail("the page names no number of blocks to wait")
    return int(m.group(1).replace(",", ""))


def page_amount(steps: dict[str, list[str]]) -> int:
    m = re.search(r"--amount (\d+)", "\n".join(steps["send"]))
    if not m:
        raise d.Fail("the page's send command names no amount")
    return int(m.group(1))


def agc(units: int) -> str:
    return f"{units // d.t.COIN}.{units % d.t.COIN:09}"


def units(text: str) -> int:
    whole, frac = text.split(".")
    return int(whole) * d.t.COIN + int(frac)


# ---- what the wallet prints (pure: the unit tests plant each fault) -----------------------------------------------------------
def faces(listing: str) -> list[int]:
    """The face value of each coin of a `list --diagnostic`. Raises where the list cannot be read, so an unread list is never an empty one."""
    found = [units(x) for x in re.findall(r"\[face (\d+\.\d{9}) AGC,", listing)]
    if not found and not re.search(r"^No coins yet\.$", listing, re.M):
        raise d.Fail(f"the wallet's list cannot be read:\n{listing[-1500:]}")
    return found


def classes(listing: str) -> tuple[int, int]:
    """(settled coins, arriving coins)."""
    found = [re.search(rf"^{word} \(found .*\): \d+\.\d{{9}} AGC in (\d+) note\(s\)\.$", listing, re.M) for word in ("Settled", "Arriving")]
    if not all(found):
        raise d.Fail(f"the wallet's list shows no settled and arriving totals:\n{listing[-1500:]}")
    return int(found[0].group(1)), int(found[1].group(1))


def paid_line(status: str, block: int) -> str:
    lines = [x.strip() for x in status.splitlines() if x.strip().startswith(f"Paid: in block {block} of ")]
    return lines[0] if len(lines) == 1 else ""


def blocks_deep(n: int) -> str:
    return f"{n} block{'' if n == 1 else 's'} deep"


def judge_held(listing: str, amount: int) -> d.t.Verdict:
    held, why = faces(listing), []
    if not held or sum(held) <= amount:
        why.append(f"the payer holds {agc(sum(held))} AGC, not more than the {agc(amount)} to pay")
    if "paid to a one-time key" in listing:
        why.append("a coin paid to a one-time key is still unswept")
    return d.t.verdict_of(why, f"{len(held)} coin(s), {agc(sum(held))} AGC")


def judge_sent(out: str) -> d.t.Verdict:
    why = []
    if "answer: accepted. It holds the payment, pending a block." not in out:
        why.append(f"send did not say the node accepted it: {out.strip()[-600:]!r}")
    if not fee_and_owed(out):
        why.append("send did not say the fee and the owed amount")
    return d.t.verdict_of(why, "accepted, and not yet in a block")


def fee_and_owed(out: str) -> tuple[int, int] | None:
    m = re.search(r"^Fee (\d+\.\d{9}) AGC and (\d+\.\d{9}) AGC owed to the city,", out, re.M)
    return (units(m.group(1)), units(m.group(2))) if m else None


def judge_arrived(listing: str, amount: int, depth: int, wait: int) -> d.t.Verdict:
    why = []
    if faces(listing) != [amount]:
        why.append(f"the payee's coins have face {[agc(x) for x in faces(listing)]}, sent {agc(amount)}")
    if classes(listing) != (0, 1):
        why.append(f"(settled, arriving) coins are {classes(listing)}, not (0, 1)")
    if f"Arriving ({blocks_deep(depth)}; a reorganisation can still undo it until it is {wait} blocks deep)" not in listing:
        why.append(f"the coin's line does not say it is arriving, {blocks_deep(depth)}, until {wait}")
    return d.t.verdict_of(why, f"one coin of {agc(amount)} AGC, arriving, {blocks_deep(depth)}")


def judge_payer(sent: str, before: str, after: str, status: str, amount: int, cost: tuple[int, int], block: int, depth: int, wait: int) -> d.t.Verdict:
    why = []
    if not re.search(rf"^  to the keys .*\): {re.escape(agc(amount))} AGC$", sent, re.M):
        why.append(f"`sent` does not show {agc(amount)} AGC")
    spent = sum(faces(before)) - sum(faces(after))
    if spent != amount + sum(cost):
        why.append(f"the payer's coins fell by {agc(spent)}, not by the amount, fee and owed, {agc(amount + sum(cost))}")
    line = paid_line(status, block)
    if f"{blocks_deep(depth)}" not in line or f"a reorganisation can still undo it until it is {wait} blocks deep" not in line:
        why.append(f"status does not say Paid in block {block}, {blocks_deep(depth)}, undoable until {wait}: {line!r}")
    return d.t.verdict_of(why, f"sent shows {agc(amount)} AGC; fee and owed {agc(sum(cost))}; Paid in block {block}")


def judge_settled(listing: str, status: str, amount: int, block: int, wait: int) -> d.t.Verdict:
    why = []
    if faces(listing) != [amount] or classes(listing) != (1, 0):
        why.append(f"the payee shows faces {[agc(x) for x in faces(listing)]}, (settled, arriving) {classes(listing)}")
    if "Arriving (" in listing.split("Settled (")[0]:
        why.append("a coin's line still says Arriving")
    line = paid_line(status, block)
    if blocks_deep(wait) not in line or "can still undo" in line:
        why.append(f"status does not say Paid {blocks_deep(wait)} with nothing left to undo: {line!r}")
    return d.t.verdict_of(why, f"settled at {blocks_deep(wait)}")


# ---- the run ------------------------------------------------------------------------------------------------------------------
def play(box, record, texts: dict[str, str], measured: dict) -> None:
    mine = d.page_steps(texts["mine"], "mine", mb.STEPS)
    steps = d.page_steps(texts["pay"], "pay", STEPS)
    wait, amount = page_depth(texts["pay"]), page_amount(steps)
    measured["depth_the_page_names"] = wait
    reader = d.Reader(box, record, local=True)
    [probe_command] = mine["probe"]

    def tip() -> int:
        return d.one_line(reader.command("tip", probe_command))["height"] - 1

    def others_mine(n: int) -> list[dict]:
        """`n` blocks that pay nobody of this run, on the newcomer's node, which holds the payment."""
        lines: list[dict] = []
        while len(lines) < n:
            k = min(CHUNK, n - len(lines))
            got = d.json_lines(box.inside(f"bin/agc_miner --grpc http://127.0.0.1:18142 --network localnet --blocks {k}", timeout=1800))
            if len(got) != k:
                raise d.Fail(f"the miner printed {len(got)} blocks of {k}")
            lines += got
            d.t.say(f"mined {len(lines)} of {n}")
        return lines

    genesis, printed = reader.start_node("localnet", mine)
    first = reader.wait(lambda: reader.probe(probe_command), "the node answers the miner")
    if not record.judge("private_network", mb.judge_network(genesis, printed, first, box.seed_tip())):
        return

    record.now = "payer_has_coins"
    reader.block("wallet", mine)
    reader.values["HEIGHT"] = str(d.one_line(reader.block("probe", mine))["height"])
    reader.block("keys", mine)
    reader.block("mine", mine)
    # how many blocks before a mined coin can be moved: the downloaded node's own number
    others_mine(json.loads(box.inside("bin/agc_node --print-constants"))["AGC_COINBASE_MATURITY_LOCALNET"])
    reader.block("prover", steps)
    address = reader.block("address", steps)
    reader.values["ADDRESS"] = next((w for w in reversed(address.split()) if len(w) > 200), "")
    if not reader.values["ADDRESS"]:
        raise d.Fail(f"the page's `address` command printed no address:\n{address[-600:]}")
    swept = reader.block("sweep", steps)
    others_mine(1)
    before = reader.block("hold", steps)
    if "answer: accepted" not in swept:
        record.judge("payer_has_coins", (False, f"the sweep was not accepted: {swept.strip()[-600:]}"))
        return
    if not record.judge("payer_has_coins", judge_held(before, amount)):
        return

    record.now = "sent"
    out = reader.block("send", steps)
    if not record.judge("sent", judge_sent(out)):
        return
    cost = fee_and_owed(out)

    record.now = "arrived"
    carried = [b for b in others_mine(2) if b["payments"] + b["two_input_payments"]]
    if len(carried) != 1 or carried[0]["payments"] + carried[0]["two_input_payments"] != 1:
        record.judge("arrived", (False, f"the two blocks after the send carry {len(carried)} blocks with payments, not one payment"))
        return
    block = carried[0]["height"]
    depth = tip() - block
    record.judge("arrived", judge_arrived(reader.block("payee", steps), amount, depth, wait))

    record.now = "payer_shows_it"
    payer = {c.split()[1]: reader.command("payer", c) for c in steps["payer"]}
    record.judge("payer_shows_it", judge_payer(payer["sent"], before, payer["list"], payer["status"], amount, cost, block, depth, wait))

    record.now = "still_arriving_one_short"
    others_mine(block + wait - 1 - tip())
    record.judge("still_arriving_one_short", judge_arrived(reader.block("payee", steps, timeout=1800), amount, wait - 1, wait))

    record.now = "settled_at_the_depth"
    others_mine(1)
    payee = reader.block("payee", steps, timeout=1800)
    payer = {c.split()[1]: reader.command("payer", c, timeout=1800) for c in steps["payer"]}
    record.judge("settled_at_the_depth", judge_settled(payee, payer["status"], amount, block, wait))

    reader.stop_node(mine)


def main(argv: list[str], box=d.Box) -> int:
    return d.main(argv, doc=__doc__, story="28.6",
                  scope="LocalNet on one machine, one operator, from the release archive. Nothing about a public network, its delays, or what a day of real waiting brings.",
                  checks=CHECKS, pages={"mine": mb.PAGE, "pay": PAGE}, out=RESULT, play=play, box=box)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
