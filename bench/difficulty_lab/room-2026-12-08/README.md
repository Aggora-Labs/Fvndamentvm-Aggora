# The room's own scripts for D-908 (2026-12-08)

Three separate read-only agents (Ege, Jean, Heiko; Sonnet 5.5, one model family) each rewrote the node's difficulty rule (`node/base_layer/core/src/proof_of_work/lwma_diff.rs`, the median of 11, the 240 s future-time limit) in Python, without the laboratory's code, to check DW-1912 and the Story 19.2b page. Kept so the figures quoted in D-908 can be re-run. `[SIMULATION]`, indicative only: plain Python, floats where the node uses integers, their own winner draws. Not part of the laboratory, not tested, not a consensus path.

- `jean/`: `sim.py` (the rule from the Rust source), `sweep1.py` to `sweep4.py` (share and stay, public and private chain), `ruleD.py` (a back-of-envelope on the stamp-gap discount).
- `heiko/`: `lwma.py`, `rec.py`, `cap.py` (a per-block rise cap).
- `ege/`: `sim.py` (today's rule and an ASERT sketch), `sweep.py`, `perhash.py`, `dr10.py`.

Run with `python3 <file>` from its own folder. Not external review (I-9).
