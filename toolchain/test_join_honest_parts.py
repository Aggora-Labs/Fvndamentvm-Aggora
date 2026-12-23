#!/usr/bin/env python3
"""Tests of toolchain/join_honest_parts.py: whole parts join in order, and anything else is refused."""
import json, shutil, sys, tempfile, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import join_honest_parts as J

N = 5


class Join(unittest.TestCase):
    def setUp(self):
        self.dir = Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, self.dir)
        self.whole = {c: [f"{c}:{i}\tproof{i}\twords{i}" for i in range(least + 3)] for c, least in J.LEAST.items()}
        for k in range(1, N + 1):
            d = self.dir / "in" / f"honest-part-{k}"
            d.mkdir(parents=True)
            for c, rows in self.whole.items():
                mine = rows[k - 1::N]
                (d / f"honest-{c}.tsv").write_text("".join(r + "\n" for r in mine))
                (d / f"refused-{c}.tsv").write_text("")
                (d / f"honest-{c}.json").write_text(json.dumps({"part": k, "parts": N, "seed": 1820, "generated": len(rows), "count": len(mine), "proved": len(mine),
                                                                 "accepted": len(mine), "commit": "c", "agc_prover_sha256": "p", "vk_sha256": "v", "zk": "statistical"}))

    def change(self, part, circuit, **fields):
        p = self.dir / f"in/honest-part-{part}/honest-{circuit}.json"
        p.write_text(json.dumps({**json.loads(p.read_text()), **fields}))

    def refused(self, why):
        with self.assertRaisesRegex(ValueError, why):
            J.main(self.dir / "in", self.dir / "out")
        self.assertFalse((self.dir / "out").exists(), "nothing is written")

    def test_the_whole_joins_in_order(self):
        J.main(self.dir / "in", self.dir / "out")
        for c, rows in self.whole.items():
            self.assertEqual((self.dir / f"out/honest-{c}.tsv").read_text().splitlines(), rows)

    def test_a_missing_part(self):
        shutil.rmtree(self.dir / "in/honest-part-3")
        self.refused("parts .* of 5")

    def test_a_repeated_part(self):
        shutil.copytree(self.dir / "in/honest-part-3", self.dir / "in/honest-part-9")
        self.refused("twice")

    def test_parts_of_different_runs(self):
        for key in ("seed", "commit", "agc_prover_sha256", "vk_sha256"):
            with self.subTest(key):
                self.setUp()
                self.change(2, "one", **{key: "other"})
                self.refused(f"differ in {key}")

    def test_a_lost_line(self):
        p = self.dir / "in/honest-part-4/honest-two.tsv"
        p.write_text("".join(p.read_text().splitlines(keepends=True)[1:]))
        self.refused("part 4")
        n = len(p.read_text().splitlines())
        self.change(4, "two", count=n, proved=n, accepted=n)
        self.refused("part 4 of 5 has")

    def test_a_refused_proof(self):
        (self.dir / "in/honest-part-1/refused-one.tsv").write_text("x\n")
        self.refused("refused proofs")

    def test_too_few_statements(self):
        for k in range(1, N + 1):
            self.change(k, "one", generated=1999)
        self.refused("at least 2000")

    def test_a_statement_twice(self):
        p = self.dir / "in/honest-part-1/honest-one.tsv"
        rows = p.read_text().splitlines()
        p.write_text("\n".join([rows[1], *rows[1:]]) + "\n")
        self.refused("a statement is there twice")


if __name__ == "__main__":
    unittest.main()
