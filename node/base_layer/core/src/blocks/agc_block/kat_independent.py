#!/usr/bin/env python3
# Story 2.6a: an independent re-derivation of the known-answer vectors pinned in tests.rs (KAT_*), by an implementation
# that shares no code with the node: Python's `hashlib.blake2b` and `struct`. It writes out, by hand, the encodings the
# doc of `body_root_for_network` (mod.rs) and the layout table of `validation/payment/wire_pair.rs` document: tari_crypto's
# domain-separation tag, the body root (D-86: a chain of the payments' transaction ids, then, Story 2.18, one root per extension
# list: awards, stage actions, cancellations, then (Story 8.7d) the Foundation's payments, then (Story 10.2) the term decision's items, then (Story 14.8a)
# the two-input payments' ids-based root), the extension lists' wire bytes and roots, the mining hash, the header hash, the
# transaction ids (one-input and, Story 14.8a, two-input), and the localnet genesis.
#
#   python3 kat_independent.py           print the vectors
#   python3 kat_independent.py --check   compare them with the KAT_* constants in tests.rs; exit 1 on any difference
#                                        (run by the suite: `agc_block_the_independent_python_derivation_...`)
#
# If a vector moves, an encoding or a label changed, which is a fork: change tests.rs only on purpose (D-41).
import os
import re
import hashlib, struct
DOMAIN = b"com.tari.base_layer.core.blocks"
NET = {"mainnet": 0xA5, "testnet": 0x14, "localnet": 0x29}
def h(label, net):
    full = f"{label}.n{NET[net]}".encode()
    d = hashlib.blake2b(digest_size=32)
    d.update(struct.pack("<Q", len(DOMAIN) + len(b".v0.") + len(full)))  # the tag: domain, ".v0.", label
    d.update(DOMAIN); d.update(b".v0."); d.update(full)
    return d
def trailer(n):
    # Story 24.7a: the 800 B handshake trailer of `kat_trailer(n)` in tests.rs: byte i = i * 13 + n + (i >> 8), mod 256.
    return bytes(((i * 13) + n + (i >> 8)) & 255 for i in range(800))
def pay(n):
    # Story 24.7a (D-904): the pair-key payment of `kat_payment(n)`: out0/out1, no age, no epk, a 40 B ciphertext and a 4 B tag per output; payment 1 is FLAG 1 (the trailer).
    ct0 = bytes(((i * 3) + n) & 255 for i in range(40))
    ct1 = bytes(((i * 5) + n) & 255 for i in range(40))
    return dict(root=bytes([1 + n]) * 32, epoch=7 + n, city=12345 + n, fee=2000000 + n, owed=555,
        nullifier=bytes([0x10 + n]) * 32, out0=bytes([0x20 + n]) * 32, out1=bytes([0x28 + n]) * 32,
        ct0=ct0, tag0=bytes([0x66 + n]) * 4, ct1=ct1, tag1=bytes([0x88 - n]) * 4, trailer=trailer(n) if n == 1 else None)
def carried(p):
    # The flag (1 iff a trailer), the two ciphertexts and tags, then the trailer: `PairCarried::write`.
    t = p["trailer"]
    return bytes([0 if t is None else 1]) + p["ct0"] + p["tag0"] + p["ct1"] + p["tag1"] + (b"" if t is None else t)
def statement(p):
    return (p["root"] + p["nullifier"] + p["out0"] + p["out1"] + struct.pack("<I", p["epoch"])
        + struct.pack("<H", p["city"]) + struct.pack("<Q", p["fee"]) + struct.pack("<Q", p["owed"]) + carried(p))
def pay2():
    # Story 14.8a (Story 24.7a: the pair-key shape): the two-input payment of `kat_block` (`kat_two_input` in tests.rs), flag 0, by hand from wire_pair.rs's layout (793 B, 281 before the proof).
    return dict(root=bytes([0x03]) * 32, nf_a=bytes([0x14]) * 32, nf_b=bytes([0x15]) * 32, out0=bytes([0x24]) * 32,
        out1=bytes([0x2C]) * 32, epoch=9, city_a=23456, owed_a=777, city_b=23457, owed_b=888, fee=2000000,
        ct0=bytes(((i * 7) + 1) & 255 for i in range(40)), tag0=bytes([0x6A]) * 4,
        ct1=bytes(((i * 11) + 2) & 255 for i in range(40)), tag1=bytes([0x8C]) * 4, trailer=None)
def pay2_first():
    # Story 24.7a: the OTHER shape (`kat_two_input_first`): flag 1, the 800 B trailer (1,593 B).
    return dict(root=bytes([0x04]) * 32, nf_a=bytes([0x16]) * 32, nf_b=bytes([0x17]) * 32, out0=bytes([0x25]) * 32,
        out1=bytes([0x2D]) * 32, epoch=10, city_a=23458, owed_a=779, city_b=23459, owed_b=889, fee=2000001,
        ct0=bytes(((i * 17) + 3) & 255 for i in range(40)), tag0=bytes([0x6B]) * 4,
        ct1=bytes(((i * 19) + 4) & 255 for i in range(40)), tag1=bytes([0x8D]) * 4, trailer=trailer(2))
def statement2(p):
    return (p["root"] + p["nf_a"] + p["nf_b"] + p["out0"] + p["out1"] + struct.pack("<I", p["epoch"])
        + struct.pack("<H", p["city_a"]) + struct.pack("<Q", p["owed_a"])
        + struct.pack("<H", p["city_b"]) + struct.pack("<Q", p["owed_b"])
        + struct.pack("<Q", p["fee"]) + carried(p))
def list_root(label, net, items):
    # Story 2.18: one extension list's root = Blake2b under `agc_body.<label>` over the list's wire bytes (u32 LE count, then every
    # item), length-prefixed as a byte string is (u32 LE), exactly like a transaction id. An empty list hashes the preimage 04 00 00 00 || 00 00 00 00.
    buf = struct.pack("<I", len(items)) + b"".join(items)
    d = h(label, net); d.update(struct.pack("<I", len(buf))); d.update(buf); return d.digest()
def two_input_root(net, pays2):
    # Story 14.8a (D-813 item 1): the sixth root is built from TRANSACTION IDS (so a pruned record rebuilds it): u32 LE count, then each id, no length prefix.
    d = h("agc_body.two_input", net); d.update(struct.pack("<I", len(pays2)))
    for p in pays2:
        d.update(tx_id2(net, p))
    return d.digest()
def body_root(net, coinbase, pays, awards=(), stages=(), cancels=(), foundation=(), term=(), pays2=()):
    d = h("agc_body", net)
    d.update(struct.pack("<I", len(pays)))
    if coinbase is None: d.update(b"\x00")
    else: d.update(b"\x01" + coinbase[0] + coinbase[1])
    for p in pays:
        d.update(tx_id(net, p))   # D-86: the transaction id, which hashes the proof bytes too (not the statement bytes alone)
    d.update(list_root("agc_body.awards", net, list(awards)))
    d.update(list_root("agc_body.stage_actions", net, list(stages)))
    d.update(list_root("agc_body.cancels", net, list(cancels)))
    d.update(list_root("agc_body.foundation", net, list(foundation)))   # Story 8.7d (D-206): the FOURTH list, appended at the end
    d.update(list_root("agc_body.term", net, list(term)))               # Story 10.2 (D-215): the FIFTH list, appended after it
    d.update(two_input_root(net, list(pays2)))                          # Story 14.8a (D-813): the SIXTH root, ids-based, appended LAST
    return d.digest()
# the items, by hand: every integer little-endian (items.rs). Values mirror `kat_award` / `kat_cancel` / `kat_sync` / `kat_release`.
SIG = 7920  # Story 23.3 (D-844): a city's award and cancellation carry the hybrid signature, `CITY_SIGNATURE_BYTES`; Story 23.4: the Foundation's too
def award(n):
    schedule = [2500, 5000, 10000] if n == 0 else [10000]
    return (bytes([0x30 + n]) * 32 + struct.pack("<I", 1000 + n) + (5_000_000_000 + n).to_bytes(16, "little") + struct.pack("<I", 6 + n)
        + bytes([0x40 + n]) * 32 + bytes([len(schedule)]) + b"".join(struct.pack("<H", b) for b in schedule) + bytes([0x50 + n]) * SIG)
def cancel():
    return bytes([0x60]) * 32 + struct.pack("<I", 77) + bytes([0x40]) * 32 + bytes([0x70]) * SIG
def sync():
    return b"\x00" + bytes([0x80]) * 32 + bytes([0x81]) * 32 + bytes([0x82]) * 32 + bytes([0x85]) * 64
def release():
    return b"\x01" + bytes([0x83]) * 32 + bytes([0x84]) * 32 + struct.pack("<H", 5000)
def foundation_payment():
    # Story 8.7d: one Foundation payment by hand (items.rs, every integer little-endian). Mirrors `kat_foundation`.
    purpose = b"Lagos translation of the wallet guide"
    return (struct.pack("<Q", 3) + struct.pack("<Q", 5_000_000_000) + bytes([0x90]) * 32 + bytes([0x91]) * 32
        + struct.pack("<H", len(purpose)) + purpose + struct.pack("<Q", 123_456) + struct.pack("<Q", 1_000_000) + struct.pack("<H", 1)
        + struct.pack("<I", 0) + bytes([0x92]) * SIG)
def term_seal():
    # Story 10.2: a term-decision seal by hand (`foundation/term.rs`, every integer little-endian). Mirrors `kat_term_seal`.
    removals = [(7, 3, b"no outflow in the term"), (9, 1, b"dormant")]
    out = b"\x00" + struct.pack("<I", 300) + struct.pack("<I", 2) + struct.pack("<I", 1) + bytes([0xA0]) * 32 + struct.pack("<Q", 307_000_000_000_000_000)
    out += struct.pack("<H", len(removals))
    for city, code, text in removals:
        out += struct.pack("<I", city) + struct.pack("<H", code) + struct.pack("<H", len(text)) + text
    return out + struct.pack("<H", 1) + struct.pack("<I", 0) + bytes([0xA1]) * SIG
def term_chunk():
    # Story 10.2: a term-decision chunk by hand: a rate entry and an addition, and a path of two hashes. Mirrors `kat_term_chunk`.
    rate = b"\x00" + struct.pack("<I", 4) + struct.pack("<Q", 1_000_000_000)
    add = b"\x01" + struct.pack("<I", 40_000) + bytes([2]) + struct.pack("<Q", 5) + bytes([0xA2]) * 64
    return b"\x01" + struct.pack("<I", 300) + struct.pack("<I", 0) + struct.pack("<H", 2) + rate + add + bytes([2]) + bytes([0xA3]) * 32 + bytes([0xA4]) * 32
def tx_id(net, p):
    proof = bytearray(512)   # `kat_proof`: G1's generator, compressed, in each of the nine point slots; every scalar zero
    for o in (0, 32, 64, 96, 128, 160, 192, 224, 448):
        proof[o] = 0x80
        proof[o + 31] = 1
    wire = statement(p) + bytes(proof)
    assert len(wire) == (751 if p["trailer"] is None else 1551)
    # Story 13.9 (Q-C40): H(domain || H(statement) || H(proof)); each inner hash is plain blake2b-256, the two digests carry no length prefix. The proof is the last 512 B.
    plain = lambda b: hashlib.blake2b(b, digest_size=32).digest()
    d = h("agc_transaction", net); d.update(plain(wire[:-512])); d.update(plain(wire[-512:])); return d.digest()
def kat_proof():
    proof = bytearray(512)
    for o in (0, 32, 64, 96, 128, 160, 192, 224, 448):
        proof[o] = 0x80
        proof[o + 31] = 1
    return bytes(proof)
def tx_id2(net, p):
    # Story 14.8a: the two-input id: H("agc_transaction.two_input" || H(statement) || H(proof)), the proof the last 512 B.
    wire = statement2(p) + kat_proof()
    assert len(wire) == (793 if p["trailer"] is None else 1593)
    plain = lambda b: hashlib.blake2b(b, digest_size=32).digest()
    d = h("agc_transaction.two_input", net); d.update(plain(wire[:-512])); d.update(plain(wire[-512:])); return d.digest()
net = "localnet"
cb = (bytes([0x0C]) * 32, bytes([0xCB]) * 32)
pays = [pay(0), pay(1)]
awards = [award(0), award(1)]; stages = [sync(), release()]; cancels = [cancel()]; foundation = [foundation_payment()]; term = [term_seal(), term_chunk()]
pays2 = [pay2(), pay2_first()]
br = body_root(net, cb, pays, awards, stages, cancels, foundation, term, pays2)
pow_bytes = b"\x00" + struct.pack("<I", len(b"agc-kat")) + b"agc-kat"
def mining(net):
    d = h("agc_block_header.mining", net)
    d.update(struct.pack("<H", 0) + struct.pack("<Q", 5) + bytes([0xAA]) * 32 + struct.pack("<Q", 1790000600) + bytes([0x05]) * 32 + br)
    return d.digest()
mh = mining(net)
# Story 15.1 (DW-107): the header hash chains H(pow_data) (label agc_block_header.pow_data; pow_data is length-prefixed u32 LE), not the raw bytes.
d = h("agc_block_header.pow_data", net); d.update(struct.pack("<I", len(b"agc-kat")) + b"agc-kat"); pdd = d.digest()
d = h("agc_block_header", net); d.update(mh + b"\x00" + pdd + struct.pack("<Q", 42)); hh = d.digest()
out = {}
out["KAT_BODY_ROOT"] = "0x" + br.hex()
out["KAT_MINING_HASH"] = "0x" + mh.hex()
out["KAT_HEADER_HASH"] = "0x" + hh.hex()
out["KAT_POW_DATA_DIGEST"] = "0x" + pdd.hex()
out["KAT_TX_ID_0"] = "0x" + tx_id(net, pays[0]).hex()
out["KAT_TX_ID_1"] = "0x" + tx_id(net, pays[1]).hex()
out["KAT_AWARDS_ROOT"] = "0x" + list_root("agc_body.awards", net, awards).hex()
out["KAT_STAGE_ACTIONS_ROOT"] = "0x" + list_root("agc_body.stage_actions", net, stages).hex()
out["KAT_CANCELS_ROOT"] = "0x" + list_root("agc_body.cancels", net, cancels).hex()
out["KAT_FOUNDATION_ROOT"] = "0x" + list_root("agc_body.foundation", net, foundation).hex()
out["KAT_TERM_ROOT"] = "0x" + list_root("agc_body.term", net, term).hex()
out["KAT_EMPTY_TERM_ROOT_LOCALNET"] = "0x" + list_root("agc_body.term", "localnet", []).hex()
out["KAT_TWO_INPUT_ROOT"] = "0x" + two_input_root(net, pays2).hex()
out["KAT_EMPTY_TWO_INPUT_ROOT_LOCALNET"] = "0x" + two_input_root("localnet", []).hex()
out["KAT_TX_ID_TWO_INPUT_0"] = "0x" + tx_id2(net, pays2[0]).hex()
out["KAT_EMPTY_FOUNDATION_ROOT_LOCALNET"] = "0x" + list_root("agc_body.foundation", "localnet", []).hex()
out["KAT_EMPTY_AWARDS_ROOT_LOCALNET"] = "0x" + list_root("agc_body.awards", "localnet", []).hex()
out["KAT_EMPTY_STAGE_ACTIONS_ROOT_LOCALNET"] = "0x" + list_root("agc_body.stage_actions", "localnet", []).hex()
out["KAT_EMPTY_CANCELS_ROOT_LOCALNET"] = "0x" + list_root("agc_body.cancels", "localnet", []).hex()
out["KAT_EMPTY_BODY_ROOT_LOCALNET"] = "0x" + body_root("localnet", None, []).hex()
out["KAT_EMPTY_BODY_ROOT_MAINNET"] = "0x" + body_root("mainnet", None, []).hex()
# the localnet genesis: version 0, height 0, prev zero, timestamp of 18 Sep 2026 08:00 +0200, the genesis note root (Story 16.38: the depth-40 root of a tree holding the network's first leaf alone), empty body_root
import datetime
ts = int(datetime.datetime(2026, 9, 18, 6, 0, 0, tzinfo=datetime.timezone.utc).timestamp())
# Story 16.38 (D-824 section 1): Poseidon2 is not re-implemented in this script, so the root is PINNED (the empty tree's was, too); the Rust tests derive it twice,
# once by hand and once through an independently built `NoteTree`, and `genesis/MANIFEST.derived` carries it. It was 1076d36b...04f5cfba (the empty tree's).
# Story 17.23 (D-829 A7): the manifest gained `launch.nonce`, so G0 and this root moved (it was 2b02fb88...789918). Story 17.19 (D-829 A5): the manifest gained FOUNDATION_PAYMENT_MAX_EXPIRY_BLOCKS, so they moved again (it was 109bc053...875c42).
# Story 17.16 (D-829 A3): two mechanisms.md section 2 values moved, so they moved again (it was 048ea90a...39a683).
# Story 17.24 (D-828, DW-897): the manifest gained the `constant.*` lines, so they moved again (it was 04751bc9...38dfa5).
# Story 1.26 (D-843): the roster, the permutation, CITY_ACCRUAL_CEILING and the allocation lines moved the manifest, so they moved again (it was 0c4ee2c7...cc4127).
# Story 23.4 (the Foundation signer is hybrid; MAX_SIGNERS and MAX_FOUNDATION_SIGNATURES) again (it was 159ffd22...8f79f1).
# Story 23.5 (the founder checkpoint key is hybrid; MAX_CHECKPOINT_SIGNATURES and the checkpoint sizes) again (it was 2699c7b6...837541).
# Story 23.7 (the manifest names k1's widths and the one founder signature of a re-key) again (it was 0fb749ab...04c924).
# Story 24.7a P6 (the pair-key cutover moved the manifest) again (it was 1ee381a8...dca016).
# Story 19.3 (the rise cap's constant and Story 19.2c's per-height RandomX entry moved the manifest) again (it was 1ef8b314...53877a).
# Story 26.2 (the manifest gained the rule lines) again (it was 03c25eac...5e4c0c).
# Story 26.9 (the manifest gained the known-answer lines) again (it was 19aeb8a0...1e434c).
# Story 26.10 (the manifest gained the block order lines) again (it was 08474400...c6ba6f).
# Story 26.10, the second reading (more known-answer lines) again (it was 12d5463f...6cca8c).
# Story 26.10, the Foundation payment moved to the boundary block again (it was 1a6b5e02...192cd8).
# AIP-0001 and AIP-0002 (the stamp rule and the age of a RandomX key) moved it again (it was 2d5f4c2a...eba7ab).
note_root = bytes.fromhex("2aca7b61dcad8f5da164a2726ac67223bcefcff065ce3d10fef2112c13f226b1")
ebr = body_root("localnet", None, [])
d = h("agc_block_header.mining", "localnet")
d.update(struct.pack("<H", 0) + struct.pack("<Q", 0) + bytes(32) + struct.pack("<Q", ts) + note_root + ebr); gm = d.digest()
# Story 7.4a (D-215 item 5): the not-before text is followed by the 32-byte sha256 of genesis/MANIFEST.localnet.inputs (the genesis-frozen inputs),
# so G moves whenever an input does. Re-derived here from the committed file, by hashlib alone.
manifest = open(os.path.join(os.path.dirname(os.path.abspath(__file__)), *[".."] * 6, "genesis", "MANIFEST.localnet.inputs"), "rb").read()
pd = b"AggoraCoin localnet: a throwaway chain for development; this genesis allocates nothing, like every other AGC network." + hashlib.sha256(manifest).digest()
d = h("agc_block_header.pow_data", "localnet"); d.update(struct.pack("<I", len(pd)) + pd); gpd = d.digest()
d = h("agc_block_header", "localnet"); d.update(gm + b"\x00" + gpd + struct.pack("<Q", 0))
out["KAT_GENESIS_HASH_LOCALNET"] = "0x" + d.digest().hex()

import os, sys
if "--check" in sys.argv:
    text = open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "tests.rs")).read()
    bad = 0
    for name, value in out.items():
        m = re.search(r'const ' + name + r': &str = "(0x[0-9a-f]+)";', text)
        if not m or m.group(1) != value:
            print(f"MISMATCH {name}: tests.rs has {m.group(1) if m else None}, independently derived {value}"); bad = 1
    print("all %d vectors agree with tests.rs" % len(out) if not bad else "vectors DISAGREE")
    sys.exit(bad)
for name, value in out.items():
    print(name, value)
