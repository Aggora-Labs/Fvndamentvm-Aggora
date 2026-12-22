# Story 19.16: the real P2Pool, xmrig and monerod against agc_node (D-834) `[CANDIDATE]`

Written by `testnet/scripts/p2pool_real_report.py` from what the run kept beside this file; every number is a count of lines or answers in those files. Nothing here clears I-9; a run that works is evidence about this one setup, not proof that a launch pool will.

**Verdict: EACH CHAIN ACCEPTED ITS OWN (⚠️ on rung 5 regtest-netflag-relay, which is NOT the spec's configuration: P2Pool reached monerod through the netflag relay).**

| | |
|---|---|
| command | `testnet/scripts/p2pool_real.sh --step 2 --threads 2 --randomx-mode light --max-minutes 60` |
| rung the run used | 5 regtest-netflag-relay |
| start, end (UTC) | 2026-12-11T17:02:11Z, 2026-12-11T17:12:51Z |
| stopped because | 20 accepted AGC blocks and 5 accepted Monero blocks |
| commit | `299d1f00f6c20c3d7f7c39cfac5d2119818abd11` (13 lines of `git status --porcelain`) |
| machine | {"host": "server", "cpu": "Intel(R) Core(TM) i7-8700 CPU @ 3.20GHz", "nproc": 12, "mem_total_mb": 15340, "mem_available_mb_at_start": 12113} |
| agc_node sha256 | `49c69bfe3cad73c17ffd6bf1f6793b8a7ff633b570a37c3d1fee61dcbbdecfe2` (LocalNet, `localnet-free-difficulty`) |
| P2Pool | `P2Pool v4.18.1 (built with clang/22.1.8_p2pool from abc8335 on 2026-09-22)`, sha256 `06f7c183cf8e5dc55965a4640fd4de5fa48a3abbd3f941726fb58da7e66a9f2d` (the maintainer's release binary, unmodified) |
| xmrig | `XMRig 6.27.0`, sha256 `d4eeeea12d4c0f2e9e5c1e5421c7993f2627af00521465c9ad942457e519888c`, 2 threads, RandomX light mode |
| monerod | `Monero 'Fluorine Fermi' (v0.18.5.1-release)`, sha256 `9b3b2676ea7868c1a7186feea9569c2cf7683ae79d2fcc769c846a91c810a1f5`, `--regtest` at natural difficulty |
| sidechain min_diff | 1,000 |
| Monero blocks accepted by monerod (P2Pool's `BLOCK ACCEPTED` lines) | 11 |
| monerod's height: start, end, moved by | 1, 12, 11 |
| Monero blocks found by P2Pool / refused by monerod | 11 / 0 |
| AGC solutions the node answered accepted (its log; the tap's `status: accepted`) | 22; 22 |
| the node's tip height at the end | 22 |
| aux blocks the node accepted: also a Monero block / not a Monero block (the pairing is by P2Pool's log time, within 5 ms, NOT by block hash; shares the node refused as already accepted, -32002, are left out of the second number) | 11 / 11 (P2Pool logged 12 not-Monero aux finds, 1 refused as a duplicate) |
| monerod difficulty: start, mid-run (the run was shorter than an hour), end | 1, 4,063, 6,787 |
| the node's aux_diff: start, mid-run, end | 1, 2, 3 |
| non-loopback listeners at the end | none |

## The node's refusals (the tap's request log: the node's own texts)

| code | count | text |
|---|---|---|
| -32002 | 1 | no template with this aux_hash is held: it was already accepted |

Requests by method: `{"merge_mining_get_chain_id": 1, "merge_mining_get_aux_block": 733, "merge_mining_submit_solution": 23}`; label lengths P2Pool sent with `merge_mining_get_aux_block`: `{9: 733}`.

P2Pool's own words on failed aux submits: 'no template with this aux_hash is held: it was already accepted' x1

## The long-form facts (T5)

- P2Pool's Monero templates (its `BlockTemplate final reward` lines): 58; outputs per coinbase {1: 58}; the template weight (the coinbase's own weight when no transaction is included) 123 to 123. AGC's bound on the coinbase prefix is `MAX_MONERO_COINBASE_PREFIX_SIZE` = 44,052 bytes (1,000 outputs); see `reward-split.md` (e) for how far P2Pool can go.
- `merge_mining_submit_solution` request bodies: 23, 829 to 829 bytes. The stored size of AGC's `pow_data` per block is not read by this run (the node exposes no such figure).
- From P2Pool's last Monero template to the node's `accepted` answer (P2Pool's log time to the tap's time; 22 solutions): min 0.018 s, median 0.036 s, max 1.188 s.
- A solution for a template the node no longer held (`-32003`): none answered so in this run.
- The node's `aux_diff` as served (start, mid or one hour, end): 1, 2, 3; the sidechain's `min_diff` 1,000.
- The long label (D-858): P2Pool given the throwaway wallet's 1,186-character pair address as its `--merge-mine` label for 60 s. Label lengths it then sent: `{0: 113}`; the node's answers: -32602: the address label is empty (P2Pool drops an address over 763 characters); set merge_mining_allow_empty_label to accept it (x113) (`step2/run/tap-longlabel.jsonl`, `p2pool-longlabel.log`).

## Files

- [`pins.md`](pins.md): T0: the pins, the signatures checked, the probes
- [`step1.md`](step1.md): step 1: P2Pool's Tari mode against agc_node
- [`reward-split.md`](reward-split.md): T6 (LS-8): how P2Pool treats an aux chain's reward, and the coinbase bound
- `step2`: step 2: one attemptN.md per rung, `run/` the mining run's logs and the chains' final answers
- step1 rungs: `attempt1.md`, `attempt2.md`, `attempt3.md`, `attempt4.md`, `attempt5.md`
- step2 rungs: `attempt1.md`, `attempt2.md`, `attempt3.md`, `attempt4.md`, `attempt5.md`

## What this does not claim

One machine, loopback, one miner, one P2Pool node with no peers on a private sidechain: it shows that the real P2Pool, xmrig and monerod and AGC's node agree on one coinbase at natural difficulty. It is not propagation, not a pool of many miners, and P2Pool's payouts and p2p network are not exercised. The AGC side is LocalNet's free-difficulty profile (Story 19.13b), whose difficulty starts at 1 and rises at most 1.010 a block.

## Why the run is on the relay rung, and the ways on (read by the dev session of Story 19.16, 2026-12-11)

**The pinned P2Pool refuses every private Monero chain the spec names.** Each rung's own record is `step1/attemptN.md` and `step2/attemptN.md` (P2Pool's command, monerod's `get_info`, the decisive log lines); both steps tried every rung in order and got the same answers.

| rung | monerod | P2Pool's wallet / sidechain | what P2Pool did |
|---|---|---|---|
| 1 | `--regtest`, natural difficulty | mainnet address, `min_diff` 100,000 (P2Pool refuses less on a mainnet sidechain: `side_chain.cpp:2605-2612`) | stopped: "monerod is on invalid, but you're mining to a mainnet sidechain", then `panic at /p2pool/src/p2pool.cpp:1634` |
| 2 | `--regtest` | testnet address, `min_diff` 1,000 | the same check, "testnet sidechain" |
| 3 | `--regtest` | stagenet address | the same check, "stagenet sidechain" |
| 4 | `--testnet` from genesis, offline | testnet address | accepted the network, then hung at 100 % of one core after "parsed block header for height 0" |
| 5 | `--regtest`, reached through `p2pool_real_relay.py --mode netflag` | testnet address | started its merge-mining client and mined |

Why, from the pinned source: P2Pool reads `get_info`'s `mainnet`, `testnet` and `stagenet` flags and refuses any chain where the one matching its sidechain's network is false (`src/p2pool.cpp:1601-1635`); a regtest `monerod` answers all three false (its `nettype` is `fakechain`). On a testnet chain from genesis every block's RandomX seed hash is all zero until RandomX starts (testnet's v12 at height 1,308,737, P2Pool's own copy of the table in `external/src/hardforks/hardforks.cpp`; the spec's "about a million" was low), and P2Pool's hasher returns early on an all-zero seed (`src/pow_hash.cpp:130-131`) while its start-up waits for that seed to be set (`:290-292`): it never gets past start-up.

**Rung 5 is NOT the spec's configuration.** The relay is a loopback HTTP proxy between P2Pool and `monerod`'s RPC port that rewrites, in `get_info`'s answer only, `mainnet`/`testnet`/`stagenet`/`nettype` to say "testnet" (every rewrite is logged in `step2/run/netflag.jsonl` with the value it replaced). Every other request and answer passes byte for byte, and ZMQ goes to `monerod` directly. P2Pool and `monerod` are the pinned programs, unmodified; `monerod` still validates every block P2Pool submits by its own regtest rules, and P2Pool still builds its templates from `monerod`'s own `get_block_template`. What the relay changes is one answer to one question: in the mining run P2Pool asked `get_info` twice, both at start-up, and every one of the other 23 requests it made of monerod through the relay (`get_version`, `get_miner_data`, the header reads, 11 `submit_block`) passed unchanged (`step2/run/netflag.jsonl`). Whether a result reached that way counts as "the real P2Pool on a private chain" is the room's (DW-2076).

**The ways on, with what each costs** (none taken here; the stop rule):
1. **Accept the relay rung** (this record): no new work; the cost is a ruling that a rewritten network flag does not change what is shown.
2. **A patched P2Pool**: one condition at `src/p2pool.cpp:1624-1628` to accept `nettype: fakechain`, and a build of P2Pool from the pinned source with its submodules (already on server, `~/.cache/agc-testnet/p2pool-v4.18.1/`; not timed here). Cost: it is no longer the maintainer's binary that a launch pool would run, which is what the epic asks to see.
3. **A Monero chain whose hard-fork table reaches RandomX**: copy the public testnet or stagenet chain once (several GB, `monero-blockchain-import` or a synced `--data-dir`), then run `monerod --offline` on it. Cost: one public download and hours of import, and that chain's own difficulty: a CPU miner at the run's hash rate would find a Monero block rarely, so "5 Monero blocks" could take days. A private chain with a custom hard-fork table is `monerod` source work (the stop rule forbids editing monerod).

**For Story 4.6 and Story 6.1:** any private rehearsal of merge-mining with the real P2Pool meets the same wall; the choice above is theirs too.

## Read from the run's logs (the dev session, 2026-12-11)

- **23 aux solutions, 22 accepted, 1 refused `-32002`.** At 17:08:50.53 P2Pool's one miner sent a second share on the job of a template the node had just accepted (20 ms later, before P2Pool had fetched the next aux template); P2Pool submitted it and the node answered "no template with this aux_hash is held: it was already accepted" (`step2/run/p2pool.log`, the WARNING line; the tap's record). No AGC block was lost and none was applied twice: the node's tip (22) equals its accepted count (22).
- **No `-32003`** (a solution for a template whose parent is no longer the tip) was answered in this run: with one P2Pool node and one AGC node nothing else moved AGC's tip between a template and its solution. Not shown.
- **12 AGC blocks came from shares that were not Monero blocks**, once monerod's difficulty (833, then 1,782, 4,063, 6,787) passed the sidechain's 1,000 while the node's `aux_diff` stayed at 1 to 3; the other 11 came from the same share as a Monero block (P2Pool checks the Monero difficulty first, then the aux one, for one share: `stratum_server.cpp:428-450`).
- **The long label:** given the 1,186-character pair address, P2Pool started, logged no word about the address being dropped, and sent `address: ""` in each of its 113 `merge_mining_get_aux_block` requests in 60 s; the node refused each with `-32602` and its D-858 text (`step2/run/tap-longlabel.jsonl`). P2Pool's own log shows the refusal only as "merge_mining_get_aux_block RPC call failed: an unknown error occurred", 113 times, without the node's text (`step2/run/p2pool-longlabel.log`): an operator who gives P2Pool a long address sees no reason in P2Pool's log, only in the node's answer. As D-858 says: the address arrives empty.
- **Throughput is not measured here:** xmrig ran 2 threads in RandomX light mode beside the server's other work (the orchestrator's local CI was running), so the hash rate says nothing about a launch.
