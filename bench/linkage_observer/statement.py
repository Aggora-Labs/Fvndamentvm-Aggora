"""THE OBSERVER'S STATEMENT: exactly which public fields the observer may use, and the validator that enforces it.

ALLOWED (from docs/design.md section 0 'Accounting', the K-2 row near line 36, the wire in `wire_pair.rs` (Story 24.7a, D-907), and the
node's public routes `GetAgcPublicNotes`, `GetAgcEncryptedOutputs` (nullifiers), `GetAgcBlockRange`):
  per block   : height, epoch, the header's note_root
  per payment : its id (a hash of its public bytes), the root it names, its epoch, its fee, its two output commitments (opaque
                32-byte values, in wire order: SLOT 0 then SLOT 1; the wire gives neither a role, so which is the change is NOT public),
                and per input (one or two): the nullifier, the city, `owed`, and the age. ⚠️ Since Story 24.7a the live wire carries NO age
                (the circuit keeps it private): the age is ABSENT in every chain read from a node, and a chain that carries it is a model-mode
                COUNTERFACTUAL (the pre-24.7a wire), kept so the two readings can be compared on one world.
  per public note (coinbase, Foundation, release): its kind, commitment, amount and stamp (the node publishes the opening)
FORBIDDEN (anything a wallet or a key holder alone sees): the amount of any private note, which note a spend spends, an input's
  amount, a payment's amount, a key, an address, a ciphertext's plaintext, the wallet's records (the ground truth).
  The ground truth is read by the SCORER only (scorer.py); the observer (observer.py) never receives it.

`validate_chain` rejects a record carrying any field outside this list (`ForbiddenField`): a join that needs a forbidden
field cannot even be fed to the observer.
"""

FORMAT = "agc-linkage-chain-v1"

ALLOWED = {
    "chain": {"format", "source", "blocks"},
    "block": {"height", "epoch", "note_root", "public_notes", "payments"},
    "public_note": {"kind", "commitment", "amount", "stamp"},
    "payment": {"id", "root", "epoch", "fee", "inputs", "outputs"},
    "input": {"nullifier", "city", "owed", "age"},
}
PUBLIC_KINDS = ("coinbase", "foundation", "release")

STATEMENT = (
    "Fields used: per block (height, epoch, note_root); per payment (id, root, epoch, fee, output commitments in wire order (slot 0, slot 1: no role), "
    "and per input: nullifier, city, owed, age when published (only the counterfactual reading; the live wire has none)); per public note (kind, commitment, amount, stamp). "
    "Never used: any private note's amount, which note a spend spends, an input's amount, keys, addresses, plaintexts, "
    "wallet records or the ground truth."
)


class ForbiddenField(ValueError):
    pass


REQUIRED = {
    "chain": {"format", "blocks"},
    "block": {"height", "epoch", "note_root"},
    "public_note": {"kind", "commitment", "amount", "stamp"},
    "payment": {"id", "root", "epoch", "fee", "inputs", "outputs"},
    "input": {"nullifier", "city", "owed"},
}


def _check(level, rec, where):
    if not isinstance(rec, dict):
        raise ForbiddenField(f"{where}: expected an object")
    extra = set(rec) - ALLOWED[level]
    if extra:
        raise ForbiddenField(f"{where}: field(s) {sorted(extra)} are not on the observer's statement")
    missing = REQUIRED[level] - set(rec)
    if missing:
        raise ForbiddenField(f"{where}: required field(s) {sorted(missing)} are missing")


def _uint(rec, field, where):
    v = rec[field]
    if isinstance(v, bool) or not isinstance(v, int) or v < 0:
        raise ForbiddenField(f"{where}: {field} must be a non-negative integer, not {v!r}")


def _text(rec, field, where):
    if not isinstance(rec[field], str) or not rec[field]:
        raise ForbiddenField(f"{where}: {field} must be a non-empty string")


def validate_chain(chain):
    """Return the chain if every record uses only allowed fields, has every required one, with the right types; raise
    ForbiddenField otherwise (never KeyError). Also refused: a payment whose epoch is not its block's, a duplicate payment id or
    output/public-note commitment, an empty chain."""
    _check("chain", chain, "chain")
    if chain.get("format") != FORMAT:
        raise ForbiddenField(f"chain: format must be {FORMAT}")
    if not isinstance(chain["blocks"], list) or not chain["blocks"]:
        raise ForbiddenField("chain: no blocks to read (an empty chain)")
    ages = set()
    ids, commits = set(), set()
    for b in chain["blocks"]:
        _check("block", b, "block")
        for f in ("height", "epoch"):
            _uint(b, f, "block")
        _text(b, "note_root", "block")
        for n in b.get("public_notes", []):
            _check("public_note", n, "public_note")
            if n["kind"] not in PUBLIC_KINDS:
                raise ForbiddenField(f"public_note: kind {n['kind']!r} is not coinbase, foundation or release")
            for f in ("amount", "stamp"):
                _uint(n, f, "public_note")
            _text(n, "commitment", "public_note")
            if n["stamp"] > b["epoch"]:
                raise ForbiddenField(f"public_note: stamp {n['stamp']} is after its block's epoch {b['epoch']}")
            if n["commitment"] in commits:
                raise ForbiddenField(f"public_note: duplicate commitment {n['commitment']!r}")
            commits.add(n["commitment"])
        for p in b.get("payments", []):
            _check("payment", p, "payment")
            for f in ("epoch", "fee"):
                _uint(p, f, "payment")
            _text(p, "id", "payment")
            _text(p, "root", "payment")
            if p["epoch"] != b["epoch"]:
                raise ForbiddenField(f"payment {p['id']!r}: epoch {p['epoch']} is not its block's epoch {b['epoch']}")
            if p["id"] in ids:
                raise ForbiddenField(f"payment: duplicate id {p['id']!r}")
            ids.add(p["id"])
            if not isinstance(p["inputs"], list) or not isinstance(p["outputs"], list) or len(p["outputs"]) != 2 \
                    or not 1 <= len(p["inputs"]) <= 2:
                raise ForbiddenField("payment: two outputs and one or two inputs")
            for c in p["outputs"]:
                if not isinstance(c, str) or not c:
                    raise ForbiddenField("payment: an output commitment must be a non-empty string")
                if c in commits:
                    raise ForbiddenField(f"payment: duplicate commitment {c!r}")
                commits.add(c)
            for i in p["inputs"]:
                _check("input", i, "input")
                for f in ("city", "owed") + (("age",) if "age" in i else ()):
                    _uint(i, f, "input")
                _text(i, "nullifier", "input")
                ages.add("age" in i)
    if len(ages) > 1:
        raise ForbiddenField("chain: the age is published for some inputs and not others")
    return chain
