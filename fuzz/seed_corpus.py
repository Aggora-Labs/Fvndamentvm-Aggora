#!/usr/bin/env python3
"""Story 16.13 (T2, T4, T5): the deterministic seed corpus of the fuzzers.

The same repository gives byte-identical seeds: nothing here reads a clock or a random source. Every file is `fuzz/seeds/<target>/py-<name>` (this script) or
`rs-<name>` (`examples/make_seeds.rs`, the seeds that need the node's own types).

  python3 seed_corpus.py              write the py-* seeds (fuzz/run.sh gives libFuzzer fuzz/fuzz/corpus/<target>/ to grow and seeds/<target>/ to read)
  python3 seed_corpus.py --check      fail if a py-* seed differs from what this script makes, is missing, or is stale (a file nobody makes)
  python3 seed_corpus.py --check --rust   also run `cargo run --release --example make_seeds -- --check`

The seeds are real payments (`plonk-verifier/corpus/payments.txt`, `payments2.txt`, committed, pinned by sha256), the committed verification keys, and the edge lengths
the story names (empty, one byte, the minimum, the maximum, one over) for each fixed-size decoder. A seed is a starting point for the fuzzer, never an oracle.
"""
import hashlib
import json
import os
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
SEEDS = os.path.join(HERE, "seeds")
CORPUS = os.path.join(HERE, "fuzz", "corpus")

R_BE = bytes.fromhex("30644e72e131a029b85045b68181585d2833e84879b9709143e1f593f0000001")  # the BN254 scalar modulus, big-endian


def corpus_lines(name, prefix):
    out = []
    with open(os.path.join(ROOT, "plonk-verifier", "corpus", name)) as f:
        for line in f:
            if line.startswith(prefix):
                parts = line.split()
                out.append((parts[1], bytes.fromhex(parts[2].split(":")[0])))
    return out


def varint(n):
    out = bytearray()
    while True:
        b = n & 0x7F
        n >>= 7
        if n:
            out.append(b | 0x80)
        else:
            out.append(b)
            return bytes(out)


def f_varint(tag, n):
    return varint(tag << 3) + varint(n) if n else b""


def f_bytes(tag, b):
    return varint(tag << 3 | 2) + varint(len(b)) + b


def base58(data):
    digits = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz"
    n, out = int.from_bytes(data, "big"), ""
    while n:
        n, r = divmod(n, 58)
        out = digits[r] + out
    return "1" * (len(data) - len(data.lstrip(b"\x00"))) + out


def pair_address(version, pk, pk_d, ek):
    """Story 24.7: `base58(version | pk | pk_d | ek | sha256d[0..4])`, as bytes of text."""
    body = bytes([version]) + pk + pk_d + ek
    return base58(body + hashlib.sha256(hashlib.sha256(body).digest()).digest()[:4]).encode()


def be32(s):
    return s.to_bytes(4, "big")


def ssh_string(b):
    return be32(len(b)) + b


def openssh_key(seed, public):
    """An unencrypted OpenSSH ed25519 key file for the ARBITRARY seed given (never a real key: the 'public' half is not even derived from it)."""
    blob = ssh_string(b"ssh-ed25519") + ssh_string(public)
    private = be32(0x01020304) * 2 + ssh_string(b"ssh-ed25519") + ssh_string(public) + ssh_string(seed + public) + ssh_string(b"fuzz seed")
    pad = (-len(private)) % 8
    private += bytes(range(1, pad + 1))
    raw = b"openssh-key-v1\0" + ssh_string(b"none") + ssh_string(b"none") + ssh_string(b"") + be32(1) + ssh_string(blob) + ssh_string(private)
    import base64

    b64 = base64.b64encode(raw).decode()
    lines = [b64[i : i + 70] for i in range(0, len(b64), 70)]
    return ("-----BEGIN OPENSSH PRIVATE KEY-----\n" + "\n".join(lines) + "\n-----END OPENSSH PRIVATE KEY-----\n").encode()


def evidence_hash(label, data):
    """The node's domain-separated Blake2b-256 on LocalNet (wire byte 0x29), as `wallet/src/evidence.rs` makes it."""
    domain = b"com.tari.base_layer.core.blocks"
    label = f"{label}.n{0x29}".encode()
    tag = domain + b".v0." + label
    return hashlib.blake2b(len(tag).to_bytes(8, "little") + tag + data, digest_size=32).digest()


def stripped_header_evidence():
    """Fields 6, 7, 11 and 13 of a status reply: a block with no coinbase and no payment, its header in the stripped form."""
    list_roots = bytes([9]) * 160
    two_input_root = evidence_hash("agc_body.two_input", bytes(4))
    body_root = evidence_hash("agc_body", bytes(4) + b"\x00" + list_roots + two_input_root)
    fields = (0).to_bytes(2, "little") + (5).to_bytes(8, "little") + bytes([1]) * 32 + (2).to_bytes(8, "little") + bytes([3]) * 32 + body_root
    pow_algo, pow_digest, nonce = b"\x02", bytes([7]) * 32, (11).to_bytes(8, "little")
    header = fields + pow_algo + pow_digest + nonce
    assert len(header) == 155, "the stripped header"
    mining = evidence_hash("agc_block_header.mining", fields)
    block_hash = evidence_hash("agc_block_header", mining + pow_algo + pow_digest + nonce)
    return f_bytes(6, block_hash) + f_bytes(7, header) + f_bytes(11, list_roots) + f_varint(13, 2)


def edges(minimum, maximum=None):
    """The story's edge lengths: empty, one byte, exactly the minimum, one under it, exactly the maximum, one over."""
    maximum = minimum if maximum is None else maximum
    out = {"empty": b"", "one-byte-zero": b"\x00", "one-byte-reserved": b"\x31"}
    out[f"min-{minimum}-zeros"] = bytes(minimum)
    out[f"min-minus-one-{minimum - 1}-zeros"] = bytes(minimum - 1)
    out[f"max-plus-one-{maximum + 1}-zeros"] = bytes(maximum + 1)
    out[f"min-{minimum}-ff"] = b"\xff" * minimum
    return out


def build():
    seeds = {}  # (target, name) -> bytes

    def put(target, name, data):
        seeds[(target, "py-" + name)] = data

    wires = corpus_lines("payments.txt", "payment ")
    wires2 = corpus_lines("payments2.txt", "payment2 ")
    assert len(wires) == 12 and all(len(w) in (751, 1551) for _, w in wires), "payments.txt is 12 wires of 751 B (1,551 B with the handshake trailer; Story 24.7a)"
    assert len(wires2) == 4 and all(len(w) in (793, 1593) for _, w in wires2), "payments2.txt is 4 wires of 793 B (1,593 B with the trailer)"
    for i, (case, w) in enumerate(wires):
        put("payment_wire", f"wire-{i:02d}-{case}", w)
        put("payment_statement", f"statement-{i:02d}-{case}", w[:-512])
        put("proof", f"proof-{i:02d}-{case}", w[-512:])
        put("public_inputs", f"fixed-prefix-{i:02d}-{case}", w[:160] + bytes(160))
    for i, (case, w) in enumerate(wires2):
        put("two_input_wire", f"wire-{i:02d}-{case}", w)
        put("two_input_statement", f"statement-{i:02d}-{case}", w[:-512])
        put("proof", f"proof2-{i:02d}-{case}", w[-512:])
    first = wires[0][1]  # the first case, "valid": 751 B, flag 0
    put("payment_wire", "wire-minus-one-750", first[:750])
    put("payment_wire", "wire-plus-one-752", first + b"\x00")
    put("payment_wire", "wire-reserved-byte0-31", b"\x31" + first[1:])
    put("payment_statement", "statement-minus-one-238", first[:238])
    put("payment_statement", "statement-plus-one-240", first[:240])
    for target, minimum, maximum in [
        ("payment_wire", 751, 1551),
        ("payment_statement", 239, 1039),
        ("two_input_wire", 793, 1593),
        ("two_input_statement", 281, 1081),
        ("proof", 512, 512),
        ("checkpoint", 41, 41 + 4 * 7984),
        ("items_lists", 20, 20),
        ("block", 1, 1),
        ("key_file", 64, 64),
    ]:
        for name, data in edges(minimum, maximum).items():
            put(target, "edge-" + name, data)
    # The public inputs (Story 24.7a: ten words one-input, thirteen two-input): ten words of zero, ten words equal to r (not canonical), ten of ff, and r - 1 (the largest canonical word).
    put("public_inputs", "ten-zero-words", bytes(10 * 32))
    put("public_inputs", "ten-words-r", R_BE * 10)
    put("public_inputs", "thirteen-words-r-minus-one", (R_BE[:-1] + b"\x00") * 13)
    put("public_inputs", "ten-ff-words", b"\xff" * (10 * 32))
    # The verifying keys (public data, 34,344 B each: the two the node compiles in).
    for name in ("agc_payment.vk", "agc_payment2.vk"):
        with open(os.path.join(ROOT, "circuits", "plonk", "vk", name), "rb") as f:
            put("vk", name.replace(".", "-"), f.read())
    # Checkpoints (decode-only shapes: the signatures are arbitrary bytes, as the wire form does not check them).
    h = (1000).to_bytes(8, "little") + bytes([0x11]) * 32
    # Story 23.5 (D-844, D-846): a signer is a 64-byte hybrid key and a 7,920-byte hybrid signature, and a checkpoint carries at most four.
    signer = bytes([0x22]) * 64 + bytes([0x33]) * 7920
    put("checkpoint", "zero-signatures", h + b"\x00")
    put("checkpoint", "one-signature", h + b"\x01" + signer)
    put("checkpoint", "four-signatures", h + b"\x04" + signer * 4)
    put("checkpoint", "five-signatures", h + b"\x05" + signer * 5)
    # Key files: an ARBITRARY hex seed and an arbitrary OpenSSH-format file (never a real key; nothing under Public_keys/).
    put("key_file", "hex-seed", ("ab" * 32 + "\n").encode())
    put("key_file", "hex-seed-uppercase", ("AB" * 32).encode())
    put("key_file", "openssh-arbitrary", openssh_key(bytes(range(32)), bytes(range(32, 64))))
    put("key_file", "openssh-header-only", b"-----BEGIN OPENSSH PRIVATE KEY-----\n-----END OPENSSH PRIVATE KEY-----\n")
    put("key_file", "not-a-key", b"hello\n")
    # Story 23.6: the clear hybrid form, the sealed store's two versions (the sealed bytes are filler: only the header is judged without a passphrase) and the public file.
    put("key_file", "hex-hybrid-160", ("ab" * 80 + "\n").encode())
    def store(version, sealed, memory=262144, passes=3, lanes=1):
        return b"AGCKSTOR" + bytes([version]) + be32(memory) + be32(passes) + be32(lanes) + bytes([0x11]) * 16 + bytes([0x22]) * 12 + bytes([0x33]) * sealed
    put("key_file", "store-v1", store(1, 80))
    put("key_file", "store-v2", store(2, 161))
    put("key_file", "store-v2-minus-one", store(2, 160))
    put("key_file", "store-v2-plus-one", store(2, 162))
    put("key_file", "store-v2-weak-cost", store(2, 161, memory=8, passes=1))
    put("key_file", "store-v2-huge-cost", store(2, 161, memory=0xFFFFFFFF, passes=0xFFFFFFFF, lanes=0xFFFFFFFF))
    put("key_file", "store-unknown-version", store(3, 161))
    put("key_file", "store-magic-only", b"AGCKSTOR")
    # The Ed25519 half is the throwaway test key's point (a real point, so the accept branch is reached); never a real authority key.
    ed = "6a13c874d92f48ee8eb2bd843c46dac9d9d5ec6896aa586a1514c2ba664d6862"
    slh = "5a" * 32
    put("key_file", "public-hybrid", f"agc-hybrid-v1 {ed} {slh} foundation fuzz seed\n".encode())
    put("key_file", "public-hybrid-no-newline", f"agc-hybrid-v1 {ed} {slh} unnamed fuzz".encode())
    put("key_file", "public-hybrid-zero-slh", f"agc-hybrid-v1 {ed} {'00' * 32} founder fuzz\n".encode())
    put("key_file", "public-hybrid-uppercase", f"agc-hybrid-v1 {ed.upper()} {slh} city fuzz\n".encode())
    put("key_file", "public-ssh-ed25519", b"ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIGoTyHTZL0jujrK9hDxG2snZ1exolqpYahUUwrpmTWhi fuzz seed\n")
    # Relay and items: the empty five lists.
    put("items_lists", "twenty-zero-bytes", bytes(20))
    put("items_lists", "twenty-four-zero-bytes", bytes(24))
    # The wallet's readers: the first bytes are what the wallet knew when it asked (see check_wallet_*), then the node's reply as protobuf.
    status = f_varint(1, 2) + f_varint(2, 5) + f_varint(3, 20) + f_varint(4, 6) + f_varint(5, 1)
    put("wallet_status", "included", status)
    put("wallet_status", "unknown-empty", b"")
    put("wallet_status", "included-above-tip", f_varint(1, 2) + f_varint(2, 50) + f_varint(3, 20))
    put("wallet_status", "unknown-state-9", f_varint(1, 9))
    # Story 21.8: an evidence with the 155 B stripped header (a pruning node, below its floor), self-consistent on LocalNet so that the header's second
    # form and both hashes are reached (position_list 2: no payment to place).
    put("wallet_status", "evidence-stripped-header", status + stripped_header_evidence())
    le = lambda n: n.to_bytes(8, "little")
    term_reply = f_varint(1, 1000) + f_varint(2, 100) + f_varint(3, 0) + f_varint(4, 300) + f_varint(5, 200)
    put("wallet_term", "no-seal", b"\x00" + bytes(4) + term_reply)
    put("wallet_term", "city-asked-empty", b"\x01" + (7).to_bytes(4, "little"))
    note = f_varint(1, 0) + f_bytes(2, bytes(32)) + f_varint(3, 5) + f_bytes(4, bytes(32)) + f_varint(5, 1) + f_bytes(6, bytes(32)) + f_bytes(7, bytes(32))
    block = f_varint(1, 10) + f_bytes(2, bytes(32)) + f_bytes(3, bytes(32)) + f_varint(4, 1) + f_varint(5, 0) + f_varint(6, 1) + f_bytes(7, note)
    notes_reply = f_varint(1, 20) + f_bytes(2, bytes(32)) + f_varint(3, 100) + f_bytes(4, block)
    put("wallet_public_notes", "one-block", le(10) + le(11) + notes_reply)
    put("wallet_public_notes", "empty-reply", le(0) + le(0))
    out = f_varint(1, 0) + f_bytes(2, bytes(32)) + f_varint(3, 1)
    eblock = f_varint(1, 10) + f_bytes(2, bytes(32)) + f_varint(3, 0) + f_varint(4, 1) + f_bytes(5, out)
    enc_reply = f_varint(1, 20) + f_bytes(2, bytes(32)) + f_varint(3, 100) + f_varint(4, 1000) + f_bytes(5, eblock) + f_varint(6, 11)
    put("wallet_encrypted_outputs", "one-block", le(10) + le(11) + enc_reply)
    put("wallet_encrypted_outputs", "empty-reply", le(0) + le(0))
    ct = f_varint(1, 0) + f_bytes(2, bytes(32)) + f_bytes(3, bytes(40))
    ct_reply = f_varint(1, 10) + f_bytes(2, bytes(32)) + f_varint(3, 64) + f_bytes(4, ct)
    put("wallet_ciphertexts", "one-position", le(10) + b"\x01" + (0).to_bytes(4, "little") + ct_reply)
    put("wallet_ciphertexts", "empty-reply", le(0) + b"\x00")
    put("wallet_epk", "compressed-no-y", b"\x00" + bytes([1]) + bytes(31) + bytes(32))
    put("wallet_epk", "served-y", b"\x01" + bytes([1]) + bytes(31) + bytes([2]) + bytes(31))
    put("wallet_epk", "all-ff", b"\x01" + b"\xff" * 64)
    # Story 24.7: the pair address (base58 text) and the 800 B handshake trailer (epk 32 B | ML-KEM-512 ciphertext 768 B). x = 1 is a Grumpkin point (the
    # generator's); the encapsulation key is NIST's first ML-KEM-512 keyGen vector, committed beside the wallet's tests.
    point = bytes([1]) + bytes(31)
    with open(os.path.join(ROOT, "wallet", "tests", "vectors", "ml-kem-512", "keyGen.expectedResults.json"), encoding="utf-8") as f:
        ek = bytes.fromhex(json.load(f)["testGroups"][0]["tests"][0]["ek"])
    for version, name in ((1, "main"), (2, "test"), (3, "local")):
        put("wallet_handshake", f"address-{name}", pair_address(version, bytes(31) + b"\x05", point, ek))
    put("wallet_handshake", "address-zero-ek", pair_address(1, bytes(32), point, bytes(800)))
    put("wallet_handshake", "address-ek-coefficient-over-q", pair_address(1, bytes(32), point, b"\xff\x0f" + bytes(798)))
    put("wallet_handshake", "address-unknown-version", pair_address(9, bytes(32), point, ek))
    put("wallet_handshake", "trailer-readable", point + bytes([7]) * 768)
    put("wallet_handshake", "trailer-epk-all-ff", b"\xff" * 32 + bytes(768))
    for name, data in edges(800).items():
        put("wallet_handshake", "edge-" + name, data)
    # Story 21.16: the fields Stories 16.6, 16.22 and 21.19 added, which the seeds above do not carry.
    put("wallet_status", "pending-this-payment", f_varint(1, 1) + f_varint(3, 20) + f_varint(4, 6) + f_varint(14, 1))
    put("wallet_status", "pending-another-conflict-seen", f_varint(1, 1) + f_varint(3, 20) + f_varint(14, 2) + f_varint(15, 1))
    placed = f_bytes(8, bytes([4]) * 64) + f_bytes(9, bytes([5]) * 32) + f_bytes(10, bytes([6]) * 64) + f_varint(12, 1)
    put("wallet_status", "evidence-ids-coinbase-position", status + stripped_header_evidence() + placed)
    spent = eblock + f_bytes(6, bytes([1]) * 32) + f_bytes(6, bytes([2]) * 32)
    spent_reply = f_varint(1, 20) + f_bytes(2, bytes(32)) + f_varint(3, 100) + f_varint(4, 1000) + f_bytes(5, spent) + f_varint(6, 11)
    put("wallet_encrypted_outputs", "one-block-with-nullifiers", le(10) + le(11) + spent_reply)
    # Story 21.16: the paged city counters. Each reply is behind its length (u16, little-endian); see check_wallet_city_counters.
    pages = lambda *replies: b"".join(len(r).to_bytes(2, "little") + r for r in replies)
    city = f_bytes(1, b"5") + f_bytes(2, b"0")
    capped = city + f_bytes(3, b"100") + f_bytes(4, b"7") + f_varint(5, 1) + f_varint(6, 3) + f_bytes(7, b"1000")
    head = lambda page, total, size, tip=20: f_varint(1, tip) + f_bytes(2, bytes([8]) * 32) + f_varint(3, total) + f_varint(4, size) + f_varint(5, page)
    first = head(0, 3, 2) + f_bytes(6, city) + f_bytes(6, capped)
    second = head(1, 3, 2) + f_bytes(6, city)
    put("wallet_city_counters", "two-pages", pages(first, second))
    put("wallet_city_counters", "one-page", pages(head(0, 1, 2) + f_bytes(6, capped)))
    put("wallet_city_counters", "tip-moves-then-agrees", pages(first, head(1, 3, 2, tip=21) + f_bytes(6, city), first, second))
    put("wallet_city_counters", "tip-never-agrees", pages(*[first, head(1, 3, 2, tip=21) + f_bytes(6, city)] * 3))
    put("wallet_city_counters", "page-out-of-order", pages(second))
    put("wallet_city_counters", "not-a-number", pages(head(0, 1, 1) + f_bytes(6, f_bytes(1, b"x") + f_bytes(2, b"0"))))
    put("wallet_city_counters", "figure-over-u128", pages(head(0, 1, 1) + f_bytes(6, f_bytes(1, b"9" * 40) + f_bytes(2, b"0"))))
    put("wallet_city_counters", "roster-claims-4-billion", pages(head(0, 0xFFFFFFFF, 1)))
    put("wallet_city_counters", "too-many-pages", pages(head(0, 1 << 20, 1) + f_bytes(6, city)))
    put("wallet_city_counters", "more-entries-than-the-page", pages(head(0, 1, 1) + f_bytes(6, city) * 4))
    put("wallet_city_counters", "short-tip-hash", pages(f_varint(3, 1) + f_varint(4, 1) + f_bytes(2, bytes(31)) + f_bytes(6, city)))
    put("wallet_city_counters", "empty-reply", pages(b""))
    # Story 21.16: scripts of the payment state machine (fuzz/src/wallet_state.rs, run_script). An operation is its first byte mod 11.
    mine = lambda kind, which=0: bytes([0, kind, which])
    reorg = lambda depth=0: bytes([1, depth])
    scan = lambda lie=0, at=0, param=0: bytes([3, lie, at, param])
    answer = lambda state=2, height=0, spent_by=0, flags=0: bytes([state, height, spent_by, flags])
    offer = lambda which, submit, plan: bytes([4, which, submit]) + plan
    ask = lambda which, mode, *plans: bytes([5, which, mode]) + b"".join(plans)
    grow_long, release = bytes([2, 200]), bytes([10])
    buried = mine(1) + scan() + mine(7) + mine(7) + scan()
    put("wallet_state", "included-one-node-archived", buried + ask(0, 2, answer()))
    put("wallet_state", "included-two-nodes", buried + ask(0, 7, answer(flags=32)))
    put("wallet_state", "included-not-yet-final", mine(1) + scan() + ask(0, 0, answer()))
    put("wallet_state", "included-node-says-nothing", buried + ask(0, 2, answer(state=0, spent_by=2)))
    put("wallet_state", "included-with-evidence", buried + ask(0, 2, answer(flags=32)) + ask(1, 0, answer(flags=64)) + ask(1, 0, answer(flags=96)))
    put("wallet_state", "node-claims-included-never-scanned", ask(0, 3, answer(height=4), answer(height=4)) + ask(0, 0, answer(height=4, flags=33)))
    put("wallet_state", "superseded", mine(1, 1) + scan() + mine(7) + mine(7) + scan() + ask(0, 2, answer(spent_by=3)))
    put("wallet_state", "two-input-included", mine(2, 2) + scan() + mine(7) + mine(7) + scan() + ask(2, 2, answer()))
    put("wallet_state", "reorg-out-after-inclusion", mine(1) + scan() + reorg() + mine(7) + mine(7) + scan() + ask(0, 2, answer()))
    put("wallet_state", "refused-then-released", bytes([6, 0]) + grow_long + scan() + release + ask(0, 0, answer(state=0)))
    put("wallet_state", "offers", offer(0, 0, answer(state=0)) + offer(1, 2, answer(state=0)) + offer(2, 1, answer(state=0))
        + offer(0, 0, answer(state=1, flags=4)) + offer(0, 0, answer(state=1, flags=8)) + offer(0, 0, answer(spent_by=0)) + offer(0, 0, answer(spent_by=3)))
    put("wallet_state", "scan-lies", mine(1) + b"".join(scan(lie, 1, 2) for lie in range(1, 10)) + scan(12) + scan() + ask(0, 2, answer()))
    put("wallet_state", "invented-spend-and-dropped", mine(5) + scan(5) + scan() + mine(1) + scan(4) + scan() + ask(0, 0, answer()))
    put("wallet_state", "flipped-and-raw-replies", mine(1) + bytes([3, 10, 0, 9, 4, 1, 2, 3, 4]) + bytes([3, 11, 1, 0, 3, 8, 1, 2]) + scan() + ask(0, 0, answer()))
    put("wallet_state", "adjacency-near-misses", mine(3) + mine(4) + mine(5) + mine(8) + mine(9) + scan() + ask(0, 2, answer()))
    put("wallet_state", "outputs-without-their-nullifiers", mine(6) + scan() + mine(7) + mine(7) + scan() + ask(0, 2, answer()))
    put("wallet_state", "reopen-abandon-rescan", mine(1) + scan() + bytes([8, 7, 1, 9, 0]) + scan() + ask(0, 0, answer()))
    # Story 19.8: the merge-mining data. The pow-data seeds that must be ACCEPTED need the node's own types (examples/make_seeds.rs); here are the edges and the byte shapes.
    for name, data in edges(2).items():
        put("monero_pow_data", "edge-" + name, data)
    # The merkle proof: 1 B aux chain count, then varint branch length, 32 B per hash, varint path bitmap.
    node = lambda i: bytes([i]) * 32
    proof = lambda branch, path: varint(len(branch)) + b"".join(branch) + varint(path)
    put("monero_merkle_proof", "empty", b"")
    put("monero_merkle_proof", "one-chain-empty-proof", b"\x01" + proof([], 0))
    put("monero_merkle_proof", "one-chain-unread-bit", b"\x01" + proof([], 1 << 31))
    put("monero_merkle_proof", "two-chains-right-leaf", b"\x02" + proof([node(7)], 1))
    put("monero_merkle_proof", "three-chains-promoted-leaf", b"\x03" + proof([node(8)], 0))
    put("monero_merkle_proof", "255-chains-eight-levels", b"\xff" + proof([node(i) for i in range(8)], 0xFF))
    put("monero_merkle_proof", "longest-31", b"\x04" + proof([node(i) for i in range(31)], 0xFFFFFFFF))
    put("monero_merkle_proof", "too-long-32", b"\x04" + proof([node(i) for i in range(32)], 0))
    put("monero_merkle_proof", "length-claims-2-to-the-40", b"\x01" + varint(1 << 40))
    put("monero_merkle_proof", "non-minimal-length", b"\x01\x80\x00\x00")
    put("monero_merkle_proof", "non-minimal-bitmap", b"\x01\x00\x80\x00")
    put("monero_merkle_proof", "trailing-byte", b"\x01" + proof([], 0) + b"\x00")
    put("monero_merkle_proof", "truncated-branch", b"\x02" + b"\x01" + bytes(31))
    # The extra field. `mm-tag-and-more` is the fixture of tari_core's `test_extra_field_deserialize` (it ends in a refused sub-field); the 32 MiB claims are Story 18.12's cases.
    put(
        "monero_extra_field",
        "mm-tag-and-more",
        bytes([3, 33, 0]) + bytes.fromhex("9505c642ae2771f344caddde740ad1c238f7fc17f81c2c515b2cd6d3f2030c46")
        + bytes([0, 0, 0, 1, 251, 88, 0, 0, 96, 49, 163, 82, 175, 205, 74, 138, 126, 250, 226, 106, 10, 255, 139, 49, 41, 168, 110, 203, 150, 252, 208, 234, 140, 2, 17])
        + bytes(17),
    )
    # 32 MiB is 2^25: FOUR bytes. Story 18.12's five bytes (80 80 80 80 10) are 2^32, which both parsers refuse at the ceiling before reserving anything (DW-1387); both are seeded.
    claim = bytes([0x80, 0x80, 0x80, 0x10])  # VarInt 33,554,432: at the ceiling for one-byte elements, so the library reserves it
    over = bytes([0x80, 0x80, 0x80, 0x80, 0x10])  # VarInt 4,294,967,296: over the ceiling
    for tag in (0x02, 0xDE):
        put("monero_extra_field", f"claims-32-mib-tag-{tag:02x}", bytes([tag]) + claim + bytes([7]) * 20)
        put("monero_extra_field", f"claims-32-mib-tag-{tag:02x}-nothing-after", bytes([tag]) + claim)
    put("monero_extra_field", "claims-131072-keys", bytes([0x04, 0x80, 0x80, 0x08]) + (b"\x58" + b"\x66" * 31))
    for tag in (0x02, 0x04, 0xDE):
        put("monero_extra_field", f"claims-over-the-ceiling-tag-{tag:02x}", bytes([tag]) + over + bytes([7]) * 20)
    # Five claims that are all REACHED. A one-byte-element claim under the ceiling reads to the end of the field, so only the first would be reached; a key claim fails at its first key that
    # is not on the curve (y = 2), after 32 bytes, and the next tag is read. Each claims 131,072 keys of 32 B = 4 MiB, under the ceiling.
    put("monero_extra_field", "five-key-claims", (bytes([0x04, 0x80, 0x80, 0x08, 0x02]) + bytes(31)) * 5)
    put("monero_extra_field", "nonce-three", bytes([0x02, 3, 9, 9, 9]))
    put("monero_extra_field", "nonce-truncated", bytes([0x02, 3, 9, 9]))
    put("monero_extra_field", "two-additional-keys", bytes([0x04, 2]) + (b"\x58" + b"\x66" * 31) * 2)
    put("monero_extra_field", "minergate-then-padding", bytes([0xDE, 1, 4, 0, 0, 0]))
    put("monero_extra_field", "padding-256-zeros", bytes(256))
    tag_hash = bytes([2]) * 32
    put("monero_extra_field", "mm-tag-canonical", bytes([0x03, 33, 0]) + tag_hash)
    put("monero_extra_field", "mm-tag-size-byte-ignored", bytes([0x03, 0, 0]) + tag_hash)  # DW-1386
    put("monero_extra_field", "two-mm-tags", (bytes([0x03, 33, 0]) + tag_hash) * 2)
    put("monero_extra_field", "empty", b"")
    seeds_story_20_20(put)
    seeds_story_18_21(put)
    return seeds


def honest_lines(path):
    """Story 18.21: the honest proofs of a committed verifier corpus: (name, proof bytes, [32 B words])."""
    out = []
    with open(os.path.join(ROOT, "plonk-verifier", path)) as f:
        for line in f:
            if line.startswith("honest "):
                p = line.split()
                out.append((p[1], bytes.fromhex(p[2]), [bytes.fromhex(w) for w in p[3].split(",")]))
    return out


def seeds_story_18_21(put):
    """Story 18.21 (criterion 9): `verify_one` and `verify_two`, the whole call. Input: two bytes big-endian proof length, the proof, the 32 B words. The honest proofs of
    the committed corpora (accepted: the fuzzer starts from the deepest path) and the legal mutations of criterion 1's generator that reach the algebra and the pairing
    (a point negated, two scalar slots swapped, an input moved by one), with the encoding edges (520 B, short and long input lists, a word equal to r)."""
    frame = lambda proof, words: len(proof).to_bytes(2, "big") + proof + b"".join(words)
    for target, path, n in (("verify_one", "corpus/corpus.txt", 10), ("verify_two", "corpus2/corpus2.txt", 13)):
        honest = honest_lines(path)
        assert len(honest) == 8 and all(len(p) == 512 and len(w) == n for _, p, w in honest), path
        for i, (name, proof, words) in enumerate(honest):
            put(target, f"honest-{i:02d}-{name}", frame(proof, words))
        name, proof, words = honest[0]
        neg = bytearray(proof); neg[0] ^= 0x40
        put(target, "lro0-negated", frame(bytes(neg), words))
        neg = bytearray(proof); neg[448] ^= 0x40
        put(target, "shifted-opening-h-negated", frame(bytes(neg), words))
        sw = bytearray(proof); sw[288:320], sw[320:352] = proof[320:352], proof[288:320]
        put(target, "claimed1-claimed2-swapped", frame(bytes(sw), words))
        moved = list(words); moved[0] = (int.from_bytes(moved[0], "big") + 1).to_bytes(32, "big")
        put(target, "input0-plus-one", frame(proof, moved))
        moved = list(words); moved[-1] = R_BE
        put(target, "last-input-equal-r", frame(proof, moved))
        put(target, "one-input-short", frame(proof, words[:-1]))
        put(target, "one-input-too-many", frame(proof, words + [bytes(32)]))
        put(target, "gnark-native-520", frame(proof[:256] + (6).to_bytes(4, "big") + proof[256:512] + bytes(4), words))
        put(target, "proof-511", frame(proof[:511], words))
        put(target, "empty", b"")
        put(target, "length-only", b"\x02\x00")


def seeds_story_20_20(put):
    """Story 20.20 (D-834): the gate scripts, the sync wire messages, the pieces stream, the refusal texts and the gossip handlers' messages. Every message is built from the
    `.proto` field numbers of `agc_sync.proto`, `dht.proto`, `envelope.proto`, `message_header.proto` and `liveness.proto`; the gate scripts are the orders of events of the unit
    tests of `agc_sync_gate.rs` (a dialed peer's fair turn, a stranger's seasoning and range turn, a proven peer's pre-emption, the 15 s rule, a peer that is forgotten)."""
    h32 = bytes(range(32))
    # ---- the gate: op = first byte % 9 (fuzz/src/sync_gate.rs) ----
    ask = lambda p: bytes([0, p])
    adv = lambda secs, shift=0: bytes([1, secs, shift])
    progress, tip, finish, cancel, stale = bytes([2]), bytes([3]), bytes([4]), bytes([5]), bytes([8])
    forget = lambda p: bytes([6, p])
    retain = lambda mask: bytes([7, mask & 255, (mask >> 8) & 255, (mask >> 16) & 255])
    earn = ask(10) + adv(3) + ask(10) + progress + tip + finish  # stranger 10 is seasoned, granted, verifies a step, moves the tip and finishes: it is proven
    put("sync_gate", "free-gate-dialled-then-finish", ask(0) + ask(1) + finish + ask(1) + finish)
    put("sync_gate", "stranger-is-seasoned-first", ask(10) + adv(1) + ask(10) + adv(2) + ask(10) + finish)
    put("sync_gate", "dialled-beats-stranger", ask(10) + ask(0) + ask(1) + adv(3) + ask(10) + ask(0) + ask(1) + finish + ask(0) + finish + ask(1))
    put("sync_gate", "earn-standing", earn + ask(10) + finish)
    put("sync_gate", "proven-preempts-a-holder-with-no-work", earn + ask(0) + ask(10) + stale + adv(20) + ask(0) + ask(10) + finish)
    put("sync_gate", "a-sync-with-a-verified-step-is-never-preempted", earn + ask(0) + progress + ask(10) + ask(10) + finish)
    put("sync_gate", "no-tip-moved-no-standing", ask(10) + adv(3) + ask(10) + progress + finish + ask(10) + finish)
    put("sync_gate", "cancelled-sync-earns-nothing", ask(10) + adv(3) + ask(10) + progress + tip + cancel + ask(10))
    put("sync_gate", "zero-work-limit-frees-the-gate", ask(0) + ask(1) + adv(14) + ask(1) + adv(1) + ask(1) + ask(0) + finish)
    put("sync_gate", "fair-turn-after-the-dialled-period", earn + ask(0) + ask(10) + adv(2) + ask(0) + ask(1) + adv(100) + ask(1) + ask(0) + adv(30) + ask(1) + ask(0) + finish + ask(0))
    put("sync_gate", "one-turn-per-address-range", ask(10) + adv(3) + ask(10) + finish + ask(14) + adv(3) + ask(14) + adv(60) + ask(14) + finish)
    put("sync_gate", "forget-and-retain", ask(0) + ask(1) + ask(2) + forget(1) + retain(0b101) + ask(2) + ask(0) + finish + ask(2) + ask(1))
    put("sync_gate", "long-hold-ends-at-the-ceiling", ask(0) + ask(1) + progress + adv(255, 5) + ask(1) + adv(255, 5) + ask(1) + adv(255, 5) + ask(1) + adv(255, 5) + ask(1) + ask(0))
    put("sync_gate", "waiter-ttl-gap", ask(0) + ask(1) + adv(31) + ask(1) + adv(2) + ask(1) + adv(40) + ask(1) + finish + ask(1))
    put("sync_gate", "six-dialled-and-a-flood-of-strangers", ask(0) + b"".join(ask(p) for p in range(1, 24)) + adv(20) + b"".join(ask(p) for p in range(1, 24)) + finish + b"".join(ask(p) for p in range(1, 24)))
    put("sync_gate", "empty", b"")
    # ---- the tip answer, the claimed work and the small messages ----
    work = lambda n: n.to_bytes((n.bit_length() + 7) // 8, "big")
    put("sync_tip", "honest-tip", f_varint(1, 1) + f_varint(2, 5) + f_bytes(3, h32) + f_bytes(4, work(1 << 70)) + f_varint(5, 3) + f_varint(6, 1))
    put("sync_tip", "no-tip", b"")
    put("sync_tip", "tip-no-work", f_varint(1, 1) + f_varint(2, 9) + f_bytes(3, h32))
    put("sync_tip", "leading-zero-work", f_varint(1, 1) + f_bytes(3, h32) + f_bytes(4, b"\x00\x01"))
    put("sync_tip", "work-17-bytes", f_varint(1, 1) + f_bytes(3, h32) + f_bytes(4, b"\x01" + bytes(16)))
    put("sync_tip", "work-16-bytes-max", f_varint(1, 1) + f_bytes(3, h32) + f_bytes(4, b"\xff" * 16))
    put("sync_tip", "short-hash", f_varint(1, 1) + f_bytes(3, h32[:31]))
    put("sync_tip", "raw-work-two-bytes", bytes([1, 0]))
    put("sync_tip", "raw-work-sixteen-bytes", bytes([1]) + bytes(15))
    point = lambda h: f_bytes(1, f_varint(1, h) + f_bytes(2, h32))
    put("sync_requests", "find-split-3-points", bytes([0]) + point(10) + point(9) + point(0))
    put("sync_requests", "find-split-64-points", bytes([0]) + b"".join(point(i) for i in range(64)))
    put("sync_requests", "find-split-65-points", bytes([0]) + b"".join(point(i) for i in range(65)))
    put("sync_requests", "find-split-answer", bytes([1]) + f_varint(1, 1) + f_varint(2, 9) + f_varint(3, 2))
    put("sync_requests", "headers-range", bytes([2]) + f_varint(1, 5) + f_varint(2, 1440))
    put("sync_requests", "blocks-range-max", bytes([3]) + f_varint(1, 5) + f_varint(2, 128))
    put("sync_requests", "pieces-range", bytes([4]) + f_varint(1, 7) + f_varint(2, 2))
    put("sync_requests", "fetch-request", bytes([5]) + f_varint(1, 7) + f_bytes(2, bytes(24)) + f_bytes(3, h32))
    put("sync_requests", "range-near-u64-max", bytes([3]) + f_varint(1, (1 << 64) - 1) + f_varint(2, (1 << 64) - 1))
    put("sync_requests", "length-claims-256-mib", bytes([0]) + varint(1 << 3 | 2) + varint(1 << 28) + bytes(8))
    put("sync_requests", "empty-points-flood", bytes([0]) + bytes([0x0A, 0x00]) * 4000)
    put("sync_replies", "fetch-answer", bytes([0]) + f_bytes(1, bytes(300)) + f_bytes(1, bytes(300)) + f_bytes(1, b""))
    put("sync_replies", "relayed-item", bytes([1]) + f_varint(1, 1) + f_bytes(2, bytes(300)))
    put("sync_replies", "relayed-item-answer", bytes([2]) + f_varint(1, 2) + f_bytes(2, b"already known"))
    put("sync_replies", "pushed-block", bytes([3]) + f_bytes(1, bytes([1]) * 64))
    put("sync_replies", "pushed-block-answer", bytes([4]) + f_varint(1, 1) + f_bytes(2, b"not heavier"))
    put("sync_replies", "pushed-compact", bytes([5]) + f_bytes(1, bytes([2]) * 80) + f_bytes(2, bytes(751)) + f_bytes(2, bytes(793)))
    put("sync_replies", "pushed-compact-answer", bytes([6]) + f_varint(1, 3) + f_bytes(3, bytes(8)) + f_bytes(3, bytes(8)))
    put("sync_replies", "announcement", bytes([7]) + f_bytes(1, bytes([3]) * 80))
    put("sync_replies", "empty-payments-flood", bytes([0]) + bytes([0x0A, 0x00]) * 4000)
    put("sync_replies", "invalid-utf8-reason", bytes([2]) + f_varint(1, 2) + f_bytes(2, b"\xff\xfe"))
    # ---- the pieces stream: [first height, blocks - 1, own cap / 8 (0: none)], then frames [peer bit | seconds << 1][length][an AgcBlockPiece] ----
    start = lambda height, total: f_bytes(1, f_varint(1, height) + f_varint(2, total))
    chunk = lambda index, data: f_bytes(2, f_varint(1, index) + f_bytes(2, data))
    frame = lambda who, secs, msg: bytes([who | secs << 1, len(msg)]) + msg
    head = lambda first, blocks, cap=0: bytes([first, blocks - 1, cap])
    d32 = bytes(range(32))
    put("sync_pieces", "one-block-two-pieces", head(3, 1) + frame(0, 0, start(3, 64)) + frame(0, 1, chunk(0, d32)) + frame(0, 1, chunk(1, d32)))
    put("sync_pieces", "two-blocks-in-a-row", head(3, 2) + frame(0, 0, start(3, 32)) + frame(0, 0, chunk(0, d32)) + frame(0, 0, start(4, 33)) + frame(0, 0, chunk(0, d32)) + frame(0, 0, chunk(1, b"x")))
    put("sync_pieces", "two-peers-interleaved", head(3, 1) + frame(0, 0, start(3, 64)) + frame(1, 0, start(3, 64)) + frame(0, 0, chunk(0, d32)) + frame(1, 0, chunk(0, d32)) + frame(0, 0, chunk(1, d32)) + frame(1, 0, chunk(1, d32)))
    put("sync_pieces", "node-budget-full", head(3, 1) + frame(0, 0, start(3, 1024)) + frame(1, 0, start(3, 1024)) + frame(0, 0, chunk(0, d32)))
    put("sync_pieces", "full-block-of-1024", head(0, 1) + frame(0, 0, start(0, 1024)) + b"".join(frame(0, 0, chunk(i, d32)) for i in range(32)))
    put("sync_pieces", "total-zero", head(3, 1) + frame(0, 0, start(3, 0)))
    put("sync_pieces", "total-over-the-ceiling", head(3, 1) + frame(0, 0, start(3, 1025)))
    put("sync_pieces", "total-u64-max", head(3, 1) + frame(0, 0, start(3, (1 << 64) - 1)))
    put("sync_pieces", "over-our-own-cap", head(3, 1, 4) + frame(0, 0, start(3, 64)))
    put("sync_pieces", "wrong-height", head(3, 2) + frame(0, 0, start(4, 32)))
    put("sync_pieces", "height-after-the-last", head(3, 1) + frame(0, 0, start(9, 32)))
    put("sync_pieces", "chunk-before-start", head(3, 1) + frame(0, 0, chunk(0, d32)))
    put("sync_pieces", "wrong-index", head(3, 1) + frame(0, 0, start(3, 64)) + frame(0, 0, chunk(1, d32)))
    put("sync_pieces", "piece-over-its-size", head(3, 1) + frame(0, 0, start(3, 64)) + frame(0, 0, chunk(0, d32 + b"x")))
    put("sync_pieces", "piece-past-the-declared-total", head(3, 1) + frame(0, 0, start(3, 40)) + frame(0, 0, chunk(0, d32)) + frame(0, 0, chunk(1, d32)))
    put("sync_pieces", "empty-piece", head(3, 1) + frame(0, 0, start(3, 64)) + frame(0, 0, chunk(0, b"")))
    put("sync_pieces", "second-start-before-the-first-completes", head(3, 2) + frame(0, 0, start(3, 64)) + frame(0, 0, start(4, 64)))
    put("sync_pieces", "idle-timeout", head(3, 1) + frame(0, 0, start(3, 64)) + frame(0, 0, chunk(0, d32)) + frame(0, 31, chunk(1, d32)))
    put("sync_pieces", "item-with-no-kind", head(3, 1) + frame(0, 0, b"") + frame(0, 0, start(3, 32)))
    put("sync_pieces", "header-only", bytes([3, 0, 0]))
    # ---- the refusal texts of a peer ----
    for name, text in {
        "pruned-below": "pruned below 1234",
        "pruned-below-zero-padded": "pruned below 007",
        "pruned-below-u64-max": "pruned below 18446744073709551615",
        "pruned-below-overflow": "pruned below 18446744073709551616",
        "pruned-below-signed": "pruned below -1",
        "pruned-below-two-spaces": "pruned below  1",
        "pruned-below-suffix": "pruned below 12 now",
        "too-large": "too large for one message 55",
        "too-large-no-height": "too large for one message ",
        "newlines-and-controls": "line one\nline two\r\x1b[31m red \x07\u2028\u2029\u0085 end",
        "long-text": "x" * 300,
        "long-multibyte": "\u00e9" * 150,
    }.items():
        put("sync_text", name, text.encode())
    put("sync_text", "invalid-utf8", b"pruned below \xff\xfe")
    put("sync_text", "empty", b"")
    # ---- the gossip handlers ----
    pk = bytes([2]) * 32
    sig = f_varint(1, 1) + f_bytes(2, bytes([5]) * 32) + f_bytes(3, bytes([6]) * 32) + f_varint(4, 1700000000)
    claim = f_bytes(1, pk) + f_bytes(2, b"/ip4/10.0.0.1/tcp/18141") + f_varint(3, 1) + f_varint(4, 77) + f_bytes(5, sig)
    header = f_varint(1, 1) + f_bytes(4, pk) + f_bytes(6, bytes(64)) + f_varint(8, 1) + f_varint(10, 0) + f_varint(11, 99) + f_varint(12, 1700000600)
    env = f_bytes(1, header) + f_bytes(2, b"body")
    put("dht_envelope", "join", env)
    put("dht_envelope", "unknown-destination", f_bytes(1, f_varint(1, 1) + f_varint(3, 1) + f_varint(8, 2)) + f_bytes(2, b"x"))
    put("dht_envelope", "encrypted-flag-no-key", f_bytes(1, f_varint(1, 1) + f_bytes(4, pk) + f_varint(10, 1)) + f_bytes(2, b"x"))
    put("dht_envelope", "bad-ephemeral-key", f_bytes(1, f_varint(1, 1) + f_bytes(4, pk) + f_bytes(7, bytes(32)) + f_varint(10, 1)) + f_bytes(2, b"x"))
    put("dht_envelope", "non-canonical-field-order", f_bytes(2, b"body") + f_bytes(1, header))
    put("dht_envelope", "repeated-body", env + f_bytes(2, b"again"))
    put("dht_envelope", "unknown-field", env + f_varint(9, 1))
    put("dht_envelope", "no-header", f_bytes(2, b"body"))
    put("dht_envelope", "empty", b"")
    part = lambda body: f_bytes(1, body)
    put("dht_envelope_body", "two-parts", part(claim) + part(b"signed body"))
    put("dht_envelope_body", "sixteen-parts", part(b"p") * 16)
    put("dht_envelope_body", "seventeen-parts", part(b"p") * 17)
    put("dht_envelope_body", "empty-parts-flood-1025", bytes([0x0A, 0x00]) * 1025)
    put("dht_envelope_body", "empty", b"")
    for sel, name in enumerate(("join", "discovery", "discovery-response")):
        put("dht_peer_claim", name, bytes([sel]) + claim)
        put("dht_peer_claim", name + "-no-identity-signature", bytes([sel]) + f_bytes(1, pk) + f_bytes(2, b"/ip4/10.0.0.1/tcp/18141") + f_varint(4, 5))
        put("dht_peer_claim", name + "-1025-addresses", bytes([sel]) + f_bytes(1, pk) + bytes([0x12, 0x00]) * 1025)
    put("dht_peer_claim", "join-short-key", bytes([0]) + f_bytes(1, pk[:5]) + f_varint(4, 1))
    put("dht_peer_claim", "join-invalid-address", bytes([0]) + f_bytes(1, pk) + f_bytes(2, b"\xff\xff\xff") + f_varint(4, 1))
    put("dht_peer_claim", "empty", b"")
    put("domain_header", "ping", f_varint(1, 1) + f_varint(2, 12345))
    put("domain_header", "propagation-nonce-zero", f_varint(1, 1))
    put("domain_header", "negative-type", f_varint(1, (1 << 64) - 1) + f_varint(2, (1 << 64) - 1))
    put("domain_header", "empty", b"")
    put("domain_header", "embedded-message", f_bytes(3, b"x"))
    entry = lambda k, v: f_bytes(3, f_varint(1, k) + f_bytes(2, v))
    put("ping_pong", "ping", f_varint(2, 7))
    put("ping_pong", "pong-with-metadata", f_varint(1, 1) + f_varint(2, 8) + entry(1, bytes(32)) + entry(2, b"contacts"))
    put("ping_pong", "64-entries", b"".join(entry(i, b"v") for i in range(1, 65)))
    put("ping_pong", "65-entries", b"".join(entry(i, b"v") for i in range(1, 66)))
    put("ping_pong", "unknown-ping-pong-value", f_varint(1, 9) + f_varint(2, 1))
    put("ping_pong", "empty", b"")


def existing_py():
    found = set()
    if os.path.isdir(SEEDS):
        for t in os.listdir(SEEDS):
            for n in os.listdir(os.path.join(SEEDS, t)):
                if n.startswith("py-"):
                    found.add((t, n))
    return found


def targets():
    rows = []
    with open(os.path.join(HERE, "targets.tsv")) as f:
        for line in f:
            if line.strip() and not line.startswith("#"):
                rows.append(line.split("\t")[0])
    return rows


def main():
    check = "--check" in sys.argv
    seeds = build()
    names = set(targets())
    for (t, _), _ in seeds.items():
        assert t in names, f"seed for {t!r}, which is not a target of targets.tsv"
    bad = 0
    if check:
        for (t, n), data in sorted(seeds.items()):
            p = os.path.join(SEEDS, t, n)
            if not os.path.exists(p) or open(p, "rb").read() != data:
                print(f"DIFFERS or missing: seeds/{t}/{n}")
                bad += 1
        for t, n in sorted(existing_py() - set(seeds)):
            print(f"STALE: seeds/{t}/{n}")
            bad += 1
        if "--rust" in sys.argv:
            r = subprocess.run(["cargo", "run", "--release", "--example", "make_seeds", "--", "--check"], cwd=HERE)
            bad += r.returncode != 0
        print(f"{len(seeds)} py seeds checked: {'OK' if not bad else str(bad) + ' problem(s)'}")
        sys.exit(1 if bad else 0)
    for (t, n), data in seeds.items():
        os.makedirs(os.path.join(SEEDS, t), exist_ok=True)
        with open(os.path.join(SEEDS, t, n), "wb") as f:
            f.write(data)
    for t, n in existing_py() - set(seeds):
        os.remove(os.path.join(SEEDS, t, n))
    print(f"{len(seeds)} py seeds written")


if __name__ == "__main__":
    main()
