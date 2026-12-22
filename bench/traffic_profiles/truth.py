"""Story 22.20: the ground-truth writer of the LIVE driver (`agc-linkage-truth-v1`, the format `scorer.py` accepts).

The driver calls `record` at the moment it builds a payment, naming the note it chose to spend; nothing here is read back from a wallet's keys
afterwards. Model mode writes the same format through `model.truth_of`."""
import json
import os
import sys

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "linkage_observer"))
from model import TRUTH_FORMAT  # noqa: E402


class TruthWriter:
    def __init__(self):
        self.spends, self._seen = [], set()

    def record(self, payment_id, input_index, commitment):
        key = (payment_id, input_index)
        if key in self._seen:
            raise ValueError(f"truth already holds spend {key}")
        if input_index not in (0, 1) or not isinstance(commitment, str) or not commitment:
            raise ValueError("input is 0 or 1 and the commitment a non-empty hex string")
        self._seen.add(key)
        self.spends.append(dict(payment=payment_id, input=input_index, commitment=commitment))

    def document(self):
        return dict(format=TRUTH_FORMAT, spends=list(self.spends))

    def write(self, path):
        with open(path, "w") as f:
            json.dump(self.document(), f, indent=1)
