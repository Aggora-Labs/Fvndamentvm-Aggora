# Story 18.17 results

- The quiet measurement: `verify-speed-server-2026-11-23.md` (human record). Its machine-readable form, which `plonk-verifier/tests/speed.rs` reads, is `verify-speed-record.json` (the format and the factors are described in its `format_doc`). It lives here, beside the markdown, so one directory holds one measurement.
- Factors: median 2.0 x the record, p99 2.5 x the record, quiet load limit 1.5 (1-minute load average). A run above the limit prints `NOT QUIET` and claims no verdict on the verifier (the 10 ms budget is still asserted: it is 4x slack even loaded).
- A machine with no record: the 10 ms budget holds and the output says so. The main machine (i5-1135G7) adds its own record entry; this story does not take it.
- Junk charge as a multiple (DW-802): 6,400 us is 3.4 x the quiet one-input median (1.88 ms) and 2.9 x its p99 (2.19 ms); 7,178 us is 3.8 x the two-input median (1.90 ms) and 3.2 x its p99 (2.25 ms). A ceiling-day fill (718.8 payments a second) is 1.35 cores at the recorded median, a 4-core load only if a verify costs 5.56 ms or less. The charge never understates the cost on the recorded machine (6.4 ms against a 1.88 ms verify), so the stop rule did not fire. No constant changed.
- The test run on server under the loop's own load may print `NOT QUIET`: that is the stated behaviour.
