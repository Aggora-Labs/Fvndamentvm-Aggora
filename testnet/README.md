# Private network

Scripts that run AGC nodes on your own machine, attack them and check that they agree.

| Path | What it holds |
|---|---|
| `scripts/` | Start, stop, mine, partition, attack and measure |
| `sim/` | A discrete-event simulator of the network |
| `tools/` | A test pool for merge-mining two chains |
| `results/` | Committed results that the documents cite |

```bash
testnet/scripts/fetch_monerod.sh             # once
testnet/scripts/up.sh --nodes 10 --build     # about 5 GB of RAM
testnet/scripts/agc_live.sh all              # propagation, partition and heal, restart
testnet/scripts/mvp_end_to_end.sh            # the acceptance test, from a clean genesis
testnet/scripts/down.sh
```

[`../docs/operations/private-testnet.md`](../docs/operations/private-testnet.md) is the full guide.

**What these results show.** Ten nodes on one machine at difficulty 1 show that nodes agree. They do not show how blocks spread across the internet, or that proof of work protects the chain. Never point these tools at a node you do not own.
