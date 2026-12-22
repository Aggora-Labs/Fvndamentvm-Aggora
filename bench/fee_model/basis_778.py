#!/usr/bin/env python3
"""Story 14.2 (D-234 section 5, DW-710): D-25's fee formula on the 778 B payment, proved by assertion.

Run: python3 bench/fee_model/basis_778.py            derive, print, and assert the derivation, docs/fees.md section 9, the junk-defence budgets, the code
                                                     constants (which still carry the 6,920 B basis until Story 14.8) and DW-710's table
     python3 bench/fee_model/basis_778.py --mutants  show each mutant RED (CHECKLIST rule 6): C1 by one unit, the ceiling by one power of two,
                                                     the floor by one payment, the payment by one byte; about 30 s

D-25: C1 = round(f x 600 AGC x 10^9 / ceiling), f = 10 %. The ceiling is the smallest power of two that carries the 1B-wallet block at no more than
72 % (docs/fees.md 2.3). The floor holds the same 35 payments as before. Nothing here is a formula change: only the byte size moved.
Tags: INHERITED = a frozen decision; MEASURED = a figure docs/ records from a run; DERIVED = arithmetic on tagged inputs; ASSUMED = a judgement.
Nothing here is AGC code, and nothing here is a genesis constant until Story 1.12 freezes it. [CANDIDATE]: I-9 stands.
"""
import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parents[2]
COIN = 10**9                              # INHERITED  AGENTS.md
TARGET_S = 60                             # INHERITED  D-805 (Story 1.25): the block target; it was 120 s when Story 14.2 derived this file
TAIL = 300 * COIN                         # INHERITED  D-11 at D-805's 60 s: atomic units per block, forever (600 at 120 s; the same a year)
BLOCKS_DAY = 86_400 // TARGET_S           # DERIVED    1,440 (720 at 120 s)
BLOCKS_DAY_120 = 720                      # INHERITED  D-21: the 120 s day the historical rows (DW-710's) were derived at
F = 0.10                                  # INHERITED  D-25: the share of a tail day a ceiling day pays
FLOOR_PAYMENTS = 35                       # INHERITED  D-234 section 5: the floor holds the same number of payments (300,000 // 8,392)
BLOCK_TX_1B = 10**9 // (30 * BLOCKS_DAY)  # DERIVED    design.md 9: payments a block at 1B wallets paying once a month: 23,148 at 60 s (46,296 at 120 s)
MAX_UTIL = 0.72                           # INHERITED  fees.md 2.3: the ceiling carries the 1B block at 72 %
DEMURRAGE = 0.005                         # INHERITED  D-7
# D-234 section 2, the wire layout in order (bytes): root, nullifier, recipient's commitment, change commitment, epoch, age, city, fee, owed,
# epk, recipient's ciphertext, recipient's tag, change ciphertext, change tag, proof.
LAYOUT_778 = (32, 32, 32, 32, 4, 2, 2, 8, 8, 32, 40, 1, 40, 1, 512)
TX_778 = sum(LAYOUT_778)                  # DERIVED    778
TX_TODAY, C1_TODAY, CEIL_TODAY, FLOOR_TODAY = 6_920, 112, 2**29, 300_000     # INHERITED  D-33, D-25, D-30: the code today
STATE_TODAY = 874                         # MEASURED   design.md 3.3a: pruned storage a payment today
TRIM_STATEMENT = 392 - 266                # DERIVED    D-234 section 1: the statement falls from 392 B to 266 B, so 126 B leave every kept record
STATE_778 = STATE_TODAY - TRIM_STATEMENT  # ASSUMED    748: the three trims (tag 62, shared epk 32, no AEAD tag 32) come off kept state one for one,
                                          #            as design.md 3.3a assumed for its 158 B; the 128 B "stored twice" is NOT taken (undecided)
VERIFY_BB_S, VERIFY_PLONK_S = 0.0035, 0.0045    # MEASURED   design.md 3.3a: 3.0-4.0 ms and 4.1-5.3 ms, midpoints (the values spam_model.txt implies)
VERIFY_PLONK_HI_S = 0.0053                # MEASURED   the top of 4.1-5.3 ms
VERIFY_GATE_S = 0.010                     # INHERITED  epic-14-context.md: Story 14.5's gate, a laptop verify under 10 ms

# What D-234 section 5 rules and what docs/fees.md section 9 records. A derivation that does not reproduce these is parked (P5), never edited.
RECORDED = dict(c1=894, ceiling=2**25, payment_atomic=695_532, floor=27_230, penalty_c1=894, tx=778)   # ceiling 2^26 at 120 s; D-815 section 1: 2^25 at 60 s


def derive(c1=None, ceil=None, floor_payments=FLOOR_PAYMENTS, tx=None):
    """D-25's formula on a payment of `tx` bytes. Any argument overrides what the formula gives: that is how a mutant is made."""
    tx = TX_778 if tx is None else tx
    load = BLOCK_TX_1B * tx
    need = load / MAX_UTIL
    ceiling = 1 << (int(need) - 1).bit_length() if ceil is None else ceil          # the smallest power of two that carries it
    c1_formula = round(F * TAIL / ceiling)
    c1 = c1_formula if c1 is None else c1
    return dict(tx=tx, load=load, need=need, ceiling=ceiling, util=load / ceiling, c1=c1, c1_formula=c1_formula,
                payment_atomic=c1 * tx, floor=floor_payments * tx, penalty_c1=c1)


def check_derivation(**mut):
    """The derivation against D-234 section 5. Raises AssertionError on any departure."""
    d = derive(**mut)
    assert d["tx"] == RECORDED["tx"], f"payment size {d['tx']} B, D-234 section 2 says {RECORDED['tx']}"
    assert d["ceiling"] == RECORDED["ceiling"], f"ceiling {d['ceiling']}, D-815 section 1 says 2^25 at 60 s"
    assert d["util"] <= MAX_UTIL, f"the 1B block is {d['util']:.1%} of the ceiling, over {MAX_UTIL:.0%}"
    assert d["c1"] == d["c1_formula"], f"C1 {d['c1']} is not D-25's formula {d['c1_formula']}"
    assert d["c1"] == RECORDED["c1"], f"C1 {d['c1']}, D-234 section 5 says about 894"
    assert d["payment_atomic"] == RECORDED["payment_atomic"], f"a payment {d['payment_atomic']} atomic units, recorded {RECORDED['payment_atomic']}"
    assert round(d["payment_atomic"] / COIN, 4) == 0.0007, "D-234 section 5: a payment about 0.0007 AGC"
    assert d["floor"] == RECORDED["floor"] and d["floor"] // d["tx"] == FLOOR_PAYMENTS, f"floor {d['floor']} B does not hold 35 payments of {d['tx']} B"
    assert d["penalty_c1"] == d["c1"], "WIDTH_PENALTY_C1 follows C1 (lib.rs: numerically the same constant)"
    # the smaller ceiling is the largest power of two that does NOT carry the load: one step down must fail, or the ceiling is not the smallest
    assert d["ceiling"] // 2 < d["need"], "a ceiling half the size would still carry the 1B block: the ceiling is not the smallest"
    return d


def rows():
    """The I-10 comparison (DW-710): what the same AGC a day buys a node, by path. Cores and state use the payment count a ceiling block holds."""
    def row(name, tx, ceil, c1, state, verify_s, floor, target_s=120):
        # Story 1.25: the historical rows keep the 120 s day they were derived at (DW-710's spam_model.txt); the current row is at TARGET_S.
        bd = 86_400 // target_s
        n = ceil // tx
        return dict(name=name, tx=tx, ceil=ceil, c1=c1, floor=floor, per_floor_blk=floor // tx, state_day_floor_mb=(floor // tx) * bd * state / 1e6,
                    per_ceil_blk=n, cores=n * verify_s / target_s, gb_day=n * bd * state / 1e9, agc_day=c1 * ceil * bd / COIN,
                    fee_agc=c1 * tx / COIN, state=state, verify_s=verify_s,
                    agc_per_gb=c1 * ceil * bd / COIN / (n * bd * state / 1e9),
                    agc_per_core_day=c1 * ceil * bd / COIN / (n * verify_s / target_s))
    d = derive()
    return [row("bb today (6,920 B)", TX_TODAY, CEIL_TODAY, C1_TODAY, STATE_TODAY, VERIFY_BB_S, FLOOR_TODAY),
            row("PLONK 904 B, today's constants (DW-710's row)", 904, CEIL_TODAY, C1_TODAY, STATE_TODAY, VERIFY_PLONK_S, FLOOR_TODAY),
            row("778 B, today's constants (the interim DW-710 warns of)", TX_778, CEIL_TODAY, C1_TODAY, STATE_778, VERIFY_PLONK_S, FLOOR_TODAY),
            row("778 B at 60 s, Story 1.25's constants", TX_778, d["ceiling"], d["c1"], STATE_778, VERIFY_PLONK_S, d["floor"], TARGET_S)]


def spam_model_rows():
    """DW-710's own table, parsed from bench/plonk_spike/results/spam_model.txt (the first block of rows)."""
    out = {}
    for line in (ROOT / "bench/plonk_spike/results/spam_model.txt").read_text().splitlines():
        m = re.match(r"^(bb today|PLONK fixed|PLONK\+trims)\s+(\d+)\s+(\d+)\s+(\d+) MB\s+(\d+)\s+([\d.]+)\s+(\d+)\s+(\d+)\s*$", line)
        if m:
            out[m.group(1)] = dict(tx=int(m.group(2)), per_floor_blk=int(m.group(3)), per_ceil_blk=int(m.group(5)), cores=float(m.group(6)),
                                   gb_day=int(m.group(7)), agc_day=int(m.group(8)))
    return out


def check_dw710(rs):
    """Reproduce DW-710's rows with this model's formulas, then require the new row to be no worse than its PLONK rows."""
    sm = spam_model_rows()
    assert set(sm) == {"bb today", "PLONK fixed", "PLONK+trims"}, f"spam_model.txt rows not found: {sorted(sm)}"
    today, plonk = rs[0], rs[1]
    for name, mine in (("bb today", today), ("PLONK fixed", plonk)):
        theirs = sm[name]
        assert mine["per_floor_blk"] == theirs["per_floor_blk"] and mine["per_ceil_blk"] == theirs["per_ceil_blk"], f"{name}: payments a block differ"
        assert abs(mine["cores"] - theirs["cores"]) <= 0.05, f"{name}: cores {mine['cores']:.2f} against DW-710's {theirs['cores']}"
        assert abs(mine["gb_day"] - theirs["gb_day"]) <= 0.5, f"{name}: kept GB a day {mine['gb_day']:.1f} against DW-710's {theirs['gb_day']}"
        assert abs(mine["agc_day"] - theirs["agc_day"]) <= 1, f"{name}: AGC a day {mine['agc_day']:.1f} against DW-710's {theirs['agc_day']}"
    new = rs[3]
    for name in ("PLONK fixed", "PLONK+trims"):
        t = sm[name]
        assert new["per_ceil_blk"] < t["per_ceil_blk"] and new["cores"] < t["cores"] and new["gb_day"] < t["gb_day"], f"the new row is worse than DW-710's {name}"
    assert abs(new["agc_day"] - today["agc_day"]) / today["agc_day"] < 0.005, "a ceiling day must still cost f = 10 % of a tail day (within rounding)"
    assert new["gb_day"] <= today["gb_day"], "kept state a day at the ceiling must not exceed today's"
    return sm


def figures(d):
    """Every figure docs/fees.md section 9 must quote, as the string it is quoted as (the doc check looks each up)."""
    rs = rows()
    new, today, interim = rs[3], rs[0], rs[2]
    c = lambda x: f"{x:,}"
    return [
        ("C1", c(d["c1"])), ("ceiling bytes", c(d["ceiling"])), ("floor bytes", c(d["floor"])), ("payment bytes", c(d["tx"])),
        ("payment atomic units", c(d["payment_atomic"])), ("payment AGC", f"{d['payment_atomic'] / COIN:.6f}"),
        ("1B block MB", f"{d['load'] / 1e6:.1f}"), ("1B block share", f"{d['util']:.1%}"),
        ("1B block at half the ceiling", f"{d['load'] / (d['ceiling'] // 2):.0%}"),
        ("needed ceiling MB", f"{d['need'] / 1e6:.1f}"),
        ("payment as demurrage", f"{d['payment_atomic'] / COIN / DEMURRAGE:.3f}"),
        ("payments per ceiling block", c(new["per_ceil_blk"])), ("payments per ceiling block today", c(today["per_ceil_blk"])),
        ("interim payments per ceiling block", c(interim["per_ceil_blk"])),
        ("cores", f"{new['cores']:.1f}"), ("cores today", f"{today['cores']:.1f}"), ("interim cores", f"{interim['cores']:.1f}"),
        ("cores at the 10 ms gate", f"{new['per_ceil_blk'] * VERIFY_GATE_S / TARGET_S:.1f}"),
        ("kept GB a day", f"{new['gb_day']:.1f}"), ("kept GB a day today", f"{today['gb_day']:.1f}"), ("interim kept GB a day", f"{interim['gb_day']:.1f}"),
        ("AGC a day", c(round(new["agc_day"]))), ("AGC a day today", c(round(today["agc_day"]))),
        ("floor day AGC", f"{new['agc_day'] * new['floor'] / new['ceil']:.1f}"),
        ("floor block state MB a day", f"{new['state_day_floor_mb']:.1f}"), ("floor block state MB a day today", f"{today['state_day_floor_mb']:.1f}"),
        ("AGC per GB", c(round(new["agc_per_gb"]))), ("AGC per GB today", c(round(today["agc_per_gb"]))),
        ("AGC per core-day", c(round(new["agc_per_core_day"]))), ("AGC per core-day today", c(round(today["agc_per_core_day"]))),
        ("kept state a payment", c(STATE_778)),
        ("surge cap bytes", c(surge_factor() * d["floor"])),          # Story 17.28: SURGE_FACTOR read from lib.rs (3 since D-919 item 1; 10 before)
        ("peak multiple", f"{d['ceiling'] / d['load']:.2f}"),
    ]


def doc_section():
    text = (ROOT / "docs/fees.md").read_text()
    m = re.search(r"^## 9\. .*?$(.*?)(?=^## |\Z)", text, re.S | re.M)
    assert m, "docs/fees.md has no section 9 (the 778 B re-derivation)"
    return m.group(1)


def check_docs(d, section=None):
    """docs/fees.md section 9 quotes exactly the model's figures."""
    section = doc_section() if section is None else section
    missing = [f"{label}: {s!r}" for label, s in figures(d) if s not in section]
    assert not missing, "docs/fees.md section 9 does not quote the model's figures:\n  " + "\n  ".join(missing)
    return len(figures(d))


def surge_factor():
    """`SURGE_FACTOR` as reference/phase1-math/src/lib.rs carries it (Story 17.28: 3, D-919 item 1; it was 10, D-30)."""
    return rust_consts("reference/phase1-math/src/lib.rs", ["SURGE_FACTOR"])["SURGE_FACTOR"]


def rust_consts(path, names):
    src = (ROOT / path).read_text()
    out = {}
    for n in names:
        m = re.search(rf"pub const {n}: [a-z0-9]+ = ([^;]+);", src)
        assert m, f"{path}: {n} not found"
        expr = re.sub(r"(?<=\d)_(?=\d)", "", m.group(1).strip())
        out[n] = eval(expr, {"__builtins__": {}}, dict(out))                      # literals, `1 << 29` and an earlier constant only
    return out


def check_junk(d):
    """The junk-defence budgets (JR-9) against the PLONK verify cost. The const asserts of junk_defence.rs are re-evaluated here."""
    j = rust_consts("node/base_layer/core/src/agc_service/junk_defence.rs",
                    ["VERIFY_COST_US", "MAX_ADMISSION_CPU_US_PER_SEC", "GLOBAL_REFILL_PER_SEC", "GLOBAL_BURST", "PEER_REFILL_PER_SEC"])
    assert j["GLOBAL_REFILL_PER_SEC"] * j["VERIFY_COST_US"] <= j["MAX_ADMISSION_CPU_US_PER_SEC"], "junk_defence.rs const assert 1 would fail"
    assert j["GLOBAL_BURST"] * j["VERIFY_COST_US"] <= 1_000_000, "junk_defence.rs const assert 2 would fail"
    assert j["PEER_REFILL_PER_SEC"] * 10 >= j["GLOBAL_REFILL_PER_SEC"], "junk_defence.rs const assert (10 peers fill the global budget) would fail"
    decode_us = 500
    assert round(VERIFY_PLONK_HI_S * 1e6) + decode_us <= j["VERIFY_COST_US"], "the top of PLONK's measured verify time plus decode exceeds VERIFY_COST_US"
    # the largest per-payment cost the two budgets can carry unchanged, and what a Rust verifier at Story 14.5's 10 ms gate would force
    headroom_us = min(j["MAX_ADMISSION_CPU_US_PER_SEC"] // j["GLOBAL_REFILL_PER_SEC"], 1_000_000 // j["GLOBAL_BURST"])
    gate_cost = round(VERIFY_GATE_S * 1e6) + decode_us
    gate = dict(verify_cost_us=gate_cost, refill=j["MAX_ADMISSION_CPU_US_PER_SEC"] // gate_cost, burst=1_000_000 // gate_cost)
    assert gate["refill"] * gate_cost <= j["MAX_ADMISSION_CPU_US_PER_SEC"] and gate["burst"] * gate_cost <= 1_000_000
    # a core takes this many junk payments a second at the PLONK cost, and the budget caps a node at GLOBAL_REFILL no matter the size of a payment
    return j, headroom_us, gate


def check_code_constants(d):
    """Start gate: the CODE keeps the 6,920 B basis until Story 14.8. Reports which basis the code carries; fails on anything that is neither."""
    c = rust_consts("reference/phase1-math/src/lib.rs", ["FEE_PRICE_PER_BYTE", "MEDIAN_FLOOR_BYTES", "BLOCK_CEILING_BYTES", "WIDTH_PENALTY_C1"])
    legacy = (C1_TODAY, FLOOR_TODAY, CEIL_TODAY, C1_TODAY)
    new = (d["c1"], d["floor"], d["ceiling"], d["c1"])
    have = (c["FEE_PRICE_PER_BYTE"], c["MEDIAN_FLOOR_BYTES"], c["BLOCK_CEILING_BYTES"], c["WIDTH_PENALTY_C1"])
    assert have in (legacy, new), f"lib.rs carries {have}: neither the 6,920 B basis {legacy} nor Story 14.2's {new} (a half-moved set misprices a payment)"
    return "6,920 B basis (moves in Story 14.8)" if have == legacy else "778 B basis (Story 14.8 has landed)"


def report():
    d = check_derivation()
    print(f"=== 1. D-25's formula on the {d['tx']} B payment (D-234 section 2: {' + '.join(map(str, LAYOUT_778))})")
    print(f"1B-wallet block: {BLOCK_TX_1B:,} payments x {d['tx']} B = {d['load']:,} B = {d['load'] / 1e6:.1f} MB; at <= {MAX_UTIL:.0%} the ceiling must be >= {d['need'] / 1e6:.1f} MB")
    print(f"  smallest power of two: 2^{d['ceiling'].bit_length() - 1} = {d['ceiling']:,} B ({d['load'] / d['ceiling']:.1%} of it; half of it is {d['load'] / (d['ceiling'] // 2):.0%}: too small)")
    print(f"  C1 = round({F} x {TAIL // COIN} x 10^9 / {d['ceiling']:,}) = {d['c1']} atomic units a byte   (at {TARGET_S} s; {C1_TODAY} at 2^29 on the 6,920 B basis)")
    print(f"  a payment: {d['c1']} x {d['tx']} = {d['payment_atomic']:,} atomic units = {d['payment_atomic'] / COIN:.6f} AGC = one epoch's demurrage on {d['payment_atomic'] / COIN / DEMURRAGE:.3f} AGC")
    print(f"  floor C3 = {FLOOR_PAYMENTS} x {d['tx']} = {d['floor']:,} B (today {FLOOR_TODAY:,} B); surge cap {surge_factor()} x floor = {surge_factor() * d['floor']:,} B; max block min(2M, {d['ceiling']:,})")
    print(f"  WIDTH_PENALTY_C1 = C1 = {d['penalty_c1']}; P = C1 (W-M)^2 / M; (W-M) <= M <= 2^26, so C1 d^2 < 2^10 x 2^52 = 2^62: far under u128")
    print(f"  kept state a payment: {STATE_TODAY} - {TRIM_STATEMENT} = {STATE_778} B [ASSUMED: the statement trims come off kept state one for one]")
    print("\n=== 2. I-10 in numbers (DW-710): the same AGC a day, by path")
    rs = rows()
    print(f"{'path':<56} {'B':>6} {'pay/floor':>9} {'pay/ceil blk':>12} {'cores':>6} {'GB/day':>7} {'AGC/day':>8} {'AGC/GB':>7} {'AGC/core-day':>13} {'fee AGC':>9}")
    for r in rs:
        print(f"{r['name']:<56} {r['tx']:6d} {r['per_floor_blk']:9d} {r['per_ceil_blk']:12,d} {r['cores']:6.2f} {r['gb_day']:7.1f} {r['agc_day']:8,.0f} "
              f"{r['agc_per_gb']:7,.0f} {r['agc_per_core_day']:13,.0f} {r['fee_agc']:9.6f}")
    sm = check_dw710(rs)
    new, today = rs[3], rs[0]
    print(f"DW-710's rows reproduced from spam_model.txt ({', '.join(sorted(sm))}); the new row is below its PLONK rows on payments, cores and kept state")
    print(f"against today: payments a ceiling block {new['per_ceil_blk'] / today['per_ceil_blk'] - 1:+.1%}, cores {new['cores'] / today['cores'] - 1:+.0%} (PLONK verify is {VERIFY_PLONK_S / VERIFY_BB_S:.2f}x),"
          f" kept state {new['gb_day'] / today['gb_day'] - 1:+.1%}, AGC a ceiling day {new['agc_day'] / today['agc_day'] - 1:+.2%}")
    print(f"  per unit of node cost (D-35's yardstick): AGC per GB kept {new['agc_per_gb'] / today['agc_per_gb'] - 1:+.0%}, AGC per core-day {new['agc_per_core_day'] / today['agc_per_core_day'] - 1:+.0%}")
    print(f"  at Story 14.5's 10 ms gate: {new['per_ceil_blk'] * VERIFY_GATE_S / TARGET_S:.1f} cores at the ceiling")
    print(f"  the ceiling carries a sustained {d['ceiling'] / d['load']:.2f}x the 1B-wallet mean (today {CEIL_TODAY / (BLOCK_TX_1B * 8_392):.2f}x on the 8,392 B basis fees.md quotes)")
    print("\n=== 3. junk-defence budgets (JR-9), node/base_layer/core/src/agc_service/junk_defence.rs")
    j, headroom, gate = check_junk(d)
    print(f"  VERIFY_COST_US {j['VERIFY_COST_US']:,}; GLOBAL_REFILL_PER_SEC {j['GLOBAL_REFILL_PER_SEC']}; GLOBAL_BURST {j['GLOBAL_BURST']}; PEER_REFILL_PER_SEC {j['PEER_REFILL_PER_SEC']}")
    print(f"  PLONK verify 4.1-5.3 ms + 0.5 ms decode = at most 5,800 us <= {j['VERIFY_COST_US']:,}: UNCHANGED. The budgets carry any per-payment cost up to {headroom:,} us")
    print(f"  at the 10 ms gate they would need VERIFY_COST_US {gate['verify_cost_us']:,}, GLOBAL_REFILL_PER_SEC {gate['refill']}, GLOBAL_BURST {gate['burst']} (Story 14.5 measures; Story 14.8 sets)")
    print("\n=== 4. the code constants")
    print(f"  reference/phase1-math/src/lib.rs carries the {check_code_constants(d)}")
    return d


def mutants(d):
    """CHECKLIST rule 6: each mutant must make at least one assertion fail. A mutant that passes is a test that names what it does not cover."""
    import median_sim as ms
    n = 0

    def red(what, fn):
        nonlocal n
        try:
            fn()
        except AssertionError as e:
            n += 1
            print(f"  RED  {what}: {str(e).splitlines()[0][:110]}")
            return
        raise SystemExit(f"MUTANT SURVIVED: {what} passed every assertion")
    base = derive()
    for what, mut in (("C1 + 1 (895)", dict(c1=base["c1"] + 1)), ("C1 - 1 (893)", dict(c1=base["c1"] - 1)),
                      ("ceiling x 2 (2^27)", dict(ceil=base["ceiling"] * 2)), ("ceiling / 2 (2^25)", dict(ceil=base["ceiling"] // 2)),
                      ("floor + 1 payment (36)", dict(floor_payments=36)), ("floor - 1 payment (34)", dict(floor_payments=34)),
                      ("payment + 1 B (779)", dict(tx=779)), ("payment - 1 B (777)", dict(tx=777))):
        red(f"derivation, {what}", lambda m=mut: check_derivation(**m))
    sec = doc_section()
    red("docs/fees.md section 9 against C1 + 1", lambda: check_docs(derive(c1=base["c1"] + 1), sec))
    red("docs/fees.md section 9 against a ceiling x 2", lambda: check_docs(derive(ceil=base["ceiling"] * 2), sec))
    red("docs/fees.md section 9 against a payment + 1 B", lambda: check_docs(derive(tx=779), sec))
    red("docs/fees.md section 9 against a floor of 36 payments", lambda: check_docs(derive(floor_payments=36), sec))
    b = ms.BASIS_778
    for what, kw in (("ceiling x 2 (2^27)", dict(ceil=b["ceil"] * 2)), ("ceiling / 2 (2^25)", dict(ceil=b["ceil"] // 2)),
                     ("floor + 1 payment", dict(zm=b["zm"] + 778)), ("floor - 1 payment", dict(zm=b["zm"] - 778)),
                     ("payment + 1 B", dict(tx=779)), ("payment - 1 B", dict(tx=777))):
        red(f"median_sim --check, {what}", lambda k=kw: ms.check_778(**k))
    print(f"  all {n} mutants RED")


if __name__ == "__main__":
    sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
    d = report()
    if "--mutants" in sys.argv:
        print("\n=== 6. MUTANTS (CHECKLIST rule 6)")
        mutants(d)
    else:
        print("\n=== 5. docs/fees.md section 9 agrees with the model")
        print(f"  ✓ {check_docs(d)} figures found in section 9 of docs/fees.md")
