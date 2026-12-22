# Story 16.7: `agc_sign` on ten processes (2026-11-15)

`[CANDIDATE]`; nothing here clears I-9. **LocalNet only, with PUBLISHED, worthless keys.** Loopback proves agreement, not propagation.

What these runs show: the one offline signing tool (`agc_sign`, Story 16.7, DW-707) signs a Foundation payment over the digest the node itself computes, and ten `agc_node` processes take it, in the two Foundation signer sets that exist on LocalNet.

## Run A: the 1-of-1 published key (`run-a-1of1.json`, `run-a-1of1.leg.log`)

```
testnet/scripts/up.sh --build --nodes 10 --monero regtest        # binaries carry localnet-foundation-signer: 1-of-1
python3 testnet/scripts/agc_live.py authority-sign
testnet/scripts/down.sh
```

Inside the leg, with a hex-seed file of `AGC-LOCALNET-WORTHLESS-FDN-KEY-1` written to `testnet/run/authority-sign/`:

```
agc_sign foundation-pay --network localnet --seq 0 --amount 10000000000 --to-pk <00..01> --purpose "agc_sign ten-node leg, payment 0" --expiry-height 10000000 --key-file <seed 1> --out pay-0.hex
agc_sign verify --network localnet @pay-0.hex          # "the LocalNet Foundation signer set accepts its 1 signature(s) (threshold 1)"
agc_sign submit --grpc 127.0.0.1:<node 5> @pay-0.hex   # node 5 mines nothing; the payment is relayed
agc_miner ... node 0                                   # one block, mined elsewhere
```

Result: PASS. The payment (200 bytes) landed; `paid` is 1 and one Foundation digest on all ten nodes (`require_foundation_agreement`); every node's kept block holds the exact payment bytes; a replay of sequence number 0 is refused by the node (`the payment's sequence number is 0 but the account expects 1`); all ten nodes agree at every height 0..4 and every engine is healthy.

## Run B: the published 2-of-3 set (`run-b-2of3.json`, `run-b-2of3.leg.log`)

```
AGC_FOUNDATION_MULTISIG=1 testnet/scripts/up.sh --build --nodes 10 --monero regtest    # localnet-foundation-multisig
python3 testnet/scripts/agc_live.py authority-sign
testnet/scripts/down.sh
```

Inside the leg, with hex-seed files of seeds 1 to 3:

```
agc_sign foundation-pay ... --partial --signer-index 0 --key-file <seed 1> --out pay-0-part0.hex
agc_sign foundation-pay ... --partial --signer-index 2 --key-file <seed 3> --out pay-0-part2.hex
agc_sign combine @pay-0-part0.hex @pay-0-part2.hex --network localnet --out pay-0.hex
agc_sign verify --network localnet @pay-0.hex          # "accepts its 2 signature(s) (threshold 2)"
agc_sign submit --grpc 127.0.0.1:<node 5> @pay-0.hex
```

Result: PASS. The payment (268 bytes, two signatures) was mined at node 0; `paid` is 1 and one digest on all ten nodes; every node's kept block holds the exact bytes (so the block carries the payment with its two signatures); the nodes' Foundation set read is 3 signers at threshold 2.

Then, for sequence number 1 (so only the signatures are wrong), three hand-made items were submitted and the NODE refused each, its reason recorded in the result and the log:

| Item | The node's reason |
|---|---|
| a single partial `[(0,s0)]` | `1 valid signatures, the threshold is 2` |
| the same signer twice `[(0,s),(0,s)]` | `the signer indices are not strictly increasing (index 0 after 0)` |
| out of order `[(1,s1),(0,s0)]` | `the signer indices are not strictly increasing (index 0 after 1)` |

The Foundation's `paid` counter did not move after the three refusals. All ten nodes agree at every height 0..4.

## What was NOT done

⛔ **A payment signed with TestNet's own Foundation key accepted on ten nodes is NOT DONE.** TestNet's Foundation key is a genesis input (`FOUNDATION_GENESIS_SIGNER_KEY_TESTNET`, a line of the TestNet manifest), so a TestNet whose Foundation key is a throwaway key is a TestNet genesis move, and `up.sh` runs `--network localnet` only. It is a runbook for the founder: `docs/authority-keys.md` §12.3.

## The build afterwards

Run B left `node/target/release` with the multisig feature. It was rebuilt with the plain `up.sh --build` feature set (`--features localnet-foundation-signer`: 1-of-1) so later legs see the 1-of-1 build; `up.sh` says which set a binary carries (`localnet-foundation-multisig: ON/OFF`, and `localnet_foundation_signer` in `testnet.json` reads `on` or `on-multisig`).
