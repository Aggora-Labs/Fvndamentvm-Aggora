# Story 17.17 - the real P2Pool header, measured (DR-3 input, DR-15)

Measured 2026-11-21 from server. Re-run: `python3 measure.py --refresh` (raw: `found_blocks_raw.json`, `cross_check.json`, `summary.txt`, `run.txt`).

## Sources (both public, unauthenticated third parties; read-only; nothing about this project was sent)
- A: `p2pool.observer/api/found_blocks?limit=1000` - the newest 1,000 Monero blocks found by P2Pool, heights 3,8xx,xxx to 3,811,201, timestamps 1793577646 to 1795261190 (**19.5 days, not 30**: the API caps `limit` at 1,000 and accepts no offset or date; its other pages sit behind a bot challenge, which was not bypassed). The output count is its `window_outputs`.
- B: `xmrchain.net/api/rawtransaction/<coinbase_id>` - Monero's own chain, independent of A. 41 blocks cross-checked (40 random with a fixed seed, plus the one with the most outputs): **0 output-count mismatches**. The prefix size is computed from B's JSON (version, unlock time, input, outputs with view tags, extra), and is exactly linear in the output count: **prefix = 94.5 + 38.96 x outputs bytes, residual within +/-2 B** over the 41. The distribution below applies that fit to all 1,000 (plus 2 B).

## Result (sample n = 1,000 blocks)
| | outputs | coinbase prefix |
|---|---|---|
| p50 | 43 | 1,772 B |
| p90 | 49 | 2,006 B |
| p99 | 53 | 2,162 B |
| maximum seen | 57 | 2,318 B (sample's largest real prefix: 2,317 B) |
| smallest | 32 | about 1,340 B |

Against `MAX_MONERO_COINBASE_PREFIX_SIZE` = 44,052 B: the maximum seen is 5.3% of it. Against `MEDIAN_FLOOR_BYTES` = 27,230 B: 8.5%. DR-3's trigger (a header wider than the floor, about 620 outputs) is **about 11 times the largest output count seen** (57).

## Margin
`TEMPLATE_HEADER_MARGIN_BYTES` = 1,024 B (node-local, `agc_service/template.rs`; not a `mechanisms.md` section 2 constant). Growth is 39 B per output: median to p99 is about 390 B, median to maximum seen about 550 B; 1,024 B (26 outputs) is about twice the largest growth seen. The template fills against the cap less the margin.

## What this does NOT bound
It says what P2Pool's honest window does over 19.5 days, not what an attacker on its side chain could make a coinbase carry (DR-3), and not the month asked for. The maximum seen is not a bound. The 1,024 B declared header (`TEMPLATE_HEADER_BYTES`) is below every observed real prefix (1.3-2.3 KB) plus the AGC header: the margin covers that gap only up to 2,048 B declared+margin, so a real header at the observed maximum (about 2.3 KB plus fixed fields) is OVER declared+margin; raising the declaration (`TEMPLATE_HEADER_BYTES`) is a node-config decision this story left to the main machine and 17.18.
