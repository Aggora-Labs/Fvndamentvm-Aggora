# `bench/block_timing/` — Story 1.8 (Q-C3, D-21): does merge-mining pin AGC's block timing?

**Findings: [`../../docs/research/spike-block-timing.md`](../../docs/research/spike-block-timing.md).** This is how to re-run it. Nothing here is AGC code, and no Tari
clone lives in this repo: the spike ran in a scratch directory.

| File | What it is |
|---|---|
| `tari-v6.0.0-scratch.patch` | the only change to Tari `v6.0.0` (`97aa59e`): localnet's `RandomXM` retargets at a 120 s target, `pow_backoff_cap` = 1 |
| `genaddr.rs` | a throwaway example (place in `applications/minotari_merge_mining_proxy/examples/`) that prints a localnet Tari address for the proxy |
| `driver/` | a real RandomX (light-mode) solo miner that talks to the proxy the way xmrig does (`REFRESH_MS` env, default 2000) |
| `start_case.sh` | starts monerod (regtest), a Tari localnet node, the proxy and the driver, each in a tmux session |
| `analysis/analyze.py` | the distributions, A-vs-B tests and the **exact LWMA reproduction** from `analysis/{A,B}_headers.csv` + the Monero heights logs (exit 0 = every block matches the node; `AGC_TIMING_DIR=<dir>` reads `<dir>/analysis/` instead of the committed data) |
| `analysis/check_port.py` | pins `simulate.py`'s vectorised LWMA to `lwma.py` on 6,000 random windows (run it; exit 0 = match) |
| `analysis/{A,B}_events.jsonl.gz` | the driver's raw event logs (hash counts, submits) behind the ~70 H/s figure |
| `analysis/lwma.py` | integer port of Tari's `raw_difficulty` (`lwma_diff.rs`, `97aa59e`) with backoff off |
| `analysis/simulate.py`, `scenarios.py`, `launch.py` | the epoch-length Monte Carlo, hashrate scenarios, and the cold-start floor table |

```bash
export SCRATCH=~/scratch/agc-timing && mkdir -p $SCRATCH && cd $SCRATCH
git clone https://github.com/tari-project/tari && (cd tari && git checkout 97aa59ecfaf70d8334f14e71d8f7afd6bd40e5e3 && git apply <repo>/bench/block_timing/tari-v6.0.0-scratch.patch)
cp <repo>/bench/block_timing/genaddr.rs tari/applications/minotari_merge_mining_proxy/examples/   # needs tari_utilities in dev-deps if it complains
(cd tari && cargo +1.95.0 build --release -p minotari_node -p minotari_merge_mining_proxy)          # ~11 min; needs libsqlite3-dev
# monerod v0.18.5.1: sha256 in toolchain/pins.env
(cd <repo>/bench/block_timing/driver && cargo +1.95.0 build --release)
<repo>/bench/block_timing/start_case.sh A 28080 400   1000 3     # name, port base, Monero fixed difficulty, Tari min difficulty, driver threads
<repo>/bench/block_timing/start_case.sh B 38080 48000 1000 3
```

Watch read-only with `tmux attach -r -t A_driver` (also `_node`, `_proxy`, `_monerod`). Edit the address and paths at the top of `start_case.sh` for your machine
(the Tari address is the output of `genaddr`). To dump a node's headers: stop nothing, press Ctrl-C **in the node's own tmux window** (never behind `tee`), then
`header-stats 1 <tip> <file>.csv`, `quit`. (Ctrl-C there opens the node's command shell; it does not stop the node.) `start_case.sh` runs the driver built above
(override with `DRIVER=<path>`). Run the analysis from `analysis/`: `python3 analyze.py`, `python3 check_port.py`, `python3 simulate.py` (200 chains).

⚠️ **Set Tari's `min_difficulty` far below `hashrate × 120`** (the runs used 1,000 against ~8,400). A floor near the equilibrium biases timing (the spike's launch table).
⚠️ A regtest `monerod` **wipes its chain at every start**; keep `monerod.log`. `analysis/*_monerod_heights.log` are the runs' logs, ANSI-stripped.
⛔ Research-grade measurement; I-9 external review still applies.
