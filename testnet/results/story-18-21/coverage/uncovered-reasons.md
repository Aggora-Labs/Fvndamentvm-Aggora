# Story 18.21 criterion 13: the uncovered lines of `plonk-verifier/src`, each with its reason

OWED: no measurement yet. The first run of `run_coverage.sh` falls after the no-test window of 2026-12-09 (founder). After it, every line of `uncovered.txt` is
either covered by a new test or listed here as `file:line | reason` (for example: unreachable by construction, named and argued; or a refusal that needs an
input no forger can make, with the test that comes closest).

| file:line | reason |
|---|---|
