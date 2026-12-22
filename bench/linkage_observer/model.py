"""MODEL MODE: generated payments with the exact statement (frozen k table, real fee floor and sizes, byte-exact base units).

The audit's `linkage_sim.py` made exact. A `World` holds the whole truth (every note's amount); `public_view(world, publish_age)`
strips it to what the chain publishes (statement.py), and `truth_of(world)` writes the wallets' ground truth
(`agc-linkage-truth-v1`, see README). The same world gives both readings, so with-age and without-age are compared on identical payments.

The generator's INPUTS are a documented interface (`Profile`): Story 22.20 will plug real behaviour profiles in by subclassing it.
"""
import bisect
import hashlib
import random

from ktable import COIN, FEE_ONE_INPUT, FEE_TWO_INPUT, SIZE_ONE_INPUT, SIZE_ONE_INPUT_FIRST, SIZE_TWO_INPUT, SIZE_TWO_INPUT_FIRST, owed as owed_of
from statement import FORMAT

TRUTH_FORMAT = "agc-linkage-truth-v1"


class Profile:
    """The behaviour interface. Override these three to plug a behaviour profile in (Story 22.20).

    public_notes(epoch, rng)        -> list of (kind, amount) created as public notes in the epoch
    plan(epoch, old, fresh, rng)    -> list of payments; each is a list of 1 or 2 note ids that the profile REMOVES from `old`
                                       (stamp < epoch, age >= 1) or `fresh` (stamp == epoch, age 0, a sweep)
    pay_amount(total_in, floor, rng)-> the amount paid (the change is the rest); None means "cannot pay"
    """
    cities = 64
    root_age_max = 3

    def public_notes(self, epoch, rng):
        raise NotImplementedError

    def plan(self, epoch, old, fresh, rng):
        raise NotImplementedError

    def pay_amount(self, total_in, floor, rng):
        raise NotImplementedError


class RandomProfile(Profile):
    """Random amounts on a stated distribution (assumptions, not behaviour): public notes log-uniform in 10^log10_range AGC;
    a payment spends a uniformly random unspent note (age >= 1) or, with probability `sweep_fraction`, a note created this epoch
    (age 0); with probability `two_input_fraction` it spends two; it pays a uniform fraction in pay_fraction of what is left after
    owed and fee, rounded down to `round_to` base units; the payer's city is drawn once per owner from a Zipf(1) law."""

    def __init__(self, payments_per_epoch, epochs=6, public_per_epoch=None, two_input_fraction=0.05, sweep_fraction=0.0,
                 log10_range=(-1, 4), pay_fraction=(0.05, 0.95), round_to=COIN // 100, cities=64, root_age_max=3,
                 seed_epoch_public=None):
        self.n, self.epochs = payments_per_epoch, epochs
        self.public_per_epoch = max(1, payments_per_epoch // 10) if public_per_epoch is None else public_per_epoch
        self.seed_public = seed_epoch_public if seed_epoch_public is not None else max(4, payments_per_epoch)
        self.two = two_input_fraction
        self.sweep = sweep_fraction
        self.log10_range, self.pay_fraction, self.round_to = log10_range, pay_fraction, round_to
        self.cities, self.root_age_max = cities, root_age_max

    def public_notes(self, epoch, rng):
        cnt = self.seed_public if epoch == 0 else self.public_per_epoch
        kinds = ("coinbase", "foundation", "release")
        lo, hi = self.log10_range
        return [(kinds[i % 3] if epoch else "coinbase", int(10 ** rng.uniform(lo, hi) * COIN)) for i in range(cnt)]

    def plan(self, epoch, old, fresh, rng):
        out = []
        if epoch == 0:
            return out
        for _ in range(self.n):
            ins = []
            for _k in range(2 if rng.random() < self.two else 1):
                src = fresh if (fresh and rng.random() < self.sweep) else old
                if src:
                    ins.append(src.pop(rng.randrange(len(src))))
            if ins:
                out.append(ins)
        return out

    def pay_amount(self, total_in, floor, rng):
        room = total_in - floor
        if room <= 0:
            return None
        v = int(room * rng.uniform(*self.pay_fraction)) // self.round_to * self.round_to
        return v if 0 < v < room else None


class ToyProfile(RandomProfile):
    """The audit sketch's cohort at its own settings: epoch 0 has `n` public notes of 10^U(-1,4) AGC; epoch 1 each is spent by one
    payment (age 1); epoch 2 each output is spent with probability `frac` by its own payment (age 1). Amounts are paid at
    a uniform 5-95 % rounded to 0.01 AGC, as the sketch does."""

    def __init__(self, n, frac):
        super().__init__(n, epochs=3, public_per_epoch=0, two_input_fraction=0.0, sweep_fraction=0.0, seed_epoch_public=n)
        self.frac = frac

    def pay_amount(self, total_in, floor, rng):
        if self.cur == 2:  # the sketch reveals every kept output as spent: no output is too small to be spent here
            room = total_in - floor
            return room // 2 if room >= 2 else None
        return super().pay_amount(total_in, floor, rng)

    def plan(self, epoch, old, fresh, rng):
        self.cur = epoch
        if epoch == 1:
            taken, old[:] = list(old), []
            return [[x] for x in taken]
        if epoch == 2:
            taken = [x for x in old if rng.random() < self.frac]
            gone = set(taken)
            old[:] = [x for x in old if x not in gone]
            return [[x] for x in taken]
        return []


class World:
    def __init__(self):
        self.notes = {}       # id -> dict(commitment, amount, stamp, public)
        self.blocks = []      # one per epoch: dict(epoch, root, public_ids, payments)
        self.payments = []    # dict(id, epoch, inputs[note ids], outputs[note ids in SLOT order], change[note id], fee, owed[list], ages[list], cities[list], root_lag)
        self.input_of = {}    # note id -> payment index that spent it
        self.slots_shuffled = False   # True: the change is in a random slot, so the truth names it (`changes`)


def _hex(rng, n=32):
    return rng.getrandbits(8 * n).to_bytes(n, "big").hex()


def _zipf_cumulative(n):
    w = [1.0 / (i + 1) for i in range(n)]
    s = sum(w)
    acc, cum = 0.0, []
    for x in w:
        acc += x / s
        cum.append(acc)
    return cum


def generate(profile, ktable, seed=1, shuffle_slots=False):
    """Run the profile for `profile.epochs` epochs (one block per epoch in the model). Returns a World. `shuffle_slots`: the change goes to a random output slot
    (Story 24.7a; the wire has no roles) and the truth then records which (`truth_of`'s `changes`)."""
    rng = random.Random(seed)
    w = World()
    w.slots_shuffled = shuffle_slots
    cum = _zipf_cumulative(profile.cities)
    owner_city = {}
    old, fresh = [], []
    next_id = [0]

    def new_note(amount, stamp, public, owner):
        nid = next_id[0]
        next_id[0] += 1
        owner_city.setdefault(owner, min(bisect.bisect_left(cum, rng.random()), profile.cities - 1))
        w.notes[nid] = dict(commitment=_hex(rng), amount=amount, stamp=stamp, public=public, owner=owner)
        return nid

    owners = [0]

    def fresh_owner():
        owners[0] += 1
        return owners[0]

    for epoch in range(profile.epochs):
        blk = dict(epoch=epoch, root=_hex(rng), public_ids=[], payments=[])
        w.blocks.append(blk)
        if epoch > 0:
            old.extend(fresh)
            fresh = []
        # payments first (they spend notes of earlier epochs or, as sweeps, this epoch's public notes), then public notes appear
        for kind, amt in profile.public_notes(epoch, rng):
            nid = new_note(amt, epoch, kind, fresh_owner())
            blk["public_ids"].append(nid)
            fresh.append(nid)
        for ins in profile.plan(epoch, old, fresh, rng):
            ages = [epoch - w.notes[i]["stamp"] for i in ins]
            owed_l = [owed_of(w.notes[i]["amount"], ktable.k(a)) for i, a in zip(ins, ages)]
            total = sum(w.notes[i]["amount"] for i in ins)
            fee = FEE_ONE_INPUT if len(ins) == 1 else FEE_TWO_INPUT
            floor = sum(owed_l) + fee
            v = profile.pay_amount(total, floor, rng)
            if v is None:
                for i in ins:  # note stays unspent
                    (fresh if w.notes[i]["stamp"] == epoch else old).append(i)
                continue
            payer = w.notes[ins[0]]["owner"]
            recipient = new_note(v, epoch, False, fresh_owner())
            change = new_note(total - floor - v, epoch, False, payer)
            fresh.extend([recipient, change])
            # Story 24.7a: the two outputs are SLOTS 0 and 1 and the wire says nothing about which is the change (the 4 B tags are the same width, D-904, D-907).
            # With `shuffle_slots` the wallet's choice of slot is a fair coin (the world the observer's own `model` mode runs); without it the change is slot 1, as the
            # world has always generated it, so callers written against that order (22.20's profile tracking, 22.28's harness) draw the same worlds. The observer never
            # reads a slot's role either way: only the report's change chain does, and it reads it from the truth's `changes`.
            outs = [change, recipient] if shuffle_slots and rng.random() < 0.5 else [recipient, change]
            lag = rng.randint(1, profile.root_age_max)
            pid = _hex(rng)
            pay = dict(id=pid, epoch=epoch, inputs=ins, outputs=outs, change=change, fee=fee, owed=owed_l, ages=ages,
                       cities=[owner_city[w.notes[i]["owner"]] for i in ins], root_lag=lag,
                       nullifiers=[_hex(rng) for _ in ins])
            w.payments.append(pay)
            blk["payments"].append(len(w.payments) - 1)
            for i in ins:
                w.input_of[i] = len(w.payments) - 1
    return w


def public_view(world, publish_age=True):
    """What the chain publishes (statement.py). No private amount, no spent-note identity."""
    blocks = []
    root_of = {}
    for b in world.blocks:
        root_of[b["epoch"]] = b["root"]
    for b in world.blocks:
        e = b["epoch"]
        pubs = [dict(kind=world.notes[i]["public"], commitment=world.notes[i]["commitment"], amount=world.notes[i]["amount"],
                     stamp=world.notes[i]["stamp"]) for i in b["public_ids"]]
        pays = []
        for pi in b["payments"]:
            p = world.payments[pi]
            lag_e = e - p["root_lag"]
            inputs = []
            for j in range(len(p["inputs"])):
                rec = dict(nullifier=p["nullifiers"][j], city=p["cities"][j], owed=p["owed"][j])
                if publish_age:
                    rec["age"] = p["ages"][j]
                inputs.append(rec)
            pays.append(dict(id=p["id"], root=root_of.get(lag_e, "00" * 32), epoch=e, fee=p["fee"], inputs=inputs,
                             outputs=[world.notes[o]["commitment"] for o in p["outputs"]]))
        blocks.append(dict(height=e, epoch=e, note_root=b["root"], public_notes=pubs, payments=pays))
    return dict(format=FORMAT, source="model", blocks=blocks)


def truth_of(world):
    """The wallets' ground truth: for every spend, the commitment of the note really spent (`agc-linkage-truth-v1`), and, per payment, which output is the
    payer's own change (`changes`, only for a world generated with `shuffle_slots`; Story 24.7a: the wire no longer says, so only the payer's wallet knows, and the
    change-chain figure is scored against this; a truth without it leaves that figure NOT MEASURED)."""
    spends, changes = [], []
    for p in world.payments:
        for j, nid in enumerate(p["inputs"]):
            spends.append(dict(payment=p["id"], input=j, commitment=world.notes[nid]["commitment"]))
        changes.append(dict(payment=p["id"], commitment=world.notes[p["change"]]["commitment"]))
    return dict(format=TRUTH_FORMAT, spends=spends, changes=changes) if world.slots_shuffled else dict(format=TRUTH_FORMAT, spends=spends)


def parse_payment_wire(b):
    """The public fields of a payment's wire bytes (`node/base_layer/core/src/validation/payment/wire_pair.rs`; `circuits/plonk/README.md`; Story 24.7a, D-907). Integers
    little-endian, fields big-endian, no length prefix: the flag byte alone says whether the 800 B handshake trailer is there, so a payment is one of FOUR lengths,
    751 or 1,551 B (one input) and 793 or 1,593 B (two), and the length must agree with the flag. There is NO age on the wire (the circuit keeps it private) and no
    epk; the outputs are slots 0 and 1, in wire order, with no role. The id is sha256 of the bytes (a stand-in for the node's labelled transaction id).

      one input : root 0:32 | nullifier 32:64 | out0 64:96 | out1 96:128 | epoch 128:132 | city 132:134 | fee 134:142 | owed 142:150 | flag 150 | ct0 | tag0 | ct1 | tag1 | trailer? | proof 512
      two inputs: root 0:32 | nf_a 32:64 | nf_b 64:96 | out0 96:128 | out1 128:160 | epoch 160:164 | city_a 164:166 | owed_a 166:174 | city_b 174:176 | owed_b 176:184 | fee 184:192 | flag 192 | ..."""
    sizes = {SIZE_ONE_INPUT: (1, 0), SIZE_ONE_INPUT_FIRST: (1, 1), SIZE_TWO_INPUT: (2, 0), SIZE_TWO_INPUT_FIRST: (2, 1)}
    if len(b) not in sizes:
        raise ValueError(f"a payment is {SIZE_ONE_INPUT}, {SIZE_ONE_INPUT_FIRST}, {SIZE_TWO_INPUT} or {SIZE_TWO_INPUT_FIRST} bytes, not {len(b)}")
    n_in, want_flag = sizes[len(b)]
    le = lambda x: int.from_bytes(x, "little")
    pid = hashlib.sha256(b).hexdigest()
    flag_at = 150 if n_in == 1 else 192
    if b[flag_at] != want_flag:
        raise ValueError(f"a payment of {len(b)} bytes has its flag byte {b[flag_at]}, not {want_flag}")
    if n_in == 1:
        return dict(id=pid, root=b[0:32].hex(), epoch=le(b[128:132]), fee=le(b[134:142]),
                    inputs=[dict(nullifier=b[32:64].hex(), city=le(b[132:134]), owed=le(b[142:150]))],
                    outputs=[b[64:96].hex(), b[96:128].hex()])
    ins = [dict(nullifier=b[32:64].hex(), city=le(b[164:166]), owed=le(b[166:174])),
           dict(nullifier=b[64:96].hex(), city=le(b[174:176]), owed=le(b[176:184]))]
    return dict(id=pid, root=b[0:32].hex(), epoch=le(b[160:164]), fee=le(b[184:192]), inputs=ins, outputs=[b[96:128].hex(), b[128:160].hex()])
