# Aztec fees at a billion wallets — measured, 2026-09-18

**The question (founder):** *measure Aztec fees with 1 billion users.* This follows the Aleo run
(`../l2_cost/`) and the Noir prover run (`../noir_cost/`).

⛔ **Measured, not designed.** An Aztec fee is **gas units** (set by the protocol) × **price
per unit** (set by the market). The gas units were measured on a local Aztec network; the
price was read live from Aztec mainnet. `[MEASURED]` / `[LIVE]` / `[DERIVED]` / `[ASSUMED]`
as elsewhere in `bench/`.

## Setup

- **Aztec 5.2.0**, the native (Docker-free) toolchain, installed to `~/.aztec`.
  ⚠️ The installer edits the shell profile. It was run with `~/.bashrc` backed up and then
  restored, and `~/.zshrc` was untouched: **both are byte-identical to before** (md5 checked).
- **Local network:** `aztec start --local-network` (node, PXE and a bundled L1).
- **Mainnet:** `https://aztec-mainnet.drpc.org` (public dRPC endpoint). It reports
  **`nodeVersion 5.2.0`, `l1ChainId 1`**, the same version measured locally, so the gas
  schedule is the same.
- Scripts: `run_txs.sh` (deploy + the three transactions), `estimate_gas.sh`.

## What an AGC spend is, on Aztec

Aztec's standard **Token** contract has the closest ready-made shape. **`transfer_to_public`**
consumes a private note and **enqueues a public write to a balance map**. That is an AGC spend
in structure: a private debit, plus a public credit to a city's counter. `transfer`
(private → private) is the baseline. ⚠️ **A proxy, not AGC's contract.** AGC has none.

## Gas — `[MEASURED]` on the local network

| transaction | effects on chain | L2 gas | DA gas | client-side time (laptop) |
|---|---|---|---|---|
| private `transfer` | 3 notes, 5 nullifiers, 1 public write, 6 logs | **562,600** (charged) | 0 billed | ~27 s |
| **`transfer_to_public`** (AGC proxy) | 2 notes, 5 nullifiers, 2 public writes, 3 logs | **744,346** (simulated) · **799,421** (charged) | 864 (simulated) | ~23 s |

**The local fee was exactly `gas × 75,696,000,000`, an integer for every transaction.** That is
how "charged" gas was recovered from the fee. Simulated gas comes from the PXE's own
`gasUsed.billedGas`. Most of the client-side time is proving, done on the user's device.

## Price — `[LIVE]` from Aztec mainnet, 2026-09-18

| | |
|---|---|
| `feePerL2Gas` | **2,316,238,202,014** (fee-juice units, 18 decimals) |
| `feePerDaGas` | **0** |
| AZTEC token | **$0.01489** ([CoinGecko](https://www.coingecko.com/en/coins/aztec)) · circulating 2.928B |
| mainnet block height | 89,204 |

Fees are paid in the AZTEC token, bridged from L1
([Aztec docs — Fees](https://docs.aztec.network/developers/docs/concepts/fees)).

## The result — `[DERIVED]`

| | per transaction | per wallet per year (1 payment/month) | **at a billion wallets** |
|---|---|---|---|
| private transfer | 1.30 AZTEC · **$0.019** | $0.23 | **~$233M / yr** |
| **AGC-shaped spend** | 1.72–1.85 AZTEC · **$0.026–0.028** | **$0.31–0.33** | **~$308–331M / yr** |

## 📐 What the numbers say

1. **Per transaction it looks cheap: about 2.7 cents.** Per wallet per year, about 30 cents.
2. **At a billion wallets it is ~$300M a year, paid to Aztec's network.** That is **~30× the
   Aleo L2 estimate** and **~5,000× the Noir batch-prover estimate**
   (`../noir_cost/`, design A).
3. ⛔ **And that dollar figure cannot actually happen.** A billion wallets need **~20.7 billion
   AZTEC a year in fees, 7× the entire circulating supply.** Demand like that would move the
   token's price, so **the dollar figure is only today's snapshot, not a forecast.**
4. ⛔ **Aztec cannot carry the load at any price.** AGC at 1B needs **386 tx/s**. Aztec Alpha
   runs at **~1 TPS**; the Beta target is **10+ TPS** for 2026–27
   ([Aztec — Announcing Ignition](https://aztec.network/blog/announcing-ignition);
   [CoinGecko — What is Aztec](https://www.coingecko.com/learn/what-is-aztec-network-ethereum-privacy-layer-2)).
   **That is 386× over today's capacity, and 39× over the target.** With congestion pricing
   (EIP-1559-style), fees would rise far above the measured minimum long before that.
5. **Who is paid:** Aztec's sequencers and provers, in the AZTEC token, and through them
   Ethereum. **Everything outside AGC.** By the Monero test this fails the same way Aleo
   does, only more so.

## Where this leaves the three bases, at a billion wallets

| | AGC's cost | paid to | can it carry 386 tx/s? |
|---|---|---|---|
| **Aleo L1** | 2,139 µc/tx · 25.7M credits/yr | Aleo validators | ❌ 7.7× over |
| **Aleo + AGC L2** | ~$10M/yr proving + 0.5–11M credits | Aleo + cloud | ⚠️ with a trusted operator |
| **Aztec** | **~$300M/yr** (today's price) | Aztec + Ethereum | ❌ 386× over today |
| **Noir on AGC's own chain** (users prove, validators verify) | ~4 cores/validator + 46 Mbit/s | **AGC's own validators, in AGC** | ✅ compute; ⚠️ bandwidth-bound |

## ⬜ Not measured / caveats

- ⬜ **An AGC contract on Aztec.** The Token contract is a proxy; a real AGC spend adds a
  `k`-table read and a city-counter write, which should be a small difference.
- ⚠️ **`feePerL2Gas` is today's minimum.** It floats with L1 gas prices and congestion.
- ⚠️ **DA priced at 0** on mainnet today. If that changes, the AGC spend's 864 DA gas starts
  to cost.
- ⚠️ **Client proving took ~23–27 s on a laptop.** On a phone it would be longer; not measured.
- ⚠️ Aztec's own limitations page: circuits *"remain under-constrained"*, stack unaudited
  (`../../archive/eras/aleo/base-comparison.md` §3). **Nothing here changes that.**
- ⛔ **None of this touches `I-9`.**
