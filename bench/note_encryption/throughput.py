#!/usr/bin/env python3
"""Story 1.6, task 5: design.md §9's throughput table recomputed with the measured bytes per output.

    python3 bench/note_encryption/throughput.py [--best-us 126.7] [--sustained-us 185.0] [--full-best-us 126.0] [--full-sustained-us 186.9]

Pure Python 3, no dependencies. It first REPRODUCES §9 as it stood before this story (proof 8,000 B + a rest of
~352 B, state 288 B, D-22) and ASSERTS every row against the values recorded in the old table (see OLD_TABLE; the
script stops with an AssertionError if the formulas drift), then applies the measured output record. Tags: MEASURED = a
figure `cargo run --release` printed (README §1-§3, results/); DERIVED = arithmetic on those; INHERITED = a decision
already in docs/; ASSUMED = a judgement, said so.
"""
import argparse
import sys

# ---- INHERITED (docs/design.md §2.5, §9; docs/decisions/decision-record.md D-22, D-23) -------------------------------------
EPOCH_BLOCKS = 21_600      # one payment per wallet per epoch (design.md §2.5): tx per block = wallets / 21,600
BLOCK_S = 120              # design.md §2.5
VERIFY_PER_CORE = 171      # proofs/s/core, 5.9 ms in-process (design.md §9, spike-tari.md S-3)
YEAR_S = 365 * 86_400
PROOF_B = 8_000            # MEASURED, D-22 (Keccak transcript) at 2^14 gates (archive/experiments/noir-proof-size/README.md §1)
# D-23's compressed points (a RECOMMENDATION, not decided): the proof at each circuit size. MEASURED by Story 1.19,
# archive/experiments/noir-proof-size/README.md §4 (the three rows of its table); they are not this story's measurements.
PROOF_B_COMPRESSED_2_14 = 7_136    # 8,979-gate circuit, log_n = 14
PROOF_B_COMPRESSED_2_15 = 7_488    # 19,305 gates, log_n = 15: D-23's recommended ceiling
PROOF_B_COMPRESSED_2_16 = 7_840    # 60,612 gates, log_n = 16
# D-33 (DECIDED 2026-09-27): the wire form is the proof with its points compressed AND its 8-word pairing object not
# sent. MEASURED on AGC's payment circuit (`circuits/payment`, 6,682 gates, log_n = 13, CT_LEN 88; `cargo run --release
# --bin measure` in its harness): 7,616 B as bb writes it, 6,528 B on the wire, round trip byte-identical, decoded proof verifies.
PROOF_B_WIRE_PAYMENT = 6_528
OLD_REST_B = 352           # the non-proof part of a transaction as §9 stood: DERIVED, never itemised (cost_1B.py)
OLD_STATE_B = 288          # ASSUMED state kept per transaction once proofs are pruned (cost_1B.py)
BUDGET_B = 8_000           # D-18's <= 8 KB, counted as 8,000 B (D-23 §3)
CAP_B = 2 ** 29            # D-25's hard ceiling
FEE_PER_B = 112            # D-25, atomic units per byte
BLOCKS_PER_DAY = 86_400 // BLOCK_S

# ---- MEASURED by this story (README §1): the output record --------------------------------------------------------
COMMITMENT_B, EPK_B, TAG_FIELD_B, CT_B = 32, 32, 32, 56
OUTPUT_B = COMMITMENT_B + EPK_B + TAG_FIELD_B + CT_B          # 152
OUTPUTS_PER_TX = 2                                            # a payment and its change (note-encryption.md)

# ---- DERIVED: the rest of the transaction, itemised for the first time -----------------------------------------
NULLIFIER_B, ROOT_B, EPOCH_B, ACCOUNTING_B, FEE_B = 32, 32, 4, 12, 8   # design.md §3.1, §4.7; Story 2.6 fixes the real format
NEW_REST_B = NULLIFIER_B + ROOT_B + EPOCH_B + ACCOUNTING_B + FEE_B + OUTPUTS_PER_TX * OUTPUT_B   # 392
# What a node keeps once proofs are pruned: the nullifier, both output records, the accounting record and the fee.
NEW_STATE_B = NULLIFIER_B + OUTPUTS_PER_TX * OUTPUT_B + ACCOUNTING_B + FEE_B                     # 356

# ---- MEASURED (README §2-§3), one thread, this machine; override with --best-us / --sustained-us (the view-tag path) and
# ---- --full-best-us / --full-sustained-us (full trial decryption) --------------------------------------------------------
# One output that is not ours costs: decode epk + one Grumpkin ECDH + one BLAKE2b (the view-tag path). The machine has two
# speeds. SOURCES, all in results/:
#   BEST_US       126.7  the fastest view-tag rep of 60 paired reps of a 2,000-output block: results/2026-09-27-quick-60reps.txt.
#                        (An earlier, unrecorded 60-rep run gave 127.4, the figure this script first used; the recorded one wins.
#                        The stage costs of the same file sum to 125.3, and of results/2026-09-27.txt to 128.7.)
#   SUSTAINED_US  185.0  the median of the SETTLED view-tag reps: results/2026-09-27.txt, the 92,592-output block, 4 paired reps,
#                        reps 1-3 at 184.2 / 185.0 / 186.2 (rep 0 is 143.6, still in the burst); corroborated by the 60-rep
#                        file's median, 184.9 (45 of its 60 reps were >= 170 us, 12 were < 140). (The printed "median" of that
#                        file's 4 reps is 185.0 too, but it is the upper middle value of an even count; the true 4-rep median is 184.6.)
#   FULL_*        126.0 / 186.9  the same two figures for full trial decryption (no view tag): the 60-rep file's best, and the median of
#                        the block run's settled reps 1-3 (186.9 / 187.1 / 186.6); the 60-rep median is 185.0.
#                        The view tag saves ~1% of CPU (README §3); it saves DOWNLOAD (below).
#                        (2026-11-28, Story 22.6: only for a wallet that fetches the survivors alone; AGC's has not since Story 16.9.)
# A phone throttles too; none of these is a phone's.
BEST_US = 126.7
SUSTAINED_US = 185.0
FULL_BEST_US = 126.0
FULL_SUSTAINED_US = 186.9
# What a scanning wallet must fetch per output. Neither figure counts the 32-byte commitment: a wallet that builds its own
# Merkle paths needs it in both modes, so it does not change the difference between them (DERIVED).
TAG_PATH_B = EPK_B + 1          # the view-tag path: epk (to do the ECDH) and byte 0 of the tag field; a candidate then costs CT_B more
FULL_TRIAL_B = EPK_B + CT_B     # full trial decryption: epk and the ciphertext of every output (no tag to filter by)
tag_path_b = lambda outs: outs * TAG_PATH_B + outs / 256 * CT_B   # every output's tag path, + the ciphertext of the ~1/256 that pass the tag

# ---- the table as it stood in design.md §9 before this story: what the formulas must reproduce ----------------------------
# (value printed, half a unit of its last printed digit). Verbatim from `git show HEAD:docs/design.md` §9 at the start of Story 1.6.
# ONE deliberate exception: the 1M row's state was printed "4 GB/yr"; the formula gives 3.504 GB (0.3858 tx/s x 288 B x 31,536,000 s).
# "4" is that rounded UP to a whole GB (the other rows print 35 / 350 GB / 3.5 TB, at their own precision), so it is asserted to
# within 0.5 GB and the exact value is asserted to 3.50 as well.
OLD_TABLE = {   # label: (tx/s, tx/block, block MB, Mbit/s, verify cores, state GB/yr)
    "1M":   ((0.39, 0.005), (46, 0.5),     (0.4, 0.05),   (0.03, 0.005), (0.0, 0.005), (4, 0.51)),
    "10M":  ((3.9, 0.05),   (463, 0.5),    (3.9, 0.05),   (0.26, 0.005), (0.02, 0.005), (35, 0.5)),
    "100M": ((39, 0.5),     (4630, 0.5),   (39, 0.5),     (2.6, 0.05),   (0.23, 0.005), (350, 0.5)),
    "1B":   ((386, 0.5),    (46296, 0.5),  (387, 0.5),    (26, 0.5),     (2.3, 0.05),   (3500, 50)),
}
# Recorded to more digits elsewhere: the draft of docs/fees.md at cd36b92 ("46,296 tx per block x 8,352 B = 386.7 MB"; "25.8 Mbit/s . 2.3 cores"); fees.md now carries the D-32 figures.
OLD_1B_EXACT = dict(block_mb=(386.7, 0.05), mbit=(25.8, 0.05), cores=(2.26, 0.005))


def rows(tx_b, state_b):
    for wallets, label in ((1e6, "1M"), (1e7, "10M"), (1e8, "100M"), (1e9, "1B")):
        per_block = wallets / EPOCH_BLOCKS
        tps = per_block / BLOCK_S
        yield dict(label=label, wallets=wallets, tps=tps, per_block=per_block, block_mb=per_block * tx_b / 1e6,
                   mbit=tps * tx_b * 8 / 1e6, cores=tps / VERIFY_PER_CORE, state_gb=tps * state_b * YEAR_S / 1e9)


def check_old_table(old_tx_b, old_state_b):
    """Reproduce the old §9 table and assert it. Stops the script on any drift."""
    got = {r["label"]: r for r in rows(old_tx_b, old_state_b)}
    for label, (tps, blk, mb, mbit, cores, state) in OLD_TABLE.items():
        r = got[label]
        for name, (want, tol), have in (("tx/s", tps, r["tps"]), ("tx/block", blk, r["per_block"]), ("block MB", mb, r["block_mb"]),
                                        ("Mbit/s", mbit, r["mbit"]), ("verify cores", cores, r["cores"]), ("state GB/yr", state, r["state_gb"])):
            assert abs(have - want) <= tol, f"old §9 {label} {name}: formula gives {have:.4f}, the recorded table says {want} (+/- {tol})"
    one_b = got["1B"]
    for name, (want, tol) in OLD_1B_EXACT.items():
        have = one_b[name]
        assert abs(have - want) <= tol, f"old §9 1B {name}: formula gives {have:.4f}, the cd36b92 draft of fees.md records {want} (+/- {tol})"
    assert abs(got["1M"]["state_gb"] - 3.50) <= 0.005, f"1M state should be 3.504 GB, got {got['1M']['state_gb']:.4f}"
    print("  ✓ the formulas reproduce the recorded §9 table (every cell, to half its last printed digit; 1M state 3.504 GB printed as '4 GB/yr')")


def show(title, tx_b, state_b):
    print(f"\n{title}   (transaction {tx_b:,} B, state {state_b} B per transaction)")
    print(f"{'wallets':>8} {'tx/s':>7} {'tx/block':>9} {'block MB':>9} {'Mbit/s':>8} {'cores':>6} {'state/yr':>10}")
    for r in rows(tx_b, state_b):
        st = f"{r['state_gb'] / 1000:.1f} TB" if r["state_gb"] >= 1000 else f"{r['state_gb']:.1f} GB"
        print(f"{r['label']:>8} {r['tps']:>7.2f} {r['per_block']:>9,.0f} {r['block_mb']:>9.1f} {r['mbit']:>8.2f} {r['cores']:>6.2f} {st:>10}")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--best-us", type=float, default=BEST_US, help="measured microseconds to scan one output, best case")
    ap.add_argument("--sustained-us", type=float, default=SUSTAINED_US, help="measured microseconds to scan one output, sustained")
    ap.add_argument("--full-best-us", type=float, default=FULL_BEST_US, help="the same, full trial decryption (no view tag), best case")
    ap.add_argument("--full-sustained-us", type=float, default=FULL_SUSTAINED_US, help="the same, full trial decryption (no view tag), sustained")
    a = ap.parse_args()

    old_tx = PROOF_B + OLD_REST_B
    new_tx = PROOF_B + NEW_REST_B
    try:
        check_old_table(old_tx, OLD_STATE_B)
    except AssertionError as e:
        sys.exit(f"throughput.py: the formulas no longer reproduce the old table: {e}")
    print("== The output record [MEASURED, README §1]")
    print(f"  commitment {COMMITMENT_B} + epk {EPK_B} + tag field {TAG_FIELD_B} + ciphertext {CT_B} = {OUTPUT_B} B; note encryption adds {OUTPUT_B - COMMITMENT_B} B an output")
    print("== The rest of the transaction [DERIVED]")
    print(f"  nullifier {NULLIFIER_B} + anchor root {ROOT_B} + epoch {EPOCH_B} + (city, owed, age) {ACCOUNTING_B} + fee {FEE_B} + {OUTPUTS_PER_TX} x {OUTPUT_B} = {NEW_REST_B} B   (was ~{OLD_REST_B} B, never itemised)")
    print(f"  kept once proofs are pruned: nullifier {NULLIFIER_B} + {OUTPUTS_PER_TX} x {OUTPUT_B} + accounting {ACCOUNTING_B} + fee {FEE_B} = {NEW_STATE_B} B   (was {OLD_STATE_B} B, ASSUMED)")

    show("BEFORE: design.md §9 as it stood (reproduces the recorded table)", old_tx, OLD_STATE_B)
    show("AFTER: the measured output record", new_tx, NEW_STATE_B)
    show("AFTER, with D-23's compressed points on the test circuit (superseded by the next table)", PROOF_B_COMPRESSED_2_14 + NEW_REST_B, NEW_STATE_B)
    show("DECIDED (D-33): circuits/payment's wire form, points compressed and no pairing object", PROOF_B_WIRE_PAYMENT + NEW_REST_B, NEW_STATE_B)

    print("\n== What moves [DERIVED]")
    print(f"  a transaction: {old_tx:,} -> {new_tx:,} B (+{new_tx - old_tx} B, +{100 * (new_tx / old_tx - 1):.2f}%); state per transaction {OLD_STATE_B} -> {NEW_STATE_B} B (+{100 * (NEW_STATE_B / OLD_STATE_B - 1):.1f}%)")
    print(f"  D-25: the price is per byte and unchanged at {FEE_PER_B}/B; a payment costs {new_tx * FEE_PER_B:,} atomic = {new_tx * FEE_PER_B / 1e9:.6f} AGC (was {old_tx * FEE_PER_B / 1e9:.6f})")
    blk = 1e9 / EPOCH_BLOCKS * new_tx
    print(f"  1B-wallet block {blk / 1e6:.1f} MB = {100 * blk / CAP_B:.1f}% of D-25's 2^29 B ceiling (was {100 * 1e9 / EPOCH_BLOCKS * old_tx / CAP_B:.1f}%)")
    print(f"  the encryption is {100 * OUTPUTS_PER_TX * (OUTPUT_B - COMMITMENT_B) / new_tx:.1f}% of a transaction")
    print(f"  D-18's <= 8 KB, counted as {BUDGET_B:,} B (D-23), with compressed points: 2^14 -> {PROOF_B_COMPRESSED_2_14 + NEW_REST_B:,} B, "
          f"2^15 -> {PROOF_B_COMPRESSED_2_15 + NEW_REST_B:,} B ({BUDGET_B - PROOF_B_COMPRESSED_2_15 - NEW_REST_B:+d} B to spare; was {BUDGET_B - PROOF_B_COMPRESSED_2_15 - OLD_REST_B:+d}), "
          f"2^16 -> {PROOF_B_COMPRESSED_2_16 + NEW_REST_B:,} B ({BUDGET_B - PROOF_B_COMPRESSED_2_16 - NEW_REST_B:+d} B)")

    def gb(b):
        return f"{b / 1e9:.2f} GB" if b >= 1e9 else f"{b / 1e6:.1f} MB"

    outs_of = lambda r: round(r["per_block"]) * OUTPUTS_PER_TX     # 2 outputs a transaction; coinbase and city-payout outputs excluded
    print(f"\n== What a wallet pays to find its own notes: every block, every output, one thread   [DERIVED from the MEASURED us an output]")
    print(f"   view-tag path {a.best_us:.1f} us (best) to {a.sustained_us:.1f} us (sustained); full trial decryption {a.full_best_us:.1f} to {a.full_sustained_us:.1f} us;")
    print(f"   {OUTPUTS_PER_TX} outputs a transaction (a payment and its change), the coinbase and city-payout outputs of a block are not counted")
    print(f"{'wallets':>8} {'outputs/block':>14} {'CPU s/block, tag':>18} {'% of a core':>13} {'core-min/day, tag':>19} {'core-min/day, full':>19} {'download/day, tag':>18} {'download/day, full':>19}")
    for r in rows(new_tx, NEW_STATE_B):
        outs = outs_of(r)
        cpu = [outs * u / 1e6 for u in (a.best_us, a.sustained_us)]
        cpu_full = [outs * u / 1e6 for u in (a.full_best_us, a.full_sustained_us)]
        dl_tag = tag_path_b(outs) * BLOCKS_PER_DAY
        dl_full = outs * FULL_TRIAL_B * BLOCKS_PER_DAY
        print(f"{r['label']:>8} {outs:>14,} {cpu[0]:>8.2f} - {cpu[1]:>6.2f} {100 * cpu[0] / BLOCK_S:>5.1f} - {100 * cpu[1] / BLOCK_S:>4.1f}% "
              f"{cpu[0] * BLOCKS_PER_DAY / 60:>8.1f} - {cpu[1] * BLOCKS_PER_DAY / 60:>7.1f} {cpu_full[0] * BLOCKS_PER_DAY / 60:>8.1f} - {cpu_full[1] * BLOCKS_PER_DAY / 60:>7.1f} "
              f"{gb(dl_tag):>18} {gb(dl_full):>19}")
    print(f"  download: the tag path fetches {TAG_PATH_B} B an output (epk + tag byte) and {CT_B} B more for the ~1/256 that pass the tag; full trial decryption fetches {FULL_TRIAL_B} B (epk + ciphertext).")
    print("  neither counts the 32-byte commitment a wallet needs to keep its own Merkle paths, which both modes need, so the difference between them stands.")
    outs_1b = outs_of(next(r for r in rows(new_tx, NEW_STATE_B) if r["label"] == "1B"))
    d_tag = tag_path_b(outs_1b) * BLOCKS_PER_DAY
    d_full = outs_1b * FULL_TRIAL_B * BLOCKS_PER_DAY
    h = lambda us: outs_1b * us / 1e6 * BLOCKS_PER_DAY / 3600
    print(f"  at 1B wallets: view tag {h(a.best_us):.2f}-{h(a.sustained_us):.2f} core-hours and {gb(d_tag)} a day; without it {h(a.full_best_us):.2f}-{h(a.full_sustained_us):.2f} core-hours "
          f"and {gb(d_full)} a day.")
    print(f"  D-17 derived ~2 minutes and ~96 MB with the tag, ~3.7 hours and ~7.6 GB without. The tag changes CPU by ~1% and DOWNLOAD by {100 * (1 - d_tag / d_full):.0f}%: "
          f"{d_full / d_tag:.1f}x less.")

    print("\n== The worst a single party can impose on every wallet, with no real use   [DERIVED; the width rule is D-25 and D-30]")
    ceil_tx = CAP_B // new_tx
    ceil_outs = ceil_tx * OUTPUTS_PER_TX
    lo, hi = (ceil_outs * u / 1e6 for u in (a.best_us, a.sustained_us))
    print(f"  D-25's hard ceiling {CAP_B:,} B / {new_tx:,} B a transaction = {ceil_tx:,} transactions = {ceil_outs:,} outputs a block")
    print(f"  x {a.best_us:.1f}-{a.sustained_us:.1f} us = {lo:.1f}-{hi:.1f} CPU s a block x {BLOCKS_PER_DAY} blocks = {lo * BLOCKS_PER_DAY / 3600:.2f}-{hi * BLOCKS_PER_DAY / 3600:.2f} core-hours a day, "
          f"{gb(tag_path_b(ceil_outs) * BLOCKS_PER_DAY)} a day (tag path) per wallet")
    floor_outs = (300_000 // new_tx) * OUTPUTS_PER_TX
    print(f"  the working width starts at D-30's 300,000 B floor = {300_000 // new_tx} transactions = {floor_outs} outputs a block = {floor_outs * a.sustained_us / 1e6 * BLOCKS_PER_DAY / 60:.1f} core-minutes a day at most;")
    for label, mb in (("6 MB (D-30 item 2: a majority pool on day 1)", 6), ("85 MB (D-30 item 2: after a year)", 85)):
        o = (mb * 1_000_000 // new_tx) * OUTPUTS_PER_TX
        print(f"  {label}: {o:,} outputs a block = {o * a.best_us / 1e6 * BLOCKS_PER_DAY / 60:.0f}-{o * a.sustained_us / 1e6 * BLOCKS_PER_DAY / 60:.0f} core-minutes a day")

    print("\n== Catching up: a wallet that was offline for, or is restored from seed after, one year of blocks   [DERIVED]")
    for label, wallets in (("100M", 1e8), ("1B", 1e9)):
        outs_y = round(wallets / EPOCH_BLOCKS) * OUTPUTS_PER_TX * BLOCKS_PER_DAY * 365
        print(f"  {label:>4}: {outs_y:,} outputs = {outs_y * a.best_us / 1e6 / 3600:,.0f}-{outs_y * a.sustained_us / 1e6 / 3600:,.0f} core-hours and {gb(tag_path_b(outs_y))} (tag path); "
              f"{gb(outs_y * FULL_TRIAL_B)} without the tag")
    o100 = outs_of(next(r for r in rows(new_tx, NEW_STATE_B) if r["label"] == "100M"))
    print(f"  a month of the tag path at 100M wallets: {gb(tag_path_b(o100) * BLOCKS_PER_DAY * 30)} (mobile data)")

if __name__ == "__main__":
    main()
