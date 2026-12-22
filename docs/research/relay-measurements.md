# Relay measurements across two machines (Story 4.8, 2026-11-16 and 2026-11-20)

`[CANDIDATE]` measurements. Nothing here clears I-9. **Every figure is labelled; a figure without a label is not a result.**
Labels: `[MEASURED]` (this run, on the named setup), `[DERIVED]` (arithmetic on measured figures), `[PREDICTED]` (a model, never measured). No 100M-wallet or 1B-wallet row is measured: those stay `[PREDICTED]`.

## Method and setup
- **Hosts:** main (8 cores, 15 GB, CET; nodes 0-4 and monerod) and `server` (12 cores, 14 GB, UTC; nodes 5-9), joined by a home Wi-Fi-class LAN (ping 1.8 / 11.2 / 36.1 ms min/avg/max).
- **Network:** ten `agc_node`, LocalNet, fresh genesis, full mesh (degree 9), `up.sh --host-plan`, tunnels from `hostplan.py`. Binaries from commit `7d8c7120` (plain build, no T7 preset) except L3's 232-payment run, which used the LocalNet width preset (`localnet-width-preset` + `AGC_LOCALNET_WIDTH_PRESET=1`, 20 MiB prefill). Every preset figure reads "prefilled chain".
- **Link profile:** HOME (link_shaper, `testnet/scripts/link_shaper.py`). LAN, FAR and THIN exist; only HOME was run. **The shaper counts only connections a node accepted; a node that dialled every peer shows 0.** Byte totals include handshake, ack and background traffic (about 16.6-17.2 kB/s over all fronts), so a crossings figure is an upper bound.
- **Clock:** time = a node's `AGC_BLOCK_TIP` stamp minus the miner's own. Cross-host offset by ONE persistent ssh connection (ControlMaster, 80 samples, 10 best): +2 to +10 ms, bound about 10 ms. The per-sample-ssh method (`agcnet.py clock-offset`) gave +188 ms +/- 192 ms and is not used for any cross-host figure.
- **Load:** `agc_load` builds and offers real PLONK payments (778 B each); `agc_live.py poisson-mine` and the driver scripts `l3_232.py`, `l5.py`, `l7.py`. Raw data: `testnet/results/story-4-8/`.

## Block propagation, miner's tip to the other nodes' tips (s)
| leg | load | what | p50 / max | label |
|---|---|---|---|---|
| L3 first points | 51 payments, 40,197 B (young chain cap, no preset) | other 9 nodes, 4 blocks | 0.24-0.38 / 0.60 | `[MEASURED]` young LocalNet, plain build, HOME |
| L3 | 231-232 payments, 180-181 KB (preset) | other 9 nodes, 3 blocks | 0.71-1.25 / 0.73-1.35 | `[MEASURED]` prefilled chain, HOME |
| L3 | block mined on server (527) | main host 1.30, server 0.57 | | one block each way; no direction effect established |
| L7 (cold peer, empty pool) | 51 payments, 40,198 B | cold node 1.18 s and 1.21 s | | `[MEASURED]` two runs; warm nodes 0.33-0.41 (main) and 0.61-0.69 (server) |
| **L3 series, 60 blocks (2026-11-21)** | 199.5 payments a block on average (0 to 943), width preset, six epochs | every receiver of every canonical block | **0.80 / 9.06; p95 4.33** (other-host receivers: p50 0.81, p95 5.22) | `[MEASURED]` prefilled chain, HOME, clock bound about 10 ms |

Every node (10 of 10) reported identical bytes and payment count for every block. Every receiver rebuilt through the compact path (`outcome=rebuilt`); none needed a full-block push or fetch. A cold peer with an empty pool fetched all 51 payments in one round (39,678 B in = 51 x 778 B), 127 ms and 82 ms from `needs_payments` to `rebuilt`.

## Orphan (stale) rate
- **L4, coinbase only, two seeds, 300 blocks each:** seed 1: 27 stale, rate 0.09, window w 0.19 s; seed 2: 18 stale, rate 0.06, w 0.12 s. `[MEASURED]`, LocalNet at difficulty 1 (no PoW time), so the rate shows the harness's mining cadence against propagation, not a production orphan rate.
- **L3 series under payment load, 60 canonical blocks:** 2 stale of 62 accepted = 3.2 %, Wilson 95 % interval 0.9 % to 11.0 % `[MEASURED]`, LocalNet difficulty 1 (a stale block comes from propagation, never a held template). 62 blocks give a wide interval; it is consistent with the 2.3 % `[DERIVED]` below and does not narrow it. Record: `testnet/results/story-4-8/L3-series-60-20261121.{json,md}`.
- **Comparison with D-805's 10 s** (the propagation figure the 60 s target was accepted on): the slowest 232-payment (181 KB) propagation measured here is 1.35 s, 7.4 times below 10 s; stale fraction ~ w / T = 1.35 / 60 = 2.3 % `[DERIVED]` for a 60 s block, against 16.7 % `[DERIVED]` for 10 s. This is a LAN of ten nodes with a full mesh; it supports "10 s is not reached at this block size on this link", **not** a claim about the open internet.

## Payment relay under burst (L5, reduced; one run each)
232 payments offered to node 0, 60 s wait, then every pool read:
| | 38.6/s | 386/s | label |
|---|---|---|---|
| admitted by node 0 | 232 / 232 | 223 / 232 | `[MEASURED]` |
| visible refusal ("already checking 4 AGC payments") | 0 | 9 | `[MEASURED]`, DW-1040 |
| in the other nine pools | 196 each | 80 each | `[MEASURED]` |
| admitted but not relayed | 36 (15.5 %) | 143 (64 %) | `[MEASURED]`, **DW-1039** |
| node 0 "retry queue was full" give-ups | 865 | 1,440 | `[MEASURED]` |
| crossings per payment above idle | 81.1 | 39.4 | `[DERIVED]` |

**Finding (DW-1039, medium):** one entry node under 38.6 payments/s admits all and relays 84.5 %; the rest reach the others only in a block. Not a consensus fault. Crossings of about 81 are close to N(N-1) = 90 for a full mesh of ten `[DERIVED]`; the "6-11 times" at `docs/design.md` line 513 cannot be tested at degree 9 and needs a lower-degree mesh.

## Kept bytes and verify
- **Kept bytes (L1, 2026-11-20, DW-635 closed) `[MEASURED]`:** 1,000 payment blocks of at least 10 real payments (10,060 payments) on ten nodes across both machines, measured minus a control run of empty blocks, per payment per node, LMDB pages in use plus kept block files. **A pruned node keeps about 1,111 B** (297.8 B kept file + 813 B LMDB pages); **an archive node about 5,528 B** (777.6 B block file + 3,893 B note undo journal). All ten nodes agree within 2 B. `agc_city_journal` is excluded (DW-143, payment-independent). The in-process 708.1 B (`design.md` §9) counts the engine's bytes; the live figure adds 4 KiB-page overhead of random-key tables on a young chain (22,728 notes). Record: `testnet/results/story-4-8/L1-kept-bytes-20261120.md`.
- **Link shaper against kernel shaping (L0, 2026-11-20) `[MEASURED]`:** against Docker `tc netem` (ifb for the download rate) the shaper's first byte agrees within 1-55 ms, but kernel TCP adds 0.2-0.4 s to a 2 MB transfer, and HOME blocks propagate +0.19 s at p50, +0.34 s at p95, +0.69 s at the maximum slower. **The shaper is optimistic by that much; the L3 figures above are floors, not ceilings.** Byte totals agree within 6 %. Record: `L0-netem-bound-20261120.md`.
- **Verify:** the 2 ms verify median was NOT re-measured by a leg here and `PINNED_VERIFY_NANOS` is NOT re-pinned (it only moves upward, and no higher median was measured). Proving cost with nodes running: 1.82 s a payment on server (6 threads) and 3.65 s on main (4 threads) in the L3 series; 2.1-2.7 s (L3, 2026-11-16) and 2.9 s (L5 stock, 4 threads) earlier `[MEASURED]`. Payment relay offered at 3.9/s kept every pool within 0.3-3.1 s of the last offer `[MEASURED]`.

## What was not done (read before using any number)
- **Closed by the founder's order, 2026-11-21, and NOT run:** the THIN and FAR link profiles (the shaper has them; only HOME was run), L6 (one block of 2,315 payments synced by a lagging peer in real-size pieces under a lowered message limit; D-826 §3), a mesh of lower degree, a 2^25-byte block. **The 23,148-payment block and every 100M- and 1B-wallet row stay `[PREDICTED]`.** They are carried by DW-1042, still open.
- Width: a young chain without the preset takes 51 payments a block (40,198 B); the 60-block series and the 232-payment figures are "prefilled chain" and exercise transport and verify, not the width rule. A stock of notes is valid for one epoch (10 blocks on LocalNet), so a series of full blocks needs re-stocking; an epoch's offer stops at its tenth block, so a quick epoch carries less (offered per epoch 2,320 / 1,856 / 2,320 / 1,856 / 928 / 2,320, spans 853 / 467 / 835 / 499 / 239 / 538 s).
- One run per point; LocalNet difficulty 1; no PoW time. In the L3 series the wallet-side confirm tally shows 1,948 payments as `conflict` against 13,597 `included`; it was not analysed and is not claimed to be harmless or a fault.
- **Predictions (not measured):** 100M and 1B wallets are `[PREDICTED]` from `docs/design.md` §9's model (bytes, not compute, are the limit) and stay so.

## Defects found by the legs
DW-969 (resolved, found earlier by 14.9), DW-1033 (clock offset by per-sample ssh), DW-1036 (tunnel ports in the ephemeral range), DW-1037 (a payment never relayed; retries added, **not enough**: DW-1039), DW-1038 (`confirm` exits 0 for an unmined payment; resolved), DW-1039, DW-1040, DW-1041.
