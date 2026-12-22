# Story 18.17: verify speed, measured quiet on server (2026-11-23)

**Machine:** server, Intel Core i7-8700 @ 3.20 GHz (6 cores, 12 threads, max 4.6 GHz), 14 GB RAM, Linux 7.0.0-38-generic, cpufreq governor `powersave`. A DESKTOP i7-8700, the CPU
the External Audit Assessment (EA-12) names as the source of the documented 1.9 ms median; it is NOT the main machine's laptop (i5-1135G7, the epic's "hobbyist class", D-823's other reference).
**Commit:** `3c7f5f3d` (tree clean). **Command:** `cd plonk-verifier && cargo test --release --test speed -- --nocapture --test-threads=1`, three runs, 400 verifies each, one warm-up.
**Load:** nothing else running (no loop run, no node, no build, no ci_local); `/proc/loadavg` 0.49 / 0.58 / 0.64 before run 1 and 0.53 / 0.59 / 0.64 after run 3.

| run | one-input median ms | one-input p99 ms | two-input median ms | two-input p99 ms |
|---|---|---|---|---|
| 1 | 1.88 | 2.19 | 1.89 | 2.25 |
| 2 | 1.96 | 2.19 | 1.90 | 2.05 |
| 3 | 1.87 | 2.04 | 1.90 | 2.09 |
| min / max of the runs | 1.87 / 1.96 | 2.04 / 2.19 | 1.89 / 1.90 | 2.05 / 2.25 |

Minimum single verify 1.86 to 1.87 ms; slowest single verify 2.26 to 3.48 ms.

**Reading.** On a quiet machine the figure is the documented 1.9 ms median and every p99 is under 2.3 ms, a factor of 4 or more inside the 10 ms budget. EA-12's 7 ms medians were taken
on a BUSY laptop (load 3 to 7): the budget test measures the machine's load as much as the verifier. The reference for the budget test, and the multiple the junk charge is stated as, must
come from a record like this one, one per named machine, never from one CPU's figure written into the test.
**Not measured:** the laptop-class machine (i5-1135G7, the main machine's): the test and the record format are built here, and the main machine adds its own record (hand-off Track 5).
