# Story 19.16, step 1: P2Pool's own `--merge-mine tari://` mode pointed at agc_node

Made by `testnet/scripts/p2pool_real.sh --step 1` from 2026-12-11T16:34:16Z to 2026-12-11T16:41:51Z. `[CANDIDATE]`; nothing here clears I-9.

- Programs: `{"repo_head":"299d1f00f6c20c3d7f7c39cfac5d2119818abd11","agc_node_sha256":"49c69bfe3cad73c17ffd6bf1f6793b8a7ff633b570a37c3d1fee61dcbbdecfe2","p2pool_sha256":"06f7c183cf8e5dc55965a4640fd4de5fa48a3abbd3f941726fb58da7e66a9f2d","p2pool_version":"P2Pool v4.18.1 (built with clang/22.1.8_p2pool from abc8335 on 2026-09-22)","monerod_version":"Monero 'Fluorine Fermi' (v0.18.5.1-release)"}`
- Rungs tried (each `step1/attemptN.md`): attempt1.md attempt2.md attempt3.md attempt4.md attempt5.md
- The rung P2Pool's merge-mining client started on: 5 regtest-netflag-relay
- Non-loopback connections of the run's processes: none; non-loopback listeners: none

## P2Pool's Tari client, verbatim (loglevel 5)

The first 15 lines (the whole log is `step1/p2pool-tari.log`):

```
NOTICE  2026-12-11 16:39:50.0309 MergeMiningClientTari event loop started
NOTICE  2026-12-11 16:39:50.0349 MergeMiningClientTari worker thread ready
NOTICE  2026-12-11 16:39:50.0379 MergeMiningClientTari new connection from 127.0.0.1:36230
NOTICE  2026-12-11 16:39:50.0380 MergeMiningClientTari connecting to 127.0.0.1:28711
NOTICE  2026-12-11 16:39:50.0381 MergeMiningClientTari new connection to 127.0.0.1:28711
WARNING 2026-12-11 16:39:50.0409 MergeMiningClientTari GetTipInfo failed: , channel state = READY
WARNING 2026-12-11 16:39:50.5372 MergeMiningClientTari GetTipInfo failed: , channel state = READY
WARNING 2026-12-11 16:39:51.0378 MergeMiningClientTari GetTipInfo failed: , channel state = READY
WARNING 2026-12-11 16:39:51.5371 MergeMiningClientTari GetTipInfo failed: , channel state = READY
WARNING 2026-12-11 16:39:52.0389 MergeMiningClientTari GetTipInfo failed: , channel state = READY
WARNING 2026-12-11 16:39:52.5379 MergeMiningClientTari GetTipInfo failed: , channel state = READY
WARNING 2026-12-11 16:39:53.0410 MergeMiningClientTari GetTipInfo failed: , channel state = READY
WARNING 2026-12-11 16:39:53.5378 MergeMiningClientTari GetTipInfo failed: , channel state = READY
WARNING 2026-12-11 16:39:54.0389 MergeMiningClientTari GetTipInfo failed: , channel state = READY
WARNING 2026-12-11 16:39:54.5388 MergeMiningClientTari GetTipInfo failed: , channel state = READY
```

Every distinct line of P2Pool's Tari client over the 120 s, with its count (timestamps cut):

```
    248 MergeMiningClientTari GetTipInfo failed: , channel state = READY
      1 MergeMiningClientTari worker thread ready
      1 MergeMiningClientTari new connection to 127.0.0.1:28711
      1 MergeMiningClientTari new connection from 127.0.0.1:36230
      1 MergeMiningClientTari event loop started
      1 MergeMiningClientTari connecting to 127.0.0.1:28711
```

## agc_node's answer to each Tari method, asked directly (an empty request over gRPC, HTTP/2; status and message as the node sent them)

| method | the node's answer |
|---|---|
| `GetTipInfo` | HTTP/2 200  grpc-status: 12 |
| `GetNewBlockTemplateWithCoinbases` | HTTP/2 200  grpc-status: 12 |
| `SubmitBlock` | HTTP/2 200  grpc-status: 12 |

What agc_node logged in the same window for those methods (`grpc.log`, and `base_layer.log` lines naming one, its configuration dump left out):

```
```
(Nothing above means the node logged nothing for those calls.)

## Consequence for Story 4.6

_Read by the dev session of Story 19.16, 2026-12-11, from the log above and the pinned source._

**What happened.** On every rung the spec names (regtest at natural difficulty with a mainnet, testnet or stagenet address; a private testnet from genesis), P2Pool never reached its merge-mining client, so no call reached agc_node at all (`attempt1.md` to `attempt4.md`). On the one rung that tells P2Pool the regtest chain is "testnet" (`attempt5.md`, the netflag relay: not the spec's configuration), P2Pool's Tari client connected to the node's gRPC port (channel `READY`) and asked `GetTipInfo` every 0.5 s for the whole 120 s; every call failed with an empty message, and P2Pool never went on to `GetNewBlockTemplateWithCoinbases` or `SubmitBlock`, which it calls only after a tip it can compare (`src/merge_mining_client_tari.cpp:478-493` at the pin). Asked directly, agc_node answers all three methods with gRPC status **12, UNIMPLEMENTED** and no message: its `BaseNode` service has no such methods (`node/applications/minotari_app_grpc/proto/base_node.proto` lists `GetAgcTip`, `GetAgcBlockTemplate`, `SubmitAgcBlock` and the rest, none of Tari's three; the names survive only in the gRPC allow-list enum, `grpc_method.rs`). P2Pool kept trying and never gave up.

**What Story 4.6 would have to implement for this mode, and what it would not.** To serve P2Pool's Tari mode, agc_node would have to implement Tari's own `GetTipInfo` (a `TipInfoResponse` with Tari's chain metadata), `GetNewBlockTemplateWithCoinbases` (a Tari-format block template whose coinbase pays P2Pool's `address` string with `value` 1, plus `tari_unique_id` and `merge_mining_hash`) and `SubmitBlock` (a Tari `Block` message carrying the Monero proof of work): that is, speak Tari's block and coinbase format, which AGC's block is not, and take the payee from P2Pool's address again, which D-858 ruled out (a 1,186-character pair address, measured in step 2, does not fit P2Pool's request). It would **not** have to implement anything of the JSON-RPC route, which Stories 19.14 and 19.15 built and step 2 uses. **So the Tari mode is not a cheaper way in for AGC**: the cheapest step's answer is "unimplemented, and implementing it means a second, Tari-shaped block interface"; the JSON-RPC route stands.
