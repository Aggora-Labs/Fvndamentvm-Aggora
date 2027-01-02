# AGC — the design, from the ground up

> ### 📐 Written 2026-09-18 by the Professor, at the founder's request, from Jean's review
>
> **This is the authority.** It replaces the Aleo design, archived intact in
> [`../archive/eras/aleo/`](../archive/eras/aleo). It is written from
> [`../archive/eras/monero/AGC-core-requirements.md`](../archive/eras/monero/AGC-core-requirements.md), the document
> built to survive a change of framework, and it has now survived two.
>
> **The founder's priorities, in his order:**
> 1. **Every transaction cost is paid in AGC, and to nobody outside AGC.**
> 2. **That cost stays low.**
> 3. **Demurrage from a billion wallets to 1 of 28,414 cities is accounted for exactly.** (the founder said
>    15,000 before D-9 froze a 34,100-city roster; D-806 made it 28,536 on 2026-11-13 and D-808 28,414 the same day, landed with Story 1.24; `CITY_COUNT` is defined in `mechanisms.md` §2.)
>
> ⛔ **Epistemic levels are on every claim.** `[DECIDED]` is the founder's call. `[MEASURED]` came
> out of running code in [`../bench/`](../bench). `[DERIVED]` is reasoning. `[INHERITED]`
> is carried from an earlier plan, with its source. `[CANDIDATE]` is proposed and undecided.
> `[OPEN]` is undecided with no proposal.
>
> ⛔ **Nothing here clears `I-9`.** Every circuit in this design gets an external audit
> before mainnet.

---

## 0. The design in one screen

| | | |
|---|---|---|
| **Base** | **AGC's own chain** | `[DECIDED 2026-09-18]` D-8 |
| **Security** | **Proof-of-work, merge-mined with Monero.** Miners earn **the block reward (Monero's schedule, factor 22: main curve ends year 23) plus AGC fees** | `[DECIDED 2026-09-18]` D-8, D-10, D-11 |
| **Early defence** | Founder-multisig **checkpoints**, which can vouch for history and cannot move money | `[INHERITED — archive/eras/monero/architecture.md §10.2; I-8]` |
| **Proofs** | **PLONK on gnark (BN254, KZG on Aztec's Ignition setup), zero-knowledge**; **778 B a payment on the wire, 822 B with two inputs** (D-233, D-234; Story 14.8 cut the code over). *History, before D-233 (2026-11-06): Noir / UltraHonk, a 6,528 B proof in a 6,920 B payment (D-33), see §3.3.* The user proves their own spend; **every node verifies every proof** | `[DECIDED 2026-09-18]` D-8 · transcript `[DECIDED 2026-09-24]` D-22 · wire form `[DECIDED 2026-09-27]` D-33 |
| **Fees** | **AGC, charged per byte**, paid from the spent note inside the proof; **block size capped** | `[DECIDED 2026-09-18]` D-8 |
| **Demurrage** | **Flat 0.5%/month, every age**; no refresh; exact integer rule; `k(n)` from a frozen table | `[DECIDED]` D-7 · table `[DECIDED]` D-6 |
| **Accounting** | Each spend publishes **`(city, owed)`**, which is added to that city's public counter. 📐 *Story 24.7a, 2026-12-09: the age is private since the cutover; before it a spend published `(city, owed, age)`, and K-2's acceptance of publishing the holding time is history for the age (§7).* | `[DECIDED]` D-8 · K-2 accepted (its age half: history, D-837, D-909) |
| **Phase 1** | ⛔ **FOUR** mechanisms: **annual city deposit**, **demurrage routing**, **staged city payout**, and ⛔ **the Foundation** (§6a) | `[DECIDED 2026-09-17]` D-2 · ⛔ **Mechanism 4: D-66 … D-74, 2026-10-08** |

**The cost of one payment, as measured on the built stack:** proving takes **about 1.5 to 1.7 s on 12 threads (about 1.2 s on 4), 4.1 s on one thread** (the build server, one-input circuit, the prove alone; `[MEASURED — ../circuits/plonk/results/measure.txt]`; a whole `agc_prover` run with key load and compile is about 1.9 s wall, Story 14.6's spec) and **2.5 s on all cores of a Galaxy A36, 14.1 s on its four slow cores alone** (`[MEASURED — ../docs/research/phone-proving.md, ../testnet/results/story-3-6/]`; Story 3.6 closed the phone question); each node verifies in **about 1.9 ms** in process (median; 1.86 to 1.90 ms measured, the budgets use 1.95: `[MEASURED — ../plonk-verifier/README.md, Speed: four runs of tests/speed.rs on the i7-8700]`). The transaction is **778 B** (one input) or **822 B** (two inputs, used only when no single note can pay) `[MEASURED — ../circuits/plonk/README.md, test TestLayoutIsD234]`, and 12 bytes of it is demurrage accounting per spent note. 📐 *Story 24.7a, 2026-12-09: since the cutover the accounting is 10 bytes a spent note (`city` 2, `owed` 8; the age is private) and a payment is 751 B (one input) or 793 B (two inputs) for a repeat payment, 1,551 B or 1,593 B for a first one (`consensus-register.md` A27, `circuits/plonk/README.md`); the 778 B and 822 B and 12 bytes here are the layout before it, and §9's sizing rows are not yet re-derived.*
*History, before D-233 (the Noir / UltraHonk stack Story 14.8 removed): 0.33 s to prove on a laptop, 5.9 ms to verify, 6,920 B a transaction (`../archive/experiments/noir-cost/`, `../archive/experiments/noir-proof-size/`; D-33).*

---

## 1. What AGC is, and the whole of Phase 1

`[INHERITED — archive/eras/monero/AGC-core-requirements.md §1]` **A privacy-preserving currency whose
coins lose value if held, where the lost value funds a city the holder chooses.** Cities
spend that fund on local work, decided on a pseudonymous social layer (aggora.org) and paid
on-chain. ⛔ **`[SUPERSEDED — D-9, 2026-09-18]`** *Every place on Earth is valued the same*
no longer holds: Mechanism 1 mints by population zone, fixed at genesis. See §5.1.

> ⭐ **NORMATIVE SOURCE: [`mechanisms.md`](mechanisms.md) (v1.0) WINS on the four mechanisms** (D-78). The sections
> below are the **design narrative** — why each mechanism is shaped as it is. ⛔ **Where a RULE or a CONSTANT differs,
> `mechanisms.md` is correct and this file is to be corrected.** ⛔ **Do not define a mechanism constant here.**

**Phase 1 is FOUR mechanisms.** `[DECIDED 2026-09-17; ⛔ Mechanism 4 added 2026-10-08 — D-66/D-67/D-69/D-70]`
**Three move money through the 28,414 city treasuries — two in, one out — and the fourth is a separate entity, the
Foundation, funded by issuance.**

1. **Mechanism 1: the annual city deposit.** Every roster city accrues a fixed amount **set
   by its population zone at genesis, and never changed.** §5. `[DECIDED — D-9]`
2. **Mechanism 2: demurrage routing.** Coins lose value as they sit. When a coin moves, the
   lost value goes to **one city the holder chooses** in their wallet. §4.
3. **Mechanism 3: the city payout.** A treasury pays an individual **for work, in stages**:
   25%, 50%, 75% and 100%, against signed progress attestations. §6.
4. ⛔ **Mechanism 4: the Foundation.** A **public account holding coins**, funded by **3,000,000 AGC a year** of
   issuance, which **pays demurrage like any holder** — that decay going to **300 cities a month** — and **pays the
   people who propagate AGC**. §6a. `[DECIDED — D-66 … D-70]`

**Two layers, and Mechanism 3 is the only place they touch.** `[DECIDED 2026-09-17]` D-3.
**aggora.org** decides *whether* money flows, to *whom*, and *why*; it holds no money.
**The chain** holds the money, decides nothing, and enforces that the arithmetic is exact
and that no approval is used twice.

**Deferred, not rejected:** Air, Water, Fire, and blind authorisation (C-4).
[`../archive/eras/aleo/reset-2026-09-17.md`](../archive/eras/aleo/reset-2026-09-17.md). K-4 (§8), which
would have barred a flow paying *miners* from new coins, **was overridden by D-10**: miners earn
the block reward (§2.2), and the dilution is accepted, as in Monero.

---

## 2. The chain

### 2.1 AGC's own chain, because it is the only base where the fee stays in AGC

`[DECIDED 2026-09-18 — the founder]` **Measured on every alternative, for a billion wallets
making one payment a month (386 payments/s):**

| base | who is paid | at 1B wallets | carries the load? |
|---|---|---|---|
| Aleo, directly | Aleo validators, in credits | 25.7M credits/yr | ❌ 7.7× over the whole chain |
| Aleo + an AGC-run L2 | Aleo + cloud provers | ~$10M/yr proving + credits | ⚠️ operator sees every payment |
| Aztec | Aztec + Ethereum, in AZTEC | ~$300M/yr at today's price | ❌ 386× over today |
| **AGC's own chain** | **AGC's own miners, in AGC** | **~4 cores and 21 Mbit/s per node** (26 before D-33, 46 before D-22; history: at 778 B, 1.95 ms and the 60 s block, ~0.75 cores and ~2.4 Mbit/s, §9) | ✅ compute · ⚠️ bandwidth (§9) |

`[MEASURED — ../archive/experiments/aleo-upkeep/RESULTS.md, l2_cost/, noir_cost/, aztec_cost/]`

📐 **Why this does not repeat D-1's mistake.** AGC left Monero because the cost of proving
city membership lived *inside the proof* and scaled with the roster: 937 KB and 75 ms per
output. **That cost no longer exists.** The holder *declares* a city (§4.5), so nothing about
location is proved, and the proof is the same size at any roster. **The lesson of D-1 was
never "don't run your own chain." It was "don't put per-transaction cost inside the proof
where it scales."**

📐 **And why D-5's objection to Noir no longer applies.** D-5 rejected Noir because *"it has
no state, so the counters and the `k` table go back inside the circuit."* That assumed Noir
running on someone else's chain. **On AGC's own chain the node software is the state
machine:** counters and the `k` table live in consensus code, outside any proof, exactly as
they did on Monero. `[DERIVED]`

### 2.2 Security: proof-of-work, merge-mined with Monero

`[DECIDED 2026-09-18 — the founder chose "the one that is cheapest", after Jean's review]`

Monero miners mine AGC at the same time, with hashrate they already run, and are paid in AGC
fees on top. **Merge-mining with Monero is an existing, working model** (Tari does it).

| option | cost to run | what it costs to capture | why not |
|---|---|---|---|
| fixed validator set | lowest | coerce a majority of named operators | names holders to a hostile state |
| proof-of-stake in AGC | low | buy a majority of stake | ⛔ the richest govern, which inverts the equal-mint purpose |
| standalone PoW | highest | rent more hash than honest miners | expensive to run, cheap to rent at launch |
| **merge-mined PoW** | **~zero extra** | **a large Monero pool, at ~zero cost** | **chosen; M-1 below** |

📐 **Jean's rule under the table: what it costs to run is roughly what it costs to
capture.** The cheapest choice is taken knowing M-1, M-2 and M-3 (§8). `[DERIVED — Jean]`

**Miners earn the block reward, like Monero.** `[DECIDED — D-10, reverses K-4; factor 22 by D-11]`
Each block mints `(MONEY_SUPPLY − already_generated) >> 22`, starting at **4,398 AGC** (60 s blocks; `>> 21` and 8,796 AGC at 120 s are history), a main curve
of **17.19B AGC ending in year 23**, then **300 AGC per block forever (157.68M/yr)**, plus fees.
The whole monetary system on one page: [`economy.md`](economy.md). **This is
where AGC's first coins come from:** the first miner holds them. ⚠️ K-4's warning stands on the
record: every coin minted for miners dilutes every holder, including the value of each city's deposit.

### 2.3 Checkpoints, early on

`[INHERITED — archive/eras/monero/architecture.md §10.2; I-8]` Periodically, the founder multisig signs
*"block N is canonical"*, and nodes reject any reorg at or before the latest checkpoint.
**It vouches for history. It cannot move money** (I-8). **Semantics and a guard (D-42):** a checkpoint only forbids reorging away from a chain the node already follows, and is honoured only if its branch carries at least 50% of the heaviest known branch's work since the fork; so a key that is coerced or leaked cannot pick a cheap branch and unspend a payment. The trust is disclosed, not hidden:
*do not call the chain trustless while checkpoints are in force.*

**The founder key is a hybrid key (D-844, D-846; built by Story 23.5).** A checkpoint signature, like a city's and the Foundation's (the per-award key `k1` stays Ed25519), is Ed25519 AND SLH-DSA-SHA2-128s over the same 32-byte digest, both required, every Ed25519 half checked before any SLH-DSA half: a 64-byte key and a 7,920-byte signature, **quoted** from [`mechanisms.md`](mechanisms.md) §1.5, which defines the scheme; a checkpoint carries at most `MAX_CHECKPOINT_SIGNATURES` of them (**quoted** from §2). ⛔ **On MainNet and TestNet the SLH-DSA half is a placeholder for which nobody holds a secret, so no checkpoint can be made or verified there until Story 23.8.** It concerns the authority keys only: the payment proof (PLONK on BN254) and the note key exchange still fall to a quantum computer. `[CANDIDATE]`.

⭐ **DELIVERABLE (Story 12.30, D-231, 2026-10-30; replaces the "wired but inert" paragraph that stood here since D-213).** Story 4.3 wired the predicate into the live fork choice (`choose_fork` calls `evaluate_reorg` on both the block-add and the header-sync routes, `node/base_layer/core/src/chain_storage/agc_state/mod.rs`), and MainNet carries the founder's checkpoint key (`FOUNDER_CHECKPOINT_KEYS_MAINNET`, `transaction_components/src/consensus/consensus_constants.rs`; TestNet its own, D-212). What was missing was a way in. D-231 chose one: **an operator submits a signed checkpoint to a node**, and the release's compiled-in list stays the genesis-frozen record. **No gossip, no DNS, no block carries a checkpoint** (a DNS record can be suppressed by a third party; gossip makes every node pay a verify for an unauthenticated sender; a block list would make a finality hint a block-validity rule, against I-8, and freeze a format at genesis).

- **The door.** `SubmitAgcCheckpoint` (gRPC; it must be listed in `grpc_server_allow_methods`) and the node console's `submit-checkpoint <hex>` call one driver verb, so the two cannot judge differently. `agc_checkpoint sign` makes the checkpoint: it calls `checkpoints::sign_checkpoint`, which calls `checkpoint_digest`, never a second digest (`ssh-keygen -Y sign` makes SSHSIG, a different format that verifies under no node). Since Story 23.5 the key is hybrid; since Story 23.6 the tool reads it from a sealed hybrid store (`agc_sign keygen`), on LocalNet also from a clear file holding the two secrets as hex; on MainNet and TestNet no node accepts a checkpoint until the new keys are compiled in (Story 23.8). `agc_checkpoint verify` and `submit` complete the tool.
- **Cheap first.** Height 0, an unknown block, a height mismatch and an off-chain block are refused BEFORE any signature is verified (`receive_checkpoint` was reordered), so a flood of junk costs no verifies (`junk_checkpoints_cost_no_signature_verification` counts them). A node past `R` verifies first, because an advisory is a statement about an authentic founder checkpoint.
- **Held across a restart.** The SIGNED checkpoint, never a bare `(height, hash)`, is written atomically (temp file, `fsync`, rename, directory `fsync`; the Story 12.25 shape) to `<data_dir>/founder_checkpoints.dat` BEFORE the answer, and read back at start-up after the chain is open, with every signature verified again. (File version 2 since Story 23.5; a version-1 record of an older build is refused whole and logged, never trusted.) A tampered entry is refused and logged at ERROR; a file that does not parse is refused whole; neither stops the node, because a refusal only restores less (a checkpoint only forbids a reorg). **A restored checkpoint comes back HELD**, not through `receive_checkpoint`, whose post-`R` branch would call it a newly received advisory (this closes DW-514).
- **A block not yet downloaded.** A checkpoint for a block the node does not have is kept as received (at most `MAX_PENDING_CHECKPOINTS` = 8; a ninth is refused loudly, never by evicting an earlier one), written to the file, and judged again on every new tip and after every reorg (`retry_pending`). ⭐ **Story 16.17 (DW-849, D-814 §3) narrows D-231 §2 (6): it is VERIFIED ON ADMISSION to the pending list** (after the cheap checks), and a height more than one epoch (`AGC_BLOCKS_PER_EPOCH`) above the tip is refused without a verify (`TooFarAhead`), so a pending slot is held only by a checkpoint that verifies and a far-future flood costs nothing; a pending entry is judged again when its block arrives, and a block that never is on the followed chain drops the entry. This closes DW-213. ⚠️ A checkpoint that WAITS across `R` is judged when its block arrives, so it is advisory then. ⚠️ Before Story 16.17 a pending entry was not authenticated while it waited, so a caller of the operator door could occupy the eight slots with entries that name a founder key but carry no real signature (the failing test `story_16_17_junk_cannot_fill_the_pending_set`); it cannot now. The price of admission is one verification for each submission that passes the cheap checks and sits within one epoch of the tip (since Story 23.5 an SLH-DSA verification is paid only after every Ed25519 half has verified). The gRPC door is closed unless `grpc_server_allow_methods` lists it (the testnet mining preset does).
- **LocalNet runs it live.** Under the Cargo feature **`localnet-checkpoint-signer`** (off in every release profile) LocalNet's founder key is a **1-of-1 key whose two seeds are PUBLISHED and worthless** (`consensus/localnet_checkpoint_signer.rs`), honoured on LocalNet alone: on any other network the node refuses to start before an identity is made or a database opens. `the_localnet_checkpoint_key_is_absent_from_every_release_build` fails by name if a default-features build resolves it, and `testnet/scripts/check_no_localnet_seed.sh` (a CI step) greps the release `agc_node` and `agc_checkpoint` for their bytes, as it does for the Foundation signer's. Its seeds differ from the Foundation signer's.
- **What it costs.** A one-signer checkpoint is 8,025 bytes (height 8, hash 32, count 1, and 7,984 per signer: the 64-byte hybrid key travels with its 7,920-byte signature; 137 bytes before Story 23.5), at most 31,977 with four (1,577 with sixteen before), on the operator's channel only: 0 bytes between nodes, none on a payment or in a block. One hybrid verification per signature of a checkpoint that passes the cheap checks.
- **What a stolen founder key can do (D-231 §4, Heiko, bounded by D-42).** Pin nodes that already follow a branch carrying at least 50% of the heaviest work, which can split them. It cannot re-point a node, and it cannot move money. Disclosed, not hidden. ⭐ **The founder key has a second job (D-812, D-814 §1 (a), (b)): it co-signs a city re-key** (under its own tag `AGC/v1/rekey-founder`, with the Foundation's signer under `AGC/v1/rekey-foundation`; `docs/mechanisms.md` §5 item 11). I-8's live row already allows it ("re-point, never spend": a re-key moves no coin), so no invariant is amended. That role SURVIVES checkpoint retirement, so losing the founder key and its backup ends re-keying of every city for good, not only checkpointing. ⚠️ **What the two keys TOGETHER can do (stated plainly, D-67's rule):** the Foundation signer and the founder key together can replace any city's key, void its open awards, and re-key a city once an epoch to restart its three-epoch freeze; "it cannot move money" above is true of a stolen founder key ALONE (and a stolen Foundation key alone cannot re-key). A new key signs awards under the 10 % monthly cap (G5), so what an abuse can take is bounded by that cap and the awards' expiry, and the control is public notice (every batch, reason and revision is on chain, three epochs ahead of its effect) and custody of both keys (`docs/mechanisms.md` §5 item 11).
- **Decided 2026-11-13 (D-801, the founder): ONE founder key, 1-of-1, backed up as a copy of the same key** (it was open under D-231 §3: how many founder keys, and whether there is a backup key). They are consensus constants (`FOUNDER_CHECKPOINT_KEYS_*`, `FOUNDER_CHECKPOINT_THRESHOLD` = 1, D-18) and a change after genesis is a hard fork; Story 1.12 must name the answer. m-of-n is a unit test; the tool signs with one key, and no live block runs more than one.
- **Still not live:** a checkpoint signed by the founder's real MainNet key (none can be made until the new hybrid keys are made and compiled in, Story 23.8; the tool that makes and seals such a key is built, Story 23.6; nothing here holds a key, `docs/authority-keys.md` §1a), the `--enforce-retired-checkpoints` flag (DW-509: it still refuses to start), and a ten-node leg of `agc_live.py` for the door (the door is proved in-process, through a real host, and through the real gRPC server). `[CANDIDATE]` until Story 1.12; nothing clears I-9.

`[BUILT AND WIRED — Story 4.3's logic, moved by Story 2.12, delivered by Story 12.30; research-grade, unaudited, I-9]` `node/base_layer/core/src/consensus/checkpoints.rs` (the module doc
states the semantics once). A checkpoint is `{height, block_hash, signatures}`: the hybrid authority signature (`HybridStrict`, `mechanisms.md` §1.5; Story 23.5) over
`SHA-256("AGC-FOUNDER-CHECKPOINT-V1" || network || height || hash)` (⛔ D-212: the bare tag becomes the chain prefix `P(tag)` of `mechanisms.md` §1.2, binding the genesis hash; Story 8.8), so a signature replays onto neither another block at the
same height nor another network; it needs `m` **distinct** keys from the genesis-frozen set (D-18: `m` = 1, the founder's key; MainNet and
TestNet hold one hybrid key each, its SLH-DSA half a placeholder until Story 23.8; an **empty** set, LocalNet's without its feature, is inert, never permissive), and any foreign, repeated or invalid signature voids
it. A reorg is refused when its **lowest new block is at or below** a held checkpoint's height **and** the checkpointed block is
on the chain the node follows **and** the guard honours it (the node's branch since the fork carries at least 50%,
`WORK_PARITY_PERCENT`, of the heaviest known branch's work); otherwise the checkpoint is ignored and logged and normal fork choice
applies. A checkpoint naming a block the node does not follow is ignored when received: it never switches a branch. It is **one
predicate beside the GHSA anchor, and a reorg depth cap (DW-131) would be another**; they do not fuse. Runtime checkpoints are held in
the store and in `<data_dir>/founder_checkpoints.dat` (signed, Story 12.30); the compiled-in list is the genesis-frozen record. The header-sync path is gated: `choose_fork` is the one door both routes reach (Story 4.3, D-200).

⚠️ **What changes under merge-mining:** §10.2 retired checkpoints once AGC's *own* hashrate
matured. **Now the measure is the share of Monero's hashrate that merge-mines AGC.**
`[DECIDED 2026-09-27, D-27]` **Binding until the first of: AGC's own hashrate ≥ H for N months, or 90% of the main curve minted (~year 14.5). Advisory forever after** (nodes warn; operators opt in to enforce). H = 50% of Monero's hashrate at genesis, over the median of the last 24 epochs (D-29).
**The exact predicate, what a node measures (consensus state only) and the never-met case are written in [`launch-security.md`](security/launch-security.md) Part A** (D-40): retirement is the first of an epoch-boundary median test (never before height 518,400) and block 3,825,050, one-way, so binding checkpoints last at most ~14.6 years. `[DECIDED, D-42]` the per-epoch estimator and the upper median (P-1), how H is frozen (P-2), **the guard for a coerced early checkpoint (P-7): checkpoints are finality-only, and are honoured only if their branch carries at least 50% of the heaviest known branch's work since the fork**, and the acceptance of graduation on total hashrate (LS-2, P-8) and of the launch-day instamine (LS-9, P-9: embed the Monero block hash in the genesis).

### 2.4 The node: fork Tari's base layer `[DECIDED — spike GO, Q-C25 closed; spike-tari.md]`

**Process lifecycle (Story 12.17, D-216):** a panic does not poison the store (the poison is set on the NEXT call, and after a host-thread panic none comes; the commit is one atomic batch). If the `agc-chain-model` thread panics the node exits non-zero within 5 s, and the `systemd` unit `node/applications/agc_node/deploy/agc_node.service` (`Restart=on-failure` with a backoff) restarts it. **A runtime-poisoned chain state ends the node too (Story 12.28, V12.17-2, D-219):** `poison()` writes the sidecar first, then fires the same signal with exit code **115** (`DbInconsistentState`); the first reason wins, and the exit code follows the reason at both exits (a graceful shutdown and the hard-exit backstop). The unit has `RestartPreventExitStatus=101 115`, so it does not restart into a durable poison or a config error (a death or stall exits 102 and is restarted; Rust's own main-thread panic also exits 101, which the unit therefore does not restart). The unit sets no `KillMode`. Interactive mode can hold the process open at the `>>` prompt after the trigger (V12.17-5); the unit uses `--non-interactive-mode`. The unit's `ExecStart` path and flags are a guess, and `RestartSteps` needs systemd 254 or newer (DW-610). See the Operations policy paragraph below.

The founder: *"Tari's merge mined Rust layer can be helpful."* [Tari](https://github.com/tari-project/tari)
is BSD-3-licensed Rust with a working P2P stack, block storage and a **Monero merge-mining proxy**
([RFC-0132](https://rfc.tari.com/RFC-0132_Merge_Mining_Monero)). ⚠️ **Two things a fork must
change:** Tari's consensus apportions blocks ~50% to Monero merge-mining and ~50% to standalone
SHA3, which AGC does not want (D-8 is merge-mined only); and Tari's Mimblewimble transactions are
replaced by AGC's notes, nullifiers and Noir proofs. **The spike prices that surgery against
writing a node.** ✅ **Priced and GO** ([`spike-tari.md`](research/spike-tari.md), Tari `5e3d1d7`): the code has
four PoW algorithms, and keeping only `RandomXM` is mostly configuration (plus `pow_backoff_cap = 1`),
~1–2 weeks; replacing the transaction model is ~3–5 months. Merge-mining ran end to end on this
laptop, and Tari's multi-aux-chain tag lets AGC ride beside Tari in one Monero coinbase.
✅ **Shown live (Story 4.2, [`merge-mining-beside-tari.md`](operations/merge-mining-beside-tari.md)):** an unmodified Tari v6.0.0 node and `agc_node` accept one Monero block carrying both, and AGC's aux-chain id (its genesis hash) does not collide
with Tari's; ⚠️ the id moves with the genesis, so it is **provisional until Story 7.4**. ⚠️ **Tari's own merge-mining proxy builds one-chain tags only**, so for a pool on it adding AGC is a code change, not config; P2Pool's route is one more `--merge-mine`, over Tari's gRPC (**untested** against `agc_node`) or P2Pool's aux-chain API (Story 4.6). **M-2's evidence is half** (that document, section 5).
Plan: [`implementation-plan.md`](../archive/planning/implementation-plan-2026-09.md).

**Forked — Story 2.1, D-20.** Tari **`v6.0.0`, commit `97aa59ecfaf70d8334f14e71d8f7afd6bd40e5e3`**
(pinned in [`../toolchain/pins.env`](../toolchain/pins.env)), imported unmodified into
[`../node/`](../node) at commit `9a2544d`, one history and one CI (D-18) — never a tracked
upstream; the next rebase is a deliberate, reviewed act at a new tagged release, never continuous
(spike risk 1).

- **Kept, untouched:** `comms`/`p2p` (~53,000 lines) beyond renaming (spike S-3); the LMDB chain
  storage mechanics (headers, accumulated difficulty, orphans, reorgs, bad blocks, Monero seed
  tables); the Monero merge-mining proxy.
- **Renamed:** `applications/minotari_node` → **`applications/agc_node`** (binary `agc_node`), the
  fork's node crate; `node/common/src/configuration/network.rs` carries AGC's own network identity,
  not Tari's.
- **Replaced — network identity (D-20):** three networks only — `mainnet` / `testnet` / `localnet`
  — each keyed to the first byte of `sha256("AggoraCoin <network>")`: `0xA5` / `0x14` / `0x29`.
  Tari's other networks (`StageNet`, `NextNet`, `Igor`, `Esmeralda`) are deleted, not kept
  disabled. `network_wire_byte_never_matches_a_tari_network` checks all three against every wire
  byte Tari v6.0.0 used, so an AGC node structurally cannot mistake a Tari peer for one of its own
  — comms's existing (untouched) network-byte handshake check does the rejecting; nothing new was
  added there.
- **Replaced — genesis (FR3):** every AGC network's genesis block carries zero inputs, zero
  outputs, zero kernels — no `add_pre_mine_utxos` branch survives to flip. Tari's pre-mine JSON
  files (`mainnet_pre_mine.json`, `esmeralda_pre_mine.json`, `nextnet_pre_mine.json`,
  `igor_pre_mine.json`, `stagenet_pre_mine.json`) are deleted.
  `mainnet_genesis_sanity_check` / `testnet_genesis_sanity_check` / `localnet_genesis_sanity_check`
  assert zero inputs/outputs/kernels directly; `genesis_accumulated_difficulty_is_never_zero`
  checks the spike's S-2 §1 flag (chain weight is the *product* of each algorithm's accumulated
  difficulty, so a silent zero factor breaks chain weight) on every network. The node's reported
  supply agrees: `get_pre_mine_items` is empty on every AGC network, so no pre-mine is ever counted
  as spendable, time-locked or circulating (`test_supply_at_block`). Tari's tokenomics schedule
  survives in `blocks/pre_mine` only as tooling and never feeds supply reporting.
- **Deleted — validator-node and template tables** (chain_storage, spike S-3's "Tari's own second
  layer"): the LMDB tables themselves (`validator_nodes`, `validator_nodes_activation_queue`,
  `validator_nodes_exit`, `template_registrations`) and their row-encoding types
  (`active_validator_node.rs`, `validator_node_store.rs`) are gone — nothing on AGC ever writes to
  them. A test (`a_validator_node_registration_output_is_rejected`) confirms a validator-node
  registration output is now rejected outright. The higher-level query API
  (`ValidatorNodeRegistrationInfo`, `TemplateRegistrationEntry`, `validator_node_mr` in the block
  header) is kept as an always-empty stub, not ripped out: it is load-bearing in the inherited
  Mimblewimble block-header format and in code paths (gRPC, wallet, console commands) that belong
  to the transaction model Epic 2/4 replaces wholesale (~3–5 months, spike S-3) — pulling it out
  piecemeal here would touch that surface twice. AGC has no way to register a validator node or a
  template, and every such query now provably returns nothing.
- **Replaced — address text form:** an address is one base58 string of its bytes, not Tari's
  per-field form, because `0xA5` does not fit one base58 digit. The Ledger display
  (`tari_dual_address_display`) uses the same encoding, so the device and the wallet show the same
  text.
- **Changed in `p2p` beyond renaming:** the default DNS seeds are empty rather than Tari's.
- **Toolchain:** `TARI_COMMIT` and the pinned `RUST_VERSION` are in
  [`../toolchain/pins.env`](../toolchain/pins.env) (H-4); `node/rust-toolchain.toml` pins the same
  Rust version, which `toolchain/check.sh` checks; CI builds with `--locked`, builds `agc_node` and runs
  `toolchain/check.sh` (`.github/workflows/ci.yml`); `libsqlite3-dev` is required on build
  machines (spike S-1).

**Operations policy (Story 12.6, D-213).** A panic is logged (log, `minotari-node-panic.log`, stderr) and **its task dies; the process keeps serving**: the hook (`agc_node::panic_hook`) returns, and no profile sets `panic = "abort"`. `overflow-checks` stays on in release, so an overflow ends its task rather than wrapping. A **poisoned chain state refuses** (`PoisonSidecar`, Story 2.6d) **and, since Story 12.28, then exits 115 so the node no longer looks alive while it refuses** (see §2.4), but **a panic does not poison the store**: the poison is set on the NEXT call, and after a panic on the chain-model thread none comes; the commit is one atomic batch, so the store stays consistent (V12.6-3). **The chain-model thread is the exception to "the process keeps serving" (Story 12.17, DW-576, D-216):** it has no restart, so if it dies by panic the node would answer "the chain-model thread is gone" for ever while still holding its peers. A guard on that thread fires only on unwind; the node then triggers `Shutdown` and **exits non-zero** (a clean shutdown exits 0), and the `systemd` unit `node/applications/agc_node/deploy/agc_node.service` (`Restart=on-failure`, with a backoff) restarts it. The HTTP read server binds **`127.0.0.1` by default**; `0.0.0.0` is an explicit opt-in (`base_node.http_wallet_query_service.listen_ip`).

### 2.5 Blocks and epochs `[MEASURED 2026-09-24, D-21; closes Q-C3]`

- **Block target: 60 s, frozen once** (D-805, Story 1.25; it was 120 s, Monero's, `[INHERITED — archive/eras/monero §8]`, confirmed under merge-mining `[MEASURED]`; the 120 s measurements below are kept as the record).
- **Epoch: 1 month = 43,200 blocks at 60 s** (21,600 at 120 s; R-25). The epoch is a **block count** (height ÷ 43,200), so it never depends on a clock.
- **Merge-mining does not pin AGC's timing to Monero's.** `[MEASURED]` AGC's difficulty retargets from AGC's own
  headers alone (Tari's LWMA over 45 blocks; reproduced exactly on 290 of 290 recorded blocks from AGC timestamps only), and
  AGC's block rate was independent of Monero's across an 87× difference in Monero's pace, in both directions (Monero
  6 s a block and 530 s a block; AGC 121–138 s in both, not distinguishable at this sample size).
  [`spike-block-timing.md`](research/spike-block-timing.md) §3.
- *(The D-21 record at 120 s; the 60 s figures follow below.)* **What an epoch took in wall-clock time:** **~732 h, +1.7% over 21,600 × 120 s = 720 h**, and 1.7 h over the mean
  calendar month (730.5 h). `[DERIVED]` from the LWMA's own arithmetic (validated bit-for-bit above) at constant hashrate; 730–737 h across
  steady growth, decay and step changes in hashrate. Tari's estimator, not Monero. Real block intervals are **exponential**: measured steady-state p50 80–89 s, **p95 339–381 s** `[MEASURED]` (spike §2);
  simulated p50 ≈ 83 s, p95 ≈ 370 s, p99 ≈ 580 s `[DERIVED]` (spike §5). Any rule that assumes a block every ~120 s is wrong on a per-block basis.
- **Two constraints this hands Story 2.2:** `pow_backoff_cap = 1` (S-2), and **`min_difficulty` at genesis must sit far below the launch equilibrium**: a floor at the equilibrium stretches
  epoch 1 by 41 h, a floor 10× too high by 10×. `[DERIVED]` spike §5. The bound **≤ 0.1 × hashrate × the block target** (120 s then, 60 s now: `docs/mechanisms.md` §2 `BLOCK_TARGET`) was a proposal for Story 2.2, settled at 600,000 (D-816, below). `[CANDIDATE]`
- ⚠️ Not measured: real-world hashrate volatility, and a full Monero stall. Timestamp choice by a colluding majority can skew an epoch's wall-clock length
  (never its arithmetic). `[READ]` Story 1.12's attack review.

- ⭐ **At the 60 s target (Story 1.25, D-805), re-derived** `[DERIVED]` by the same simulation (`bench/block_timing/analysis/simulate.py 200` and `launch.py 4`; their
  defaults are now 60 s, a 90-block window and a 43,200-block epoch, and `AGC_T=120 AGC_W=45 AGC_EPOCH=21600` reproduces the 120 s figures above exactly):
  **an epoch takes ~726.9 h, +0.95 % over 43,200 × 60 s = 720 h** (+1.7 % at 120 s), 3.6 h short of the mean calendar month instead of 1.7 h long (nothing
  in consensus reads a calendar); intervals p50 42 s, p95 182 s, p99 283 s. The LWMA window is **90 blocks** (`AGC_DIFFICULTY_BLOCK_WINDOW`), so it keeps its
  90 minutes. **Cold start:** a floor at 0.1 × the true launch equilibrium or lower costs epoch 1 nothing (~727 h); a floor AT the equilibrium stretches it by
  ~29 h (41 h at 120 s); 10× too high, about 10× as long. **The mainnet floor is 600,000** (`AGC_MIN_DIFFICULTY_MAINNET`, DW-30, D-816): `0.1 × 100 kH/s × 60 s`,
  from a STATED launch hashrate of 100 kH/s (5-10 desktop machines; no large pool assumed on day one; Monero's network is about 5-7.5 GH/s in 2026); if the
  real launch hashrate is 10× lower, epoch 1 runs about 29 h long. Testnet keeps 60,000. The bound is now **≤ 0.1 × hashrate × 60 s**.

- ⭐ **A LocalNet profile on which the difficulty can move exists, for tests only (Story 19.13b, D-834; AGC-07) `[CANDIDATE]`.** LocalNet's bounds are `min = max = 1`, so the LWMA window above can never move there. A node built with the `localnet-free-difficulty` feature (in no default build and no release profile; CI greps the release binaries for its marker) and started on LocalNet with `AGC_LOCALNET_FREE_DIFFICULTY=1` has `min = 1` and `max = u64::MAX` and nothing else different; its genesis is its own (the manifest's `proof_of_work` line is a genesis input), so no default node or database accepts it, and any other network refuses the build before a database opens. It proves nothing about the difficulty algorithm until Story 19.17 has run ten nodes on it.

### 2.6 Extension lists in the block body `[Story 2.18; CANDIDATE until Story 1.12; Q-C13 answered by D-132; the fourth list built by Story 8.7d, D-206; the fifth by Story 10.2, D-215; the sixth (two-input payments) by Story 14.8a, D-234, D-813]`

A block is a header, one coinbase output, the payments, and (Story 2.18) **extension lists**. This is the ONE scheme for a non-payment
list in the body; **the Foundation's payments (Story 8.7d, D-206, the founder) are the fourth list, built with no second scheme**.
`mechanisms.md` §5 is the rule each of the first three lists' items obey, §6.6 the Foundation's; this section is their carrier.

- **Lists, in consensus order:** (1) **awards** (`SignedAward`), (2) **stage actions** (a sync or a release), (3) **cancellations**
  (`SignedCancel`), (4) **Foundation payments** (`FoundationPayment`, Story 8.7d). ⛔ **The order ACROSS a block's effects is a consensus rule
  (D-206, `mechanisms.md` §6.6 item 8): the epoch boundary settles, then awards, then stage actions, then cancellations, then the Foundation's
  payments in `seq` order, each in list position.** A race inside one block is decided by position (`awards.rs`), so one block may register an award and cancel it, and
  can never cancel it before it exists. The Foundation's payments are the block's LAST effect: they are paid against the balance the boundary
  left (a payment can spend what the year's mint just added), and their notes are the block's LAST leaves, after the payments' and the
  releases'. ✅ This is the order `plan_block` judges in and `stage_and_commit` applies in; the test-only route that used to judge and stage them FIRST is gone: the test entry
  now carries the payments in the body and applies the block by `apply_block`, the one route a real block takes.
- ⭐ **The fifth list (Story 10.2, D-208, D-215): the Foundation's signed items: a term decision's seal or chunk, and (Story 16.24, D-812) a city re-key batch** (`chain_storage/foundation/term.rs`, `foundation/rekey.rs`; the rules are `mechanisms.md` §3 item 9 and §5 item 11; the label `agc_body.term` is NOT renamed). A re-key batch is tag `0x02`, `not_after_epoch u32 ‖ code u16 ‖ len u16 ‖ reason ‖ n u16 ‖ n × (city u32 ‖ new key 64 ‖ revision u32) ‖ f u8 ‖ f × (signer u32 ‖ hybrid sig 7,920) ‖ k u8 ‖ k × (key u32 ‖ hybrid sig 7,920)`, `k` exactly 1: 15,933 + r bytes for one city under 1-of-1 sets (Story 23.3: the new key is a 64-byte hybrid key; Story 23.4: the Foundation's signature is hybrid; Story 23.5: so is the founder's, `mechanisms.md` §1.5), 72 more for each further city, at most 119 cities and 32,768 bytes (D-846); it is signed by TWO keys under two tags (the Foundation's signer and the founder checkpoint key), 0 bytes a block that carries none, and in the pool it is kind 9 of the relay and the `term_rekey` arm of `submit_agc_item`. After a seal and its chunks, at most `REKEY_ITEMS_PER_BLOCK` batches. Label `agc_body.term`, the LAST list and the LAST effect of a block (after the
  Foundation's payments); at most one seal (first) and `TERM_CHUNKS_PER_BLOCK` chunks, inside the same 5 % share; each item's per-byte fee is paid by the **Foundation's balance** (not a city's) and joins the block's fees; the latest seal and the received chunks are
  rows of the Foundation table with an undo log per block. A seal is `0x00 ‖ boundary u32 ‖ revision u32 ‖ chunk_count u32 ‖ root 32 ‖ total u64 ‖ n u16 ‖ n × (city u32 ‖ code u16 ‖ len u16 ‖ text) ‖ m u16 ‖ m × (signer u32 ‖ hybrid signature 7,920)`, `m` at most 2 (Story 23.4, D-846); a chunk is
  `0x01 ‖ boundary u32 ‖ index u32 ‖ n u16 ‖ n × entry ‖ p u8 ‖ p × 32` with an entry `0x00 ‖ city u32 ‖ amount u64` (a rate) or `0x01 ‖ city u32 ‖ zone u8 ‖ amount u64 ‖ key 32` (an addition). In the pool they are kinds 6 and 7 of `submit_agc_item`, in their own lane quota
  (`LANE_MAX_TERM` = 32 items; at most `LANE_MAX_REKEY` = 8 of them re-key batches, kind 9, because the pool re-judges the whole pending run per submission, Story 16.24); a template takes the longest prefix of the run a block may carry. ⭐ **Story 10.3 reads it:** a city's entitlement is `phase1_math::entitlement` over the decisions this table holds (`chain_storage/term_resolver.rs`, a read-only view; no new table, no new byte in any root; a rewind rewinds the store and with it the effect), feeding `available`, the cap, R-14 and the audit. Rate entries are applied, and (Story 10.4) additions; **removals (Story 10.5) are applied as a flag on the city's row** (§5.2) written by the last block of the epoch before the boundary, from the decision this table holds. **A real signer (a decision can be signed on LocalNet alone) is NOT live.** `[CANDIDATE]`.
- ⭐ **The list set is a function of the header's `version` (Story 17.20, D-828, D-829 A6; EA-11) `[CANDIDATE]`.** `body_root` and the block codec do not fix the lists above: each header `version` names its **ordered list set** (`blocks/agc_block/lists.rs`, the one definition: `LIST_SETS`, `list_set(version)`), and `body_root_from_ids`, `AgcBlock::to_bytes` / `decode_body` / `encoded_len` and the pruned record's root recompute read it. **A list in a version's set has its root folded into `body_root` and its `u32` count on the wire, in the table's order; a list NOT in the set has no root and no count; a list marked Retired stays in the set (root folded, count on the wire) and its count MUST be zero** (a non-zero count is refused by name, `ListRetired`, at decode before any item of that list is parsed). A version with no entry is refused by name (`UnknownListSet(version)`) by the header check (with the schedule's range, before the proof of work and the body), the root, the codec and the pruned record; never a default. **Version 0 is the six lists above in this order, all active, and every network's genesis carries it: at version 0 every root and every wire byte is exactly what the fixed six-root fold gave (a golden corpus in `agc_block/lists_tests.rs`; the genesis did not move).** **An activation is two entries**: a `ConsensusConstants` entry with `effective_from_height` whose `valid_blockchain_version_range` names the new version, and a row in `LIST_SETS` (a test fails if the schedule names a version the table lacks). **What an activation costs is not 0 bytes:** 4 B per added list per block (its count), on every node, for ever (§2.6 sixth list; I-10); the hook removes the hard fork and the store migration, not those 4 B. The pruned record's layout is version 0's: a block of another list set is refused by name (`ListSetNotPrunable`) until its layout is written, which is the story that adds the first list after the sixth. ⭐ **The hook has now been used once beyond version 0 (Story 17.21, D-828; LocalNet, a test-only seventh list, `[CANDIDATE]`):** from a height set at start-up the LocalNet schedule has a second constants entry naming version 1, whose set is version 0's six lists plus a 40 B-record test list LAST, so the last-list rule (its count must account for exactly the remaining bytes) moves from the two-input list to the test list; the template's size reserve now reads the next block's set (28 B of counts at version 1, 24 B at version 0) and a reorg across the activation height leaves the stored tables byte-identical. Measured cost: 4 B a block, and about 17 files with real changes (the playbook's section 9 lists them). The feature (`test-list7`) is in no default build and no release profile; CI greps the release binaries for its marker. No `mechanisms.md` text changes.
- ⭐ **The sixth list: two-input payments (Story 14.8a, D-234 §3, D-222's first real use, D-813) `[CANDIDATE]`.** A payment that spends TWO notes of one
  key into a recipient's note and a change note, proved by the two-input circuit (`circuits/plonk/payment2`, Story 14.7) under its OWN compiled-in key
  (`circuits/plonk/vk/agc_payment2.vk`, pinned by sha256 as `GENESIS_VK_TWO_INPUT_SHA256` = `PLONK2_VK_SHA256`; the one-input key verifies the first list
  and nothing else). A wallet builds one ONLY when no single note can pay. **Layout, 822 B (310 + 512; Story 14.8a's, HISTORY: since Story 24.7a the two outputs are slots `out0` and `out1` with no roles and the layout is 793 / 1,593 B, `circuits/plonk/REGISTRY.md` §9; Story 22.3 has the wallet draw which slot holds the change, so `out_recipient` and `out_change` below name no position that is true now; the rest of this stale layout is left to the cutover's follow-up):** `root 32 ‖ nullifier_a 32 ‖ nullifier_b 32 ‖
  out_recipient 32 ‖ out_change 32 ‖ epoch u32 ‖ (age u16 ‖ city u16 ‖ owed u64) × 2 ‖ fee u64 ‖ epk 32 ‖ ct_recipient 40 ‖ tag_recipient 1 ‖ ct_change 40 ‖
  tag_change 1 ‖ proof 512` (`validation/payment/wire2.rs`, one codec: byte 0's reserved range first, then the exact length, the proof's codec, the five
  field elements). **Its id** is `H("agc_transaction.two_input", network ‖ H(statement 310) ‖ H(proof))`, the one-input id's construction under its own
  label. ⛔ **One canonical order:** `nullifier_a < nullifier_b`, strictly, as 32-byte big-endian values (`NullifiersNotCanonical` otherwise, before the root,
  the set or the proof); the circuit is symmetric in its two inputs, so the wallet meets the order by swapping them, and one pair of spends has one
  encoding. ⛔ **One nullifier set (I-11):** both nullifiers join the same set as the first list's; a nullifier spent in either list is refused in the other,
  within a transaction (`a == b`), within a block (`DuplicateNullifierInBlock`, counted across both lists in effect order) and across history. **Both
  tuples** are checked against the live roster (each refusal names its tuple, DW-827) and both are credited. **The effect order (a consensus rule):**
  nullifiers of both lists in one insertion pass; credits: the epoch boundary, then each one-input payment's `owed`, then each two-input payment's
  `owed_a` then `owed_b`, BEFORE the awards (an award claims against `available` after the credits, so a city's budget does not depend on which shape
  paid it); leaves: the matured coinbase, the one-input outputs, then the two-input outputs (recipient, change), then the releases and the Foundation's
  notes. The wire order (last) and the effect order (with the payments) differ on purpose, as the Foundation's list already does. **Price:** D-25 on its
  own 822 B, 894 × 822 = **734,868** atomic units at the floor; no `mechanisms.md` §2 constant is added. **Relay:** kind 8 (`KIND_TWO_INPUT_PAYMENT`,
  exactly 822 B; a kind-1 item is only ever a one-input payment and a kind-8 item only a two-input one); `SubmitAgcPayment` dispatches by EXACT length
  (778 one-input, 822 two-input; the two lengths never collide, a test fails if they do: D-813 item 4). The pool is one `PaymentMempool` for both shapes,
  one fee-per-byte order, a two-input entry indexed under BOTH nullifiers (a conflict on either refuses the newcomer; a mined nullifier evicts it); the
  junk budget is charged per list (`verify_cost_us`). The compact announcement carries the list WHOLE until Story 4.7, inside its existing pre-decode bound (DW-345; a block whose two-input list does not fit is not announced compactly). **Bytes:** every block grows by
  4 B (the sixth `u32` count: an empty block's lists end in 24 zero bytes); a pruned two-input payment keeps 342 B (`H(proof)` 32 + statement 310; the
  pruned record's version 4). ⚠️ The second tuple links the two notes' ages on the public record (K-2 as amended by D-234 §4, §7 below). 📐 *Story 24.7a, 2026-12-09: since the cutover the ages are private; the second `(city, owed)` still joins two pairs in one transaction.*
- **One encoding per item** (`blocks/agc_block/items.rs`; every integer little-endian): an award is `code 32 ‖ city u32 ‖ total u128 ‖
  expiry u32 ‖ C 32 ‖ n u8 ‖ n × u16 ‖ signature 64`; a sync is `0x00 ‖ C ‖ K₁ ‖ payee ‖ signature 64` (161 B; `K₁` is `k₁`'s public key and `k₁` is never on the wire, D-132); a release is `0x01 ‖ C ‖ k_i ‖ bps u16`
  (67 B); a cancellation is `code 32 ‖ city u32 ‖ C 32 ‖ signature 64` (132 B); **a Foundation payment is `seq u64 ‖ amount u64 ‖ pk 32 ‖ tag_field 32 ‖
  purpose_len u16 ‖ purpose ‖ fee u64 ‖ expiry_height u64 ‖ n u16 ‖ n × (signer index u32 ‖ hybrid signature 7,920)` (100 B + the purpose + 7,924 B a signature, at most 2 (Story 23.4, D-846): 8,024 B with a 0-byte purpose
  and one signer, 8,280 B at the 256 B purpose maximum, `FoundationPayment::wire_size`; the fee is charged on exactly these bytes)**. The codec, `body_root`, the bad-block key, the weight and
  a message (proto) all use this one encoding. ⚠️ **`[CANDIDATE]`: the award format is built as it stands (no version byte, D-123 §3.5)
  until Story 1.12 freezes it.** ✅ Q-C13 is answered (D-132, the founder, option B): the award commits to `K₁` and the first sync is signed by `k₁` (`mechanisms.md` §5 items 1, 1a, 1b), built by Story 9.7 (`e12d2ba`) with `C = H(TAG_AWARD_COMMIT, code, K₁_hi, K₁_lo, expiry_epoch)`, and since Story 17.12 (D-829) `… expiry_epoch, city)` (D-134, D-135); the sync encoding above is the result, the award's bytes are unchanged (`C` is opaque at registration), and the testnet was reset for it.
- **On the wire** (`codec.rs`): after the payments, each list is a `u32` count then its items; ⭐ (Story 14.8a) after the five item lists comes the sixth,
  the two-input payments (a `u32` count then that many 822 B payments, no length prefix, and its count must account for exactly the bytes that remain); no
  byte follows the last list (an empty block's lists end in twenty-four zero bytes: six counts; `EMPTY_LISTS_WIRE_BYTES` is still the five item lists'
  twenty, what Mechanism 3's budget subtracts, and `TWO_INPUT_COUNT_BYTES` the sixth's four). **A
  list's count is bounded by the bytes that remain** (count × the item's smallest size: 92 B for a Foundation payment) before anything is allocated for it, which adds no
  constant, and **each list's encoded size is a named term of `AgcBlockBody::encoded_len`** (`awards_encoded_len`, `stage_actions_encoded_len`,
  `cancels_encoded_len`, `foundation_encoded_len`, `term_encoded_len`), the fee weight's single authority (D-38), so Story 9.1 bounds the lists' bytes without re-deriving them.
- **The transaction id (Story 13.9, D-225, amends D-86's shape; the property is kept) `[CANDIDATE]`:** a payment's id is `H(domain ‖ H(statement) ‖ H(proof))`: Blake2b-256 of the 392 B statement, Blake2b-256 of the proof, and the domain-separated Blake2b (`agc_transaction`, the network's byte) of the two 32 B digests (no length prefix). Still 32 B. A different proof of one statement still changes the id, so `body_root` and the header, so it needs fresh proof of work (D-86). A pruned record keeps the statement and `H(proof)` and rebuilds the id (`transaction_id_of_parts`); one definition, `validation/payment/wire.rs`.
- **The header hash (Story 15.1, DW-107, the founder 2026-11-06) `[CANDIDATE]`:** the block hash is the domain-separated Blake2b-256 (`agc_block_header`, the network's byte) of the mining hash, the algorithm byte, `H(pow_data)` and the nonce, where `H(pow_data)` is the same hasher under `agc_block_header.pow_data` over `pow_data`'s encoding (a `u32` little-endian length, then the bytes). It replaces the raw `pow_data` bytes, so a node may later keep the digest and drop the bytes (Story 15.2) and still name the header; two headers equal but for `pow_data` still hash differently (D-86's property). ⚠️ **It saves no bytes: `pow_data` is still carried in full in the header and the encoded header is the same length, nothing is saved until the pruning story.** The mining hash, proof-of-work verification (which reads the raw `pow_data`), difficulty, every consensus rule and the validity of a block are untouched; the genesis hash `G` moved, `aux_chain_id` did not.
- **A pruning node drops `pow_data` below the floor (Story 15.2, DW-107) `[CANDIDATE]`, off in the built-in default and ON in the home-node preset (Story 16.27, D-815 §5, D-820):** with `--prune-proofs` (or the preset's `prune_proofs = true`) a node replaces each kept block strictly below `rewind_floor()` by its pruned record (version 5), whose header is the 155 B stripped header (every header field but `pow_data`, in its place `H(pow_data)`); the block hash is recomputed from it by the one formula above and must equal the chain index's, so the record names the same block and links to its neighbours by `prev_hash`. The Monero coinbase prefix (1.7 KB to 28 KB a block on P2Pool) is therefore gone below the floor, and a pruned node serves no header below it either (it cannot be re-proved without the bytes; the one exception is the stripped header in a payment status's inclusion evidence, Story 21.8, next bullet; Story 21.18's header-range read for wallets serves only blocks kept whole): `not_found("pruned below F")` first, as for blocks. The wire, the header, every consensus rule and the default (archive) node are unchanged; proof of work is never skipped (a reorg inside the rewind cap restores from whole kept blocks and re-verifies). Measured saving per pruned block and per year: §9, `private-testnet.md`. **Accepted exception, not a closed one (founder, 2026-11-06, Epic 15):** every default (archive) node keeps the full `pow_data` of every block, so I-10 is bent, not met, until 15.4's ruling on pruned-by-default. The cost is the figure in §9's table.
- **A pruning node still answers a wallet about a payment below its floor (Story 21.8, D-835, finding T10) `[CANDIDATE]`, node policy:** `GetAgcPaymentStatus` reads the pruned record it already keeps (nothing new is stored, I-10 unchanged), checks it against the chain index by its header hash and against its own header by `body_root`, answers `spent_by` from the statement and `H(proof)` of the payment asked about, and serves the 155 B stripped header as the inclusion evidence. A record that fails either check answers unknown with no evidence. The record is still never a block: block, header, compact-block and payment reads below the floor answer as above, and a PRUNED block's stripped header goes out in this evidence only (Story 21.18's `GetAgcHeaderRange` serves the same 155 B form for blocks the node still keeps whole, so that a wallet can follow the chain from its genesis, and refuses below the floor; no proof of work is checked by the wallet, `wallet-ux.md` 6.7a). The floor is 0 until the chain is longer than the root retention (1,640 blocks); from then it is the tip less 1,440, so on such a chain a pruned payment is still whole at the wallet's needed depth of 1,440 and a record one block later (before that, a payment can be deeper than 1,440 and still whole). No validity rule, constant, stored format or peer message changed.
- **In `body_root`:** after the payments' transaction ids, the hash absorbs **one 32-byte root per list, in the order above**. A list's
  root is a Blake2b-256 under the label `agc_body.awards` / `agc_body.stage_actions` / `agc_body.cancels` / `agc_body.foundation` and the network's byte, over the
  list's wire bytes (count, then the items), length-prefixed as a byte string is. **An empty list is the hash, under its label, of the exact preimage
  `04 00 00 00 ‖ 00 00 00 00`** (the byte string's `u32` LE length 4, then the `u32` LE count 0), a fixed value per network (pinned by `KAT_EMPTY_*_ROOT_LOCALNET`, re-derived by `kat_independent.py`), so a block without
  items keeps a deterministic root. ⭐ **Story 14.8a: the SIXTH root, appended LAST, is built from transaction IDS, not wire bytes** (D-813 item 1):
  `two_input_root = H("agc_body.two_input", network ‖ u32 LE count ‖ id_0 ‖ … ‖ id_{n-1})`, so a pruned record (statement + `H(proof)`) rebuilds it; its
  empty value is pinned (`KAT_EMPTY_TWO_INPUT_ROOT_LOCALNET`). **Appending a list appends one sub-root and moves no other list's root** (Story 8.7d proved it: the awards, stage-actions and cancels roots of the KAT block
  are the constants pinned before the fourth list existed). **It does move `body_root`** (Story 17.11, EA-11): a list added BEFORE genesis also moves the empty body root and so the genesis hash, because an empty body now absorbs one more empty-list root (Stories 8.7d and 14.8a did, and moved every network's genesis: a testnet reset, the format being built before genesis); a list added AFTER genesis is scheduled as a function of the header's `version` (Story 17.20, below), so a block of an earlier version keeps its roots and a block of the new version folds the new list's root, a different `body_root` for the same other lists. The hook has been used once beyond version 0, on LocalNet with a test list (Story 17.21: 4 B a block per list); the first real activation and the ten-node drill are Story 18.18. A header that commits to `body_root`
  commits to every field of every item, the signatures included, so every item is under the header's proof of work, as payments are (D-86).
- **Weight (Story 17.18, D-829 A4; `mechanisms.md` §2):** a block's fee weight is its encoded length minus its header's (`pow_data` included): the width penalty, both median windows and the 2x-median block limit use it, and the 2^25 B ceiling stays on the whole encoding. One helper (`AgcBlock::fee_weight`, the body's `encoded_len`); a check made from received bytes before a decode allows the largest valid header on top (`max_whole_block_bytes`: the fee-weight cap plus that header's 46,544 B, never above the ceiling). ⚠️ **I-10, the cost of this rule (DW-1238):** header bytes pay no width penalty and widen no median, so a miner alone, with no real use, can add up to 46,544 B to every block, at most about 24.5 GB a year of headers (46,544 x 525,600); the amount is bounded and flat. Every item counts in `encoded_len`, so in the fee weight. ✅ **Story 8.7d: the Foundation's payments are a term of it** (`foundation_encoded_len`), and (Story 10.2) so are the term decision's items (`term_encoded_len`); the separate
  `AgcChainState::foundation_weight` they had while they had no carrier is gone, so there is one weight, not two.
- **Fees (D-128, `mechanisms.md` §5 item 9):** every item pays `FEE_PRICE_PER_BYTE × its wire size`, **derived, never a field**, from its
  city's treasury under R-14 and the 10 % monthly cap (`MONTHLY_COMMITMENT_CAP`, defined in `mechanisms.md` §2), minted into the coinbase's fee total in the same block. The worker pays nothing.
- **Judging** (`AgcChainState::judge_items`, called by `plan_block`): a block's items are judged BEFORE anything is staged, over scratch city
  and award rows, in the order above (awards, stage actions, cancellations); **the Foundation's payments are judged right after them
  (`judge_foundation_payments`, one all-or-nothing check against the balance as it will stand after the block's boundary), in the same effect order**. A refused item (a bad signature, a repeated `C`, over the
  cap, a fee the city cannot pay, a stage link that does not hash, a block one over a limit below) is `AgcStateError::Item`: **the
  BLOCK's fault**, on the bad-block list, never a machine fault. The pure checks (the count limits, shapes, signatures, no repeated `C`)
  also run in `authenticate_branch`, before a reorg's rewind, **and so do the Foundation's (`check_block_form`: at most `FOUNDATION_MAX_PAYMENTS_PER_BLOCK`, each at least
  `MIN_FOUNDATION_PAYMENT`, the form)**. ⚠️ A refused Foundation payment is, like a refused item, **the BLOCK's fault** (`AgcStateError::Foundation(Payment(_))` is `RefusesBlock`: Story 8.7d narrows
  the `Foundation` variant's default `MachineFault` by what the error carries, and `agc_state_the_rejection_set_is_pinned` still pins the variant itself). Stage syncs and releases apply in the same batch (Story 9.1) and each pays
  its fee from the award's own city under R-14 and the cap.
- **The limits (Story 9.1, D-130; DEFINED in `mechanisms.md` §2, the model's copies are in `phase1_math`)** are consensus checks, each with a
  one-over test. Order of the checks: first the byte budget (it needs the effective median, so it is the one limit only the chain state can judge, and
  it is cheaper than a signature): the lists' items together (**Story 8.7d: the Foundation's payments are inside the same budget**) take at most `M3_BLOCK_SHARE` (5 %) of the effective median as of the
  parent (`m3_block_budget`: `max(5 % × M, M3_BLOCK_FLOOR_BYTES)`, D-146 (founder, 2026-11-12): 15,000 B at the old 300,000 B median floor; since Story 14.8's median floor of 27,230 B the share alone is 1,361 B, so the flat floor governs, at 32,768 B since Story 23.3 (D-846; it was 16,384 B, and the share governed from a median of 327,680 B), and the share governs again from a median of 655,360 B: 45,000 B at 900,000 B). ⚠️ **Payments therefore do NOT keep 95 % of a quiet block (DW-1653):** at the floor median the items' budget (32,768 B) is above the median (27,230 B) and is 60 % of the 54,460 B a block may hold. **A node's default template (Story 23.7, D-849 item 4; a template rule, never a validity rule) chooses, while payments wait, at most one city item first, then the payments, then further city items only if there is room and their fee covers the width penalty they add;** the re-key reserve (Story 17.16) is unchanged and still comes before all of them. Another miner may order its block otherwise. **Story 8.7d's two constants, DEFINED in `mechanisms.md` §2 only:
  `FOUNDATION_MAX_PAYMENTS_PER_BLOCK` (1 since Story 17.16, 2 before: a RATE, ⛔ no monthly or yearly cap) and `MIN_FOUNDATION_PAYMENT` (1 AGC).** A block's one single-signer payment is at most 8,280 B (Story 23.4: the hybrid signature; inside the 32,768 B floor budget); a council's second signature, the most an item carries, adds 7,924 B, which the same M3 share bounds. Then, in `check_items_pure` and before any
  signature, every count the list contents decide: `MAX_AWARDS_PER_BLOCK` (32), `MAX_AWARDS_PER_CITY_PER_BLOCK` (2), cancellations
  per city and stage actions per `C` against `MAX_STAGE_ITEMS_PER_CITY_PER_BLOCK` (8 since Story 17.16, 16 before); these also refuse a branch before its rewind. The
  exact per-city count of stage actions needs the award's city (state), so `judge_items` completes it; the relay's pre-decode limit uses the same budget at the largest median
  (DW-345). Per award: `MIN_AWARD_TOTAL` (the shape) and `MAX_AWARD_EXPIRY_EPOCHS` (`expiry - registration epoch <= 6`, and not
  already past: DW-342). `MAX_PRUNE_PER_BLOCK` (256) bounds the pruning below.
- **Lazy expiry (D-129)**: there is no sweep. A block that CREDITS a city (a payment's demurrage, the Foundation's spill: `CityCounters::credited_cities`),
  or carries a Mechanism 3 item of the city's own (an award, a stage action or a cancellation: D-132 option 1, Story 9.8, `mechanisms.md` §5 item 10),
  prunes that city's rows, after its credits and before its items, in the apply and replayed by the judge: every settled row and every
  unsettled row whose expiry epoch has passed, and (Story 17.13, `mechanisms.md` §5 item 11) every unsettled row a re-key has VOIDED, voided ones first, at most 256 a block, oldest expiry first across the touched cities (ties by city, then `C`),
  found by two prefix seeks per touched city in two per-city indexes kept in the award table (`0x02` live, `0x03` settled, key
  `city ‖ expiry ‖ C`). An expired unsettled row first disencumbers its remainder (it stops counting against the cap), then every pruned row is a
  32-byte tombstone of `C` (with a 38 B index entry `0x05 ‖ expiry ‖ C`: 103 B in all), so `C` cannot be registered again while the tombstone lives.
  **Story 9.6 (D-134 (b)): in every block, after that prune and before the items, tombstones whose expiry has passed (`epoch > expiry`) are dropped**,
  globally (a dormant city's too), oldest expiry first (ties by `C`), inside what is left of the same `MAX_PRUNE_PER_BLOCK`; so an expired row's tombstone
  goes in the block that made it whenever that block's prunes leave budget, and otherwise in the next block that does. A dropped `C` can be registered again only by its city's own key under an expiry the window admits, and `C` binds the expiry
  (`mechanisms.md` §5 item 1), so it can never sync or pay: **a `C` pays at most once.** The award undo journal is evicted past the same retention as the root
  window, so an item leaves no permanent journal bytes.
- **Worst-case rows against I-10 (D-124 §3.2(a)), mainnet, `[ESTIMATE]` until measured.** A live row is at most 229 B of record + 33 B key + 42 B
  index = 304 B (key 33 + record 229 + index key 41 + value 1; pinned by a test; the record grew 8 B in Story 9.12 for the first sync's height); a tombstone is 103 B (below). *Rows one city key can create:* 2 a block = 86,400 an epoch, and never more than its cap allows:
  each row encumbers `MIN_AWARD_TOTAL` = 1 AGC of the city's `MONTHLY_COMMITMENT_CAP` (10 % of its available funds, counted with every fee),
  so a city holding `A` AGC creates at most `A / 10` rows an epoch and keeps at most `A` live (richest zone, 60,000 AGC a year of deposit, `mechanisms.md` §2,
  ~6 M AGC after 100 years of the default schedule). *Rows it can KEEP:* a row the city never touches is never pruned (no sweep), and holds its 1 AGC
  encumbered, so ≤ `A` rows; a touched city frees them. *The network:* 32 awards a block = 1,382,400 rows an epoch; a row lives
  at most `MAX_AWARD_EXPIRY_EPOCHS + 1` = 7 epochs before it is prunable, and pruning (256 a block) outpaces creation (32 a block), so
  **if every city holding rows is touched**, live rows stay ≤ 7 × 1,382,400 = **9.68 M rows ≈ 2.9 GB** at 304 B (the room's "≈ 2.5 GB" counted 262 B, without the row key and value), against ~41 M rows
  (~8 GB) an epoch before D-130. ⚠️ **That bound is conditional:** pruning needs a touch, a Mechanism 1 deposit is read as not a
  touch (`mechanisms.md` §5 item 10, Story 9.1's reading), and only a payment choosing the city or the Foundation's spill credits it. Rows
  of cities nobody touches accumulate at up to the same 1,382,400 an epoch, bounded per city by its funds (≤ `A` rows each, above) and in
  total only by the sum of those cities' funds, not by D-130. *Tombstones (Story 9.6, D-134 (b)):* a tombstone is 103 B (row 33 + 32, index entry 37 + 1) and lives only until its award's expiry has passed, at most
  `MAX_AWARD_EXPIRY_EPOCHS + 1` = 7 epochs, so at the network cap they number ≤ 9.68 M ≈ **1.0 GB, flat whatever the chain's age** (a test pins the arithmetic;
  drops are budgeted with the prunes, 256 a block against 32 created, and each award costs one prune and one drop, so 64 a block keeps pace). ⚠️ A tombstone
  outlives its expiry only while a block's prunes take the whole budget, which needs the untouched cities' backlog below: that backlog delays drops, it adds no tombstones. ⚠️ **The untouched cities' live rows above are
  not bounded by the ruling: the I-10 gap Story 9.1 leaves open** (reported to the room). *Journal* (per entry: 2 B length + key +
  before-image): a registration ~80 B (row and index, both absent before), a sync ~260 B, a release or cancel that settles ~355 B (the row
  plus two index entries), a prune ~350 B (with its tombstone index entry, Story 9.6), a tombstone drop ~117 B (the row and its index entry). The items share the `M3_BLOCK_SHARE` budget, so the largest item journal is all of it in
  releases (67 B each on the wire): at the 300,000 B floor 15,000 / 67 ≈ 223 × ~355 B ≈ 79 KB, + 256 prunes × ~350 B ≈ 90 KB (prunes and drops share the 256, and a prune journals more) ≈ **169 KB a
  block**, retained 820 blocks ≈ **139 MB**; the item term grows linearly with the median width (5 % of `M`), the prune term does not. *Time:* a pruning block costs ≤ 2 seeks per touched city (≤ one per payment) + ≤ 256 prunes and tombstone drops together, each a row read and one seek that resumes its index past the entry, + one seek that ends the drop pass (its only seek when nothing is due); an
  award is one signature (~50 µs), a sync or release one hash.

---

## 3. The transaction

### 3.1 Users prove, every node verifies

`[DECIDED 2026-09-18]` A spend is **one zero-knowledge proof (PLONK on gnark since D-233; Noir before it), made by the user's own wallet.** No
operator re-proves it, so **no third party ever sees the payment's private inputs.** Nodes
verify it directly: **about 1.9 ms** (§3.3a `[MEASURED]`; ~10 ms was the Noir figure).

**What the proof establishes, per payment** (`../archive/experiments/noir-cost/gen.py` is a cost probe of
exactly this shape; ⛔ it is not the AGC circuit):
- the spender owns the input note (the secret key opens its commitment);
- the note is in the note tree (Merkle membership): **depth 40, 2⁴⁰ leaves, about 5.5e11 payments (two leaves each), the leaf index a `u64`** `[DECIDED — D-227, 2026-10-25; amended from depth 32 before genesis]`. *History: measured on the retired Noir circuit, 7,310 gates, still 2¹³, the proof and the 6,920 B payment unchanged on the wire (`../bench/note_tree_depth/`).* The built PLONK circuit proves depth 40 too (`../circuits/plonk/README.md`: 46,036 constraints in a 2¹⁶ domain, the 778 B payment). The DW-37 rollover stays a documented, unbuilt escape hatch (`TRANSACTION-CONSTRAINT-FUTURE.md` §2.7); ⭐ **The tree's leaf 0 is the network's own first leaf (Story 16.38, D-824 §1, D-825 §1, DW-1024; `[CANDIDATE]`, moves the genesis before Story 1.12).** A payment's statement names a root, an epoch and a nullifier and no network, and the three networks' trees used to pass through the same roots (Story 16.37: all 24 cross-network cases accepted). Each network's genesis tree now holds one leaf, `L = H(TAG_NETWORK_LEAF, net byte, G0_hi, G0_lo)`, where `G0` is the genesis hash with the empty root set as `note_root`; it is unspendable (no opening exists), it is in the genesis `note_root` (so `G` covers it), the first coinbase note is leaf 1, and the wallet carries `L` compiled in, never from its node. Derivation, known answers and the limits it does not close: `../circuits/plonk/REGISTRY.md` §7; `G0`, `L` and the genesis root are in `../genesis/MANIFEST.derived`. No circuit, key, statement or payment byte changed.
- its **nullifier** is correct, so it cannot be spent twice;
- **`owed` is computed exactly from the note's amount and `k(age)`**, which the proof looks up with a private age (§4.1, §4.3);
- value is conserved: `input = output + change + owed + fee`;
- the output notes are well-formed.

*History, before D-233.* **Measured on a laptop** (`i5-1135G7`, no GPU), UltraHonk (the retired stack; the built stack's figures are in §3.3a and at the top of this document):
**8,979 gates, 0.33 s to prove, 36 MB of RAM, 14,656-byte proof, ~10 ms to verify.** Under D-22's Keccak
transcript the same circuit proves in the same time and its proof is **8,000 B**. `[MEASURED — ../archive/experiments/noir-proof-size/]`
`[MEASURED]` ✅ **Q-C6 (the phone) was answered by Story 3.6 on the built prover:** 2.5 s and 167 MB one-input, 4.8 s and 360 MB two-input on all eight cores of a Galaxy A36; 14.1 s and 27.8 s with the proof forced onto its four slow cores (`../docs/research/phone-proving.md`). The spike's 11.6 s figure in §3.3a was the spike's, not this.

### 3.2 Fees: in AGC, per byte, from inside the proof

`[DECIDED 2026-09-18]`
- **The fee is AGC**, taken from the spent note and made public by the proof (the `fee` term
  above). **Nothing outside AGC is ever paid.**
- **It is charged per byte, and blocks have a byte cap.** ⛔ Jean's **K-3**: with a
  ~8 KB proof (14.6 KB before D-22), a low per-*transaction* fee lets anyone fill blocks cheaply. **"Low" means
  the lowest price at which spam is still expensive, and that floor is real.**
- **Miners collect it.** Merge-mining costs them almost no electricity, but it does cost
  them **running an AGC node**. **The fee must cover that, or pools will not join** (M-2).

`[DECIDED 2026-09-27 — the founder, D-25]` The fee schedule: **112 atomic units per byte, a fixed constant**; block width follows **Monero's median rule under a 2²⁹ B ceiling**, so a minority miner cannot widen blocks (D-26); its numbers are D-30/D-31 (Monero's floor and clamp, a one-year long window, genesis prefill, surge 10). Derivation in
[`fees.md`](fees.md): **a payment costs 0.000940 AGC** at 8,392 B (D-32), **0.000775 AGC at D-33's 6,920 B (history); about 0.0007 AGC at D-234's 778 B with the re-derived constants, `fees.md` §9**; a day of blocks filled at the floor width costs **23.7 AGC**, at the 2²⁹ B ceiling **43,293 AGC** (both on the 112-a-byte, 6,920 B basis: history; at 778 B and the 60 s block, **35.1 AGC** a day of full floor blocks and **43,197 AGC** a ceiling day at 2²⁵ B, `fees.md` §9).
Story 1.6's measurement is in (D-32; Story 1.12 confirms it at the freeze). ⬜ **Not a genesis constant until Jean has attacked the median parameters, and one finding is open: at 112 atomic units a byte no miner is paid to widen
the median above its floor (`fees.md` F-1, Q-C29).**

### 3.3 The proof system: PLONK over KZG on gnark — a universal trusted setup, accepted

⛔ **RULED 2026-11-06, D-233 (founder): AGC's proof system at genesis is PLONK on gnark v0.16.4, on Aztec's Ignition setup (BN254, KZG); Groth16 is closed.** ⛔ **Story 14.8 cut the node and the wallet over: the payment is 778 B (D-234), verified in process by `../plonk-verifier/` under a compiled-in key pinned by sha256 (`../toolchain/pins.env`), and `circuits/payment/`, `bb`, `nargo` and the CRS handling are gone from the tree.** The attacked stack and its findings: `../testnet/results/story-14-10/findings.md` (no soundness, codec or zero-knowledge break found; not a certificate). `[CANDIDATE]`: nothing clears I-9. Measured record: §3.3a; the circuit: `../circuits/plonk/README.md`. ⚠️ **Everything below in this section, down to §3.3a, is the dated record of the UltraHonk stack that ran until Story 14.8, kept for the reasoning (the setup trust class, why KZG, the codec rules), not a description of what runs.**

`[MEASURED 2026-09-18 — Heiko; DECIDED by the founder, "do what Heiko suggests"]` ⚠️ **Corrected.** This
section first rejected Groth16 *because* it needs a trusted setup, as if AGC's proofs had none.
**They do.** Every Noir proof measured so far is **UltraHonk with KZG commitments over BN254**
(`bb` fetches the BN254 reference string, `~/.bb-crs/bn254_g1.dat`). That is a **universal**
setup (Aztec's multi-party ceremony; sound if any one participant was honest), the same trust
class as Aleo's Varuna SRS. **The real distinction is per-circuit setup (Groth16) against a
universal one (KZG).** ⛔ Under private amounts, a known setup secret mints coins nobody can
detect, so **the setup is a trust assumption AGC accepts on the record, not one it lacks.**

| | proof | prove | verify | setup |
|---|---|---|---|---|
| **UltraHonk / KZG, Keccak transcript** (`evm` target) — **chosen, D-22** | **8,000 B** | same as below | **~½ of below** | universal, trusted (BN254) |
| UltraHonk / KZG, Poseidon2 transcript (`noir-recursive`) — chosen until D-22 | 14,656 B | 0.53 s | 0.01 s | universal, trusted (BN254) |
| UltraHonk / IPA (`noir-rollup`) | 15,360 B | 0.97 s | 0.12 s | ⬜ transparency **not established** (needs Barretenberg source) |
| UltraPlonk (`bb 0.82.2`) | 2,144 B | ~3× CPU, ~5× RAM | — | universal, trusted (BN254) · ⛔ removed from Barretenberg (D-22) |
| Groth16 | ~200 B | — | — | per-circuit, trusted ⛔ |

`[MEASURED on archive/experiments/money-flow/noir/pay, same laptop]` **Why KZG:** at 381 tx/s, IPA's 0.12 s verify is
**~46 cores per node** against ~4 for KZG, which breaks the ordinary-server budget (§9).
`[DERIVED — Winston]` Assumption recorded: **BN254 gives ~100–110 bits of security.**
✅ **Q-C5 closed by D-22** `[MEASURED 2026-09-24, ../archive/experiments/noir-proof-size/]`. The Keccak row is the same proof
system and the same setup. Only the Fiat–Shamir hash differs, and the proof is no longer padded for
in-circuit recursion, which AGC never does. **Its size now grows with the circuit:**
`2,624 + 384 × ⌈log₂ gates⌉` bytes. On the test circuit (2¹⁴) that missed D-18's ≤ 8 KB by ~0.35 KB (~8,352 B a transaction).
✅ **Decided by D-33 (2026-09-27):** the wire form sends each curve point compressed (Story 1.19's codec, now `../proof-codec/` since Story 13.6; measured in `../archive/experiments/noir-proof-size/` §4) and **does not
send the 8-word pairing-point object**, which is always zero for a circuit that verifies no proof inside itself; the node writes the zeros back
before verifying, so a prover cannot choose another object (H-3, closed by construction). "8 KB" is **8,000 B**. **`circuits/payment` (2¹³) is 6,528 B of
proof on the wire and 6,920 B a transaction `[MEASURED]`, 1,080 B under budget.** The ceiling is **`log_circuit_size` ≤ 14** (read from the vk), at
which a transaction would be 7,272 B `[DERIVED]`.
*History: this rule and the sizes above are the retired UltraHonk proof's (before Story 14.8).* ⛔ **Frozen legal-encoding rule (Story 13.7, D-230, the founder 2026-10-30):** the codec refuses the identity point (32 zero bytes) in the LAST point slot of the proof, the KZG quotient `W`, with its own reason (`infinity-in-kzg-quotient`), in `compress` and `decompress`, before `bb` runs (`bb` returns an error, not `Ok(false)`, for that input). The other 25 point slots keep the identity as a legal encoding. 0 bytes on the wire, 6,920 B and the verification key unchanged; a changed legal-encoding set is T1 at Story 1.12. `[CANDIDATE]` (I-9). **Today, for the 512-byte PLONK proof** (`../plonk-verifier/src/codec.rs`), the identity point is refused in **all nine** point slots, and there is one legal encoding for each proof ([`../plonk-verifier/README.md`](../plonk-verifier/README.md)).
⛔ **Never a `-no-zk` target:** a non-ZK proof can leak the payment's private inputs.

**Replacing the proof system** `[CANDIDATE: Story 13.8, D-222, Q-C39; the founder 2026-10-25: keep the option open at genesis, decide no size now]`. A smaller or different proof arrives after genesis as **a new body list**, never as a variant of the payment list. **The list is the version:** payments are fixed-size chunks with no length prefix (`blocks/agc_block/codec.rs`), so a different proof length cannot ride in the v1 list with or without a version byte, and appending a list appends one sub-root and moves no other list's root (§2.6; 8.7d and 10.2 did it); it moves `body_root`, and the genesis if added before genesis (14.8a did), while after genesis it is scheduled by the header `version` (Story 17.20, §2.6), so earlier versions keep their roots. A replacement therefore needs, and only this: (1) a new body list with its own `body_root` label; (2) its own relay kind; (3) its own transaction-id label; (4) a **compiled-in key row**, admitted only by a hard fork. ⛔ No config file, CLI flag, environment variable, signed item, Foundation item or checkpoint ever supplies a verification key (test: `no_config_cli_env_signed_item_or_checkpoint_path_reaches_a_verification_key`). **Byte 0 is reserved at zero bytes:** byte 0 of a v1 payment is the top byte of a canonical big-endian `root`, never above `0x30`, so `0x31`-`0xFF` (207 values) are refused FIRST (after only the minimum-length check) by `PaymentTransaction::from_wire_bytes`, before the proof is decompressed, with `WireError::ReservedRange`. That refusal scores nobody, bans nobody and is never put on the bad-block list (it is a property of the bytes, not a verdict that costs the sender anything to repeat). ⛔ **Reserved means refused, for ever, by every v1 node; there is no "accept unverified" path** (a soft-fork-style acceptance is an undetectable mint on a shielded chain). Cost: the payment kept its size (**0 bytes** on the payment; ⚠️ the new LIST costs 4 B a block, its count, on every node for ever: Story 14.8a measured it, and §2.6 / Story 17.20 say how a later activation is scheduled as a function of the header version, with no hard fork for the list set itself; the payment was 6,920 B on the retired UltraHonk stack when this was written, 778 B on PLONK since Story 14.8); the verification key and the circuit are unchanged; a bad payment is refused earlier, so verify time falls for junk and is unchanged for honest payments. **Obligations on any such fork (D-222 section 4):** fees and block weight charge the larger of a payment's bytes and its verify cost (a smaller proof packs about 2.7x the verifications into a full block, so a byte-only fee under-charges it); the junk budget is charged in microseconds per list, not as a count at a flat 6,400 microseconds (`junk_defence.rs`); no proof verifies under two keys; the same note gives the same commitment, root and nullifier under both systems (I-11); I-9 applies to the new circuit and prover; an activation margin against the 1,440-block rewind limit (D-108 B); and **a sound version is never sunset and a pool is never closed** (closing confiscates). I-11 and I-12 (section 10) are what make the swap possible: one nullifier set for every payment list, and every amount entering or leaving the note tree public. ⭐ **First real use (Story 14.8a, D-234 §3, D-813, 2026-11-14): the two-input payment is the sixth body list** (§2.6), with all four of the items above (`agc_body.two_input`, an ids-based root appended last; relay kind 8; the id label `agc_transaction.two_input`; the compiled-in key row `GENESIS_VK_TWO_INPUT`, pinned by sha256) and the obligations it met: the junk budget is charged per list (`verify_cost_us`), no proof verifies under two keys (tested both ways), one nullifier set spans both lists. What the recipe did not name, and the hook cost in practice, is recorded in Story 14.8a's Spec Change Log ("What the hook cost", for Story 16.3): the pool's double nullifier index, the pruned record's format (version 4), the wallet-facing reads in leaf order, the effect order, and the genesis manifest's second key line.

**If the break is a quantum computer,** what AGC does in order, what is not built and what cannot be repaired is [`quantum-playbook.md`](security/quantum-playbook.md) (Story 24.1, D-845, `[CANDIDATE]`). A hash-based replacement proof of the measured size does not pass the block, relay or mempool limits as the code stands; the limits are listed in its section 7a (Story 24.3, DW-1404). So the four items above are not all that a replacement of that size needs, and the one-input payments are not a list that a list set can retire (DW-2120).

### 3.3a Proof-system options with privacy kept: the measured record of 2026-11-06

⛔ **The founder ruled on 2026-11-06: PLONK (D-233, closing Q-C42 below). What follows is the evidence for that ruling, kept as written.** Scope: Epic 14 (`../an internal planning record (not published)). ⛔ **D-234 (founder, same day) rules the format: 778 B a payment, `rseed` kept, so not the 746 B below; a separate 2-in-2-out circuit; D-25's fee formula kept, so a payment costs about 0.0007 AGC, not the lower figures below.** `[CANDIDATE]`: the ports are measurement spikes, none has had a soundness review, and nothing here clears I-9. *(History: the running code stayed UltraHonk on `bb` until Epic 14's cutover; Story 14.8 made it.)* the founder's order for judging these: **1. small transaction for the hobbyist, 2. fast transaction.** Full research, sources and reasoning: [`research.md`](../archive/research/technical-proof-system-choice-for-agc-payments-2026-11-06/research.md). Evidence: [`../bench/plonk_spike/`](../bench/plonk_spike/README.md), [`../bench/note_merge_pricing/`](../bench/note_merge_pricing/README.md).

**The built stack, beside the spike's figures below** (added 2026-11-19, Story 14.11's review; every figure in the table that follows is the SPIKE's and stays as written). Bytes first: **778 B a payment, 822 B with two inputs** (`../circuits/plonk/README.md`, test `TestLayoutIsD234`; the spike's 904 B and 746 B were other layouts), **708.1 B kept a payment once proofs are pruned** (`fees.md` §9, DW-803). Then speed: **46,036 constraints in a 2¹⁶ domain** (the spike's 48,312); a prove on the build server **1.5-1.7 s on 12 threads, 4.1 s on one** (`../circuits/plonk/results/measure.txt`); **on a Galaxy A36, 2.5 s and 167 MB one-input, 4.8 s and 360 MB two-input on all cores, 14.1 s and 27.8 s on its four slow cores** (Story 3.6, `../docs/research/phone-proving.md`, `../testnet/results/story-3-6/`; the spike's budget estimate was 11.6 s on four slow cores and 26.6 s on two); **a verify by AGC's Rust verifier, one thread, median 1.86-1.90 ms, p99 2.05-2.76 ms** (`../plonk-verifier/README.md` "Speed"; the budgets use 1.95 ms). The attack record of the built stack: `../testnet/results/story-14-10/findings.md`. `[CANDIDATE]`; nothing clears I-9.

**The savings, on the real payment circuit.** `[MEASURED]` unless marked. The same witness passed the live Noir circuit and the gnark port, and 14 of 14 honest and attack cases got the same verdict from both (parity, not soundness). Phone: Samsung Galaxy A36 (SM-A366B, Snapdragon 6 Gen 3, 4×2.4 GHz + 4×1.8 GHz, 5.5 GB, Android 16), command line over `adb`, not an app. "Budget estimate" pins a prover to the phone's four 1.8 GHz cores: an estimate, not a real budget phone.

| | `bb` today | gnark PLONK (v0.16.4) | Groth16 (gnark) | UltraPlonk |
|---|---|---|---|---|
| gates / constraints | 7,310 | 48,312 (2¹⁶ domain) | 16,745 | 9,128 (test circuit) |
| proof on the wire | 6,528 B | 520 B as gnark writes it; 512 B on a fixed format `[DERIVED]` | 164 B as written; 128 B on a fixed format `[DERIVED]` | 2,144 B |
| **transaction** (+ today's 392 B) | **6,920 B** | **904 B** (−87%) | **520 B** (−92%) | **~2,536 B** (−63%) |
| **transaction with the four trims below** | 6,762 B | **746 B** (−89%) | **362 B** (−95%) | not assessed |
| **prove, fast cores, 4 threads** | **0.36 s**, 22 MB | **1.9 s**, 150 MB (2.5 s from the compressed key) | **0.38 s**, 52 MB (1.0 s from the compressed key) | not run on a phone; 7.2-7.5 CPU-s, 150 MB on a laptop |
| **prove, budget estimate, 4 threads** | **1.33 s**, 22 MB | **11.6 s**, 190 MB (13.9 s from the compressed key) | **2.0 s**, 67 MB (6.0 s from the compressed key) | not run |
| prove, slow cores, 2 threads | 1.94 s | 26.6 s | 11.6 s (3.35 s proving) | not run |
| merging (2-in-2-out), fast / budget, compressed key | 0.46 s / 1.72 s | 4.8 s / 27.3 s | 1.6 s / 9.2 s | not run |
| proving key shipped with a wallet, compressed / raw | none, but the setup file's points | 4.2 / 8.4 MB | 3.6 / 7.2 MB | not assessed |
| merging, transaction `[DERIVED]` | ~7,346 B | ~946 B | ~562 B | not assessed |
| verify, in process | 3-4 ms (harness, laptop) | 4-6 ms (Go, laptop) | 1.5-3 ms (Go, phone); ~9 ms on slow cores | not measured |
| setup | Aztec Ignition, universal | **Aztec Ignition, verified working here** | a new ceremony for every circuit | Ignition |
| status | pre-release, pinned; DW-555 open | maintained, audited, Linea production | same library; §3.3 rejects per-circuit setups | ⛔ removed from Barretenberg, no upstream |

**Trims that work on any prover.** Reserved tag bytes, DW-40: **62 B** (take it; gives up fork-free tag lookup). One shared `epk` for both outputs: **32 B** (likely; Heiko to check). AEAD tag, since the commitment check catches bad notes: **32 B** (likely; Heiko to check). `rseed` 32 → 16 B: **32 B** (Heiko's call; the hiding margin falls to 128 bits). Total **158 B**. Skip: narrower fee and epoch (7 B; a fee cap could bite under congestion) and a short root reference (29 B; breaks across reorgs and collides with D-222's reserved range).

**Trims that only apply on `bb`.** The 8 evaluations opposite the vk's identity commitments are always zero: **256 B** (structural; `Q_LOOKUP`, `Q_ELLIPTIC`, `Q_MEMORY`, `Q_NNF`, `TABLE_1..4`). `g(1)` in each sumcheck round is computable, `g(0) + g(1) = target`: **416 B** (13 of 13 rounds on the committed canary). The 20 non-zero fixed-polynomial evaluations are computable by a node that holds the tables: **640 B** (2 of 20 confirmed, `LAGRANGE_FIRST` and `LAGRANGE_LAST`; the rest `[DERIVED]`; up to 5 MB of tables and roughly +10 ms a verify `[ESTIMATE]`). `bb` still verifies the whole rebuilt proof, so a wrong rebuild refuses an honest proof and cannot pass a bad one. All together on `bb`: **5,450 B (−21%)**.

**What it means for a hobbyist** `[DERIVED]`, each payment counted once (`../bench/plonk_spike/results/hobbyist_model.txt`):

| | bytes | download a month, 100M wallets ×1 | download a month, 50M ×30 | fee at today's C1 only, AGC ⚠️ | wallets before today's 6 MiB block limit | unpruned a year, 50M ×30 |
|---|---|---|---|---|---|---|
| `bb` today | 6,920 | 0.69 TB | 10.4 TB | 0.000775 | 20M | 133 TB |
| `bb`, all trims | 5,450 | 0.54 TB | 8.2 TB | 0.000610 | 25M | 107 TB |
| PLONK, fixed format | 904 | 0.09 TB | 1.4 TB | 0.000101 | 153M | 25 TB |
| PLONK + trims | 746 | 0.07 TB | 1.1 TB | 0.000084 | 186M | 22 TB |
| Groth16 + trims | 362 | 0.04 TB | 0.5 TB | 0.000041 | 382M | 16 TB |

Pruned storage does not depend on the prover: 874 B a payment today, about 588 B after the trims and removing the 128 B stored twice. ⭐ **The relay sends each payment 6-11 times by reading the code (§9, unmeasured). Fixing that is worth about as much as the move from `bb` to PLONK, and the two multiply** (road-to-genesis step 9).

**No privacy at all, priced and rejected by the founder (2026-11-06: "keeping the privacy of course").** A fully public transaction is about 162 B `[DERIVED]`: note reference 8, signature 64, two outputs of 40, fee 8, city 2. Recorded so the price is known and nobody re-derives it.

**Setups.** gnark PLONK runs on the pinned `bn254_g1.dat` and `bn254_g2.dat`: all points on the curve, `[τ]G2` in the subgroup, `e([τ]G1, G2) = e(G1, [τ]G2)`, an honest proof verifies and a tampered `owed` is refused (`../bench/plonk_spike/aztec_srs.go`). So PLONK needs no new ceremony. The loader is this spike's own and unreviewed. Groth16 needs a new phase-2 ceremony for the circuit, for every audit fix to it (Story 7.3) and for any merge circuit, and a leaked secret mints undetectably under private amounts.

**Proof encodings.** gnark PLONK refused non-canonical scalars 7 of 7 and non-canonical `x` 5 of 5 where applicable. Its reader ignores a trailing byte, so AGC would need its own strict fixed-length codec. A hostile length field was a fatal out-of-memory on 0.14.0 and a clean error on 0.16.4. Whether a third party can derive a second valid PLONK proof without the witness was not tested. Groth16 proofs are publicly rerandomisable by design; D-86 makes a variant a different block, but Heiko must assess it.

**Known costs of moving.** ⚠️ **No working Rust verifier:** `sp1-verifier` 4.2.1 failed on current gnark output, so AGC would own a consensus verifier, or bridge Go into the node. PLONK's move is **35-45 points** `[ESTIMATE]`, with every review redone, and it removes the `bb` child and the dead-hasher failure class (Stories 13.1, 13.10, 13.13). ⚠️ **Staying on `bb` also has a cost:** our pin `5.0.0-nightly.20260522` falls in the affected range of GHSA-2hc8-mq24-76v2 (High; DW-555), exposure untested, and a bump changes the vk, so it must happen before the freeze. All paths sit on BN254, about 100-102 bits.

**Corrections of figures given to the founder during the session.** UltraPlonk is ~2,536 B, not 2,171 B (1,779 B in `../archive/experiments/noir-proof-size/` is its vk). Groth16 is 520 B on a fixed format, not 556 B. `bb` 2-in-2-out proving costs ×1.42 on one thread, not the "roughly ×2" estimate in the step 5 brief.

**The room's attacks on this record, 2026-11-06.** `[MEASURED]` unless marked; files in `../bench/plonk_spike/results/`, code in `attack.go`. The positions in D-232 are the orchestrator's in the room's voices, not independent reviews.
- **Survived: the setup.** All 65,540 points gnark uses are consecutive powers of the same τ, by a random-combination pairing check, and a swapped point fails that check. The first check had only tied one point to the G2 point.
- **Survived: the port.** 83 differential cases against the live Noir circuit: boundary values, every field ±1, 2⁶⁴ and 2³² overflows, field wraps and consistent minting attempts. 78 agree. The other 5 are artefacts of the test, each explained in D-232, with no real difference found. Each of the 12 public inputs alone breaks verification. Setup is deterministic: two runs gave identical `vk`, `pk` and circuit hashes. ⚠️ This is parity, and no under-constraint review has been done.
- **Survived: PLONK malleability, on paper.** PLONK is proved simulation-extractable out of the box (Ganesh et al., ePrint 2021/511), which rules out a third party mauling a proof in that model. gnark's implementation was not checked against the paper.
- **Fair comparison, checked.** `bb`'s times exclude witness generation and gnark's include it. On the laptop `nargo execute` takes about 0.6 s, nearly all of it recompiling (`nargo compile` alone takes the same), so solving the witness is tiny and the comparison stands. ⚠️ But today's wallet runs `nargo` for each payment (`wallet/src/send.rs:540`), so a phone wallet on `bb` needs the solver as a library (DW-712).
- **Corrected: slow key loading.** Most of Groth16's phone time was decompressing its key. A raw key file loads in about 0.15 s on slow cores, at twice the download. That moved Groth16 from 6.0 s to **2.0 s** and PLONK from 13.9 s to **11.6 s**.
- **New: Groth16 rewriting works.** From a real proof and no witness, `(-A, -B, C)` and a full rerandomisation both produced different bytes that verify. Anyone can do this to any payment in flight.
- **New: compact relay and proof variants (DW-711).** The compact relay's short id is the nullifier, while D-86 binds proof bytes into `body_root`. A node holding a different proof for that nullifier rebuilds a block that does not match, and must fetch. On any path the sender can make such a variant, because proofs are randomised. Under Groth16 anyone can. `[DERIVED]`, not run. Step 9 must handle it. ⭐ **Handled by Story 4.7 (2026-11-15): the relay id is the transaction id, so a variant the receiver holds is simply an id it does not hold, and exactly that payment is fetched, in the first round (§9, "Compact relay on the live path").**
- ⛔ **New: shrinking a transaction weakens the spam limits unless the fee constants move (DW-710, I-10).** Fees and block width are per byte, while verification and kept state are per payment. The same AGC a day at the ceiling buys the same bytes but many more payments `[DERIVED]`, `results/spam_model.txt`:

| | payments in a 2²⁹ B block | cores to verify at the ceiling | kept state a day at the ceiling |
|---|---|---|---|
| `bb` today | 77,582 | 2.3 | 49 GB |
| PLONK, fixed format | 593,883 | 22 | 374 GB |
| PLONK + trims | 719,666 | 27 | 453 GB |
| Groth16 + trims | 1,483,068 | 31 | 933 GB |

  The fix is to re-derive `fees.md`'s constants: the 1B-wallet block at 72% needs only 2²⁶ B under PLONK and 2²⁵ B under Groth16, and the floor falls with it. ⚠️ **So the fee column above overstates the benefit.** C1 is defined as `f × 600 AGC ÷ ceiling`, so a 2²⁶ B ceiling gives about 894 atomic units a byte and **a PLONK payment still costs about 0.0008 AGC**. A smaller transaction saves the hobbyist's bandwidth and disk, not the payer's fee, unless the founder rules otherwise. Consensus constants, before the freeze.
- **Open, not attacked:** DW-555's forger, zero knowledge of gnark's prover on this circuit, real low-end phones and apps, and a Rust verifier.

**The two questions that decide it, both the founder's (Q-C42).** (1) Is about 12 s acceptable on the cheapest phones? ✅ **The founder, 2026-11-06: yes; "over time, new phones will also come".** (2) Does the rule against a per-circuit setup stand? ✅ **The founder, 2026-11-06: yes; "PLONK it is" (D-233).**

**Ceremonies, for question 2** `[CITED]`, sources in `../archive/research/technical-proof-system-choice-for-agc-payments-2026-11-06/research.md`. A ceremony is a sequential multi-party computation that produces a proof system's public parameters, safe if one participant destroyed their secret. Tornado Cash: 1,114 contributions, about two weeks (May 2020). Aztec Ignition, universal: 176 participants, about 10 weeks (2019-20). Zcash Powers of Tau: 87 contributions, about 5 months; Sapling's circuit phase: about 90, about 3 months (2018). Penumbra's first phase: over 15,000 contributors, about 2 months; its circuit phase was announced as weeks. **Precedents:** Zcash found a counterfeiting flaw in its Sprout parameters on 2018-03-01 and closed it with Sapling on 2018-10-28, about 8 months, on a planned upgrade that carried a new ceremony; pool totals gave no sign of use. Zcash then removed setups in NU5 (May 2022), calling them hard to coordinate, a systemic risk and repeated at each upgrade, at the cost of larger transactions. Penumbra, a privacy L1, chose Groth16 with a ceremony.

| answers | the path |
|---|---|
| 12 s fine, rule stands | PLONK, 746 B |
| 12 s not fine, rule stands | `bb` with trims and the relay fix, about 5,450 B, then a later move by D-222's new list |
| rule lifted | Groth16, 362 B, 2.0 s, with a public ceremony per circuit |

📐 **Dated note, 2026-12-08 (Story 24.7a, P2; D-837, D-900, D-904, D-909) `[CANDIDATE]`:** **the circuits moved; the measured record above is the OLD statement's.** `circuits/plonk/payment/` and `payment2/` are now the age-free circuits (the age and `k` private, `k` looked up in the frozen table's depth-13 tree, both outputs free of the spender's key, the nullifier over the note's `r`, no `epk`, 4-byte tags, the trailer hash in slot 0's digest): **57,872 constraints + 10 public inputs** (2^16 domain, 65,539 powers) for one input and **106,454 + 13** (2^17, 131,075) for two, exactly as Story 17.26a measured them (`TestStory1726aBudgets`; `circuits/plonk/REGISTRY.md` §9 is the statement). The 46,036 and 82,349 constraints, the 12 and 17 public inputs, the 778 B and 822 B layouts, the keys and the proving times quoted in this section and §9 are the old circuits', and stay the figures of what is deployed until the keys, the node and the wallet follow in this same story; no byte of a wire, no pin and no genesis value has changed yet. `[CANDIDATE]`: nothing here is audited (I-9).

### 3.4 ⛔ Rules the real circuit and node must meet before anything is frozen

`[DERIVED 2026-09-18 — Heiko's review of archive/experiments/money-flow/noir; DECIDED by the founder]` *(Status after Story 14.8: H-1 to H-3 are carried by `../circuits/plonk/REGISTRY.md` and Story 14.10's record; H-4 below names the built stack's pins. The circuit paths and tags named in the rules are the Noir circuit's, history.)* The test chain proved the
money flow. **These are what it got wrong or left out, and the verification key freezes at
genesis**, so each is pre-genesis only:

- **H-1: domain separation.** In the test circuit `h1(x) = h2(x, 0)`, and public keys, nullifiers
  and Merkle nodes all share one `h2`. **Every hash role gets its own domain tag.**
  ⚠️ **H-1 means one registry, not one format** (D-56). The five frozen tags (`AGC/v1/<role>`) are Poseidon2 field elements
  inside the circuit (`circuits/payment/README.md` §3). The node's Monero-seed storage key (`seed_key`, in the chain index)
  is a different convention in a disjoint namespace: a Blake2b prefix `"agc-seed-key"` hashed into an LMDB key. No collision.
  Its injectivity holds on two conditions, recorded so the next key is not a third convention: (a) the convention diverges on
  purpose and any further tag is registered in `README.md` §3 with its namespace, and (b) **injectivity rests on exactly one
  variable-length field after a constant prefix**: true today, and gone the moment a second variable-length field is appended.
- **H-2: a root-history window.** The test node accepted only the *current* root, so two
  concurrent payments could not both land. **Nodes accept any root from a recent window; the
  nullifier set alone prevents double-spends** (the test's fresh double-spend was caught by the
  nullifier, as it must be).
- **H-3: the circuit's city bound is headroom; the node's is the roster.** The circuit proves `city < CITY_ID_BOUND` = 65,536 (D-211; `city` stays a `u32` in the circuit, the value fits the 2-byte wire field, no wire change), so a city added by a Foundation decision can receive demurrage without a new circuit. The node still refuses any id not on the live roster, or removed: ⭐ since Story 10.4 the live roster is the 28,414 genesis cities (`ROSTER_SIZE`, D-808, frozen roster; 28,536 was D-806's) plus every city a complete Foundation decision added, **from its admission epoch and not before**, so the validator bounds a city by `CITY_ID_BOUND` alone and the STATE checks membership at the spend's epoch (`AgcChainState::check_payment_city`; `CityNotYetAdmitted`, `CityNotOnRoster`; `mechanisms.md` §3 item 7). Built by Story 10.4a: the verification key was regenerated (`log_circuit_size` stays 13, the wire stays 6,920 B). `[CANDIDATE]`: the change restarts any review of the circuit (H-4).
- **H-4: pinned toolchain, and re-audit on change.** ✅ **Pinned in
  [`../toolchain/pins.env`](../toolchain/pins.env)**, checked by `toolchain/check.sh`: Go 1.26.8 (tarball and binary), gnark v0.16.4 and gnark-crypto v0.22.0, the `agc_prover` binary, the vendored source tree, the two proving and two verification keys (one-input and two-input circuits), the BN254 G1 and G2 reference strings, and the spiked Tari commit, each by sha256. gnark and the Rust verifier are unaudited (I-9); `[CANDIDATE]`. **Pin exact versions. An audit clears only what it reviewed:** any
  circuit changed after the audit starts is audited again (`I-9`). *History: `nargo 1.0.0-beta.22` and `bb 5.0.0-nightly.20260522` were this row until Story 14.8; both were pre-release, and `bbup` warned of a past critical UltraHonk soundness bug.*
- **One copy of the consensus math.** The node calls `reference/phase1-math`; it never
  re-implements it. In the Monero era three copies drifted.
- **📐 The nullifier is positionally independent, therefore duplicate commitments collapse rather than multiply**
  `[DECIDED 2026-10-05 — D-53 §2; a named invariant]`. The nullifier is `H(TAG_NULLIFIER, sk, commitment, r)` (`r` is the blinding that opens the commitment), a function of
  nothing positional (`../circuits/plonk/payment/spend.go`'s one nullifier constraint). Two identical commitments in the tree
  therefore **share one nullifier**: the first spend nullifies both and the second leaf is dead, so value is destroyed and
  never created, and conservation makes the attacker pay for it (duplicating a victim's note costs the attacker its value;
  duplicating a pending coinbase costs a full block reward and leaves the miner whole). ⛔ **So the node deliberately has no
  global commitment-uniqueness check** (it would cost a commitment index and, for the coinbase side, `M` = 1,440 Poseidon2
  hashes a block on mainnet to prevent an attack that gains the attacker nothing: itself an I-10 regression); the in-block
  duplicate scan stays because it is free. ⚠️ **The ruling is conditional, one line deep:** the moment a nullifier becomes a
  function of the leaf index, two identical commitments become two independently spendable notes with distinct nullifiers,
  which is a double spend and inflation. The case
  `nullifier_does_not_depend_on_the_index` (`../circuits/plonk/vectors/src/cases.rs`) fails the day someone proposes it.
- **Three reorg refusals of `AgcChainState` were authored by the review room, not by the founder**
  `[ORDERED BY D-55 §4 — room-authored, pending the founder's renegotiation]` (joining the §10 frozen-row item on Story 2.6b: **one
  sitting, not two**; D-56 corrected the count: **three refusals, two orderings**). (1) **A reorg's depth is capped** (`MAX_REWIND_DEPTH`, 1,440, and a new branch of at most `MAX_BRANCH_LEN`), and
  the cap is refused before any delete. (2) **A reorg's new branch is judged in full before the first write**: every header
  passes the one implementation of the header checks the apply uses (version, the median rule, the future time limit, the seed's
  age, the proof of work against the difficulty the branch's own window owes it), with branch-derived context, then the chain
  is rewound in one atomic batch per block and the branch is applied. *Nothing is destroyed until the replacement has passed every
  check that could refuse it.* Both live in `reorg`/`validate_branch`: AGC-path-only, no live caller, the legacy
  `reorganize_chain` untouched, so no node can observe a difference today. ⛔ A room-authored consensus semantic must never read
  as human-owned intent. (3) **A node cannot follow a reorg deeper than one day, nor rewind below its root window's retention**
  (`RewindBelowRetention` in the state, `RewindBeyondRetention` in the window): the window retains `ROOT_WINDOW_LEN +
  MAX_REWIND_DEPTH` = 1,640 heights and evicts the rest, so a node that reached height `T` cannot be rewound below about `T - 1,440`,
  even across repeated shallow calls. ✅ **ANSWERED 2026-10-08 by D-62 §2** (the room, on the founder's standing delegation): the
  **bound is ratified** — it refuses nothing any node can observe today — and the **policy** for a deeper split is Story
  2.6c's acceptance work (DW-113), with two things now known rather than assumed. 🔴 **A checkpoint cannot rescue a stuck
  node:** per §2.3's own semantics a checkpoint **forbids** reorging away from a chain the node already follows; it does
  **not** re-point one, so "resync from a checkpoint" is not a thing this mechanism does. ⛔ **And a node stuck below its
  floor must SAY SO** — it refuses and keeps validating happily otherwise, which is a node that cannot follow the chain while
  looking fine. Deeper splits need a manual resync, and that is accepted: causing one means out-mining the network for a day,
  which is the 51% assumption already priced. (Policy: DW-113.) ⛔ D-56: the pre-write checks above are a **reduction** of what a bad branch can make a node delete,
  not a close; the real defence is fork choice (accumulated work), which is Story 2.6c's (DW-124). (The seed-length *rejection* the room first ordered was **withdrawn** by D-55 §4: it was a storage-keying
  bug, now fixed as one, and no block is refused for its seed's length.)
- **Encrypted note outputs.** The test wallets knew every secret. Real recipients must find
  their notes: each output carries a ciphertext only the recipient can open.
  `[DECIDED 2026-09-22 — D-17; Q-C24 closed]` Zcash-style note encryption (no memo field; **120 bytes an
  output** `[MEASURED 2026-09-27, D-32]`: a 32-byte ephemeral key, the 32-byte tag field and a 56-byte ciphertext) with the key exchange
  on **Grumpkin**, which cycles with BN254 and is already pinned. Detection by a **1-byte view tag** (Monero's),
  in a **32-byte tag field reserved at genesis** whose byte 0 is that tag, and tag lookup can be added later
  without a format fork. ⚠️ *Measured (D-32): the tag is a hash of the ECDH shared secret, so a wallet still does one scalar
  multiplication and fetches the 32-byte ephemeral key of every output. The tag saves ~1% of the CPU of a scan, not 256× (it saves download, 2.6×); the reserved field, used for
  tag lookup, is what would remove the cost (§9, Q-C28).* **The circuit binds a hash of the ciphertext and does not prove the
  encryption** (AES-128 in Noir is ~380k constraints against an 8,979-gate circuit). The binding is **Story 2.4's**: an in-circuit,
  domain-tagged Poseidon2 digest per output over `epk ‖ ciphertext` (**`CT_LEN` = 88**, `[DERIVED]` D-32; `epk` must be bound, or a relay could swap it) then the
  tag field, which the node recomputes and rejects on (Story 2.6); measured at 88 on a scratch copy of `circuits/payment`: 6,682 gates, 2¹³ `[MEASURED]`. The cost is
  **griefing, never theft**: a malformed ciphertext makes a note unspendable, never misdirected, and
  the recipient's note-commitment check catches it immediately. Full reasoning and sources:
  [`note-encryption.md`](note-encryption.md). ⛔ Heiko found no flaw and did **not** certify; I-9 stands.
  📐 **Dated note, 2026-11-28 (Story 22.6, D-836) `[CANDIDATE]`:** *"it saves download, 2.6×"* no longer holds. Since Story 16.9 the wallet fetches
  the ciphertext of every encrypted output of every scanned block that has one, whatever the tags say, so the tag saves
  a wallet on the gRPC source no download (§9, "What a wallet asks a node"). And *"griefing"* is not the only thing the
  unproved encryption allows: see [`note-encryption.md`](note-encryption.md), "The other direction: deliberate
  disclosure".

## 4. Demurrage — Mechanism 2, and the accounting the founder asked for

### 4.1 The rule, exactly

`[INHERITED — archive/eras/monero/architecture.md §3.5.1]` **Integer arithmetic only. Never a float.**

```
n        = epoch_now - note.epoch_stamp            // the note's age (PUBLIC before Story 24.7a; PRIVATE since: the circuit proves it, the chain sees only owed)
k(n)     = 995/1000 applied n times to 2^64, flooring at EVERY step
RULE:      owed · 2^64  >=  a · (2^64 - k(n))
           owed is the MINIMUM integer satisfying it
```

⛔ **The slack must be the minimum.** A prover free to overpay makes the overpayment a covert
channel and a wallet fingerprint.

⛔ **The per-step floor does not commute.** `995^n` computed any faster gives a different
number: 7 units off at 12 epochs, 69 at 240. **Economically nothing, consensus-wise a fork.**
`[COMPUTED — reference/phase1-math]`

### 4.2 The rate is flat: 0.5% a month, at every age

`[DECIDED 2026-09-18 — D-7]` **No surcharge, no refresh, no upkeep transaction.** A holder
who does not transact costs the chain nothing.

📐 **Zero upkeep requires a memoryless decay.** A rate that rises with age pays holders to
reset the age with a self-send, and a self-send cannot be told from a payment, so it cannot
be forbidden. Under the old surcharge a self-send saved 8.2% a year. **Under a flat rate a
refresh saves nothing, so nobody makes one.** `reference/phase1-math` holds this as a test,
and it fails the moment the surcharge is restored. `[MEASURED]`

**Given up, knowingly:** the extra push on long-held coins (~5.8%/yr for a year-long hold,
not ~14%); a monthly rhythm to city inflow; and the demurrage on coins whose keys are lost,
which never move.

### 4.3 `k(n)` comes from a frozen table

`[DECIDED 2026-09-18 — D-6, the founder; Q-C0 closed]` The genesis table is
`reference/phase1-math/k_table.bin` (7,910 × `u128` little-endian, 126,560 bytes),
**sha256 `dd653c0e9a1dfe213070ed16276689193de7ef042650f9520188f61779249561`**, generated by `cargo run --release --bin gen_k_table` and
proved equal to the stepwise rule at every entry by `the_frozen_file_is_the_rule_at_every_entry`.
`k(n)` depends on one small public integer and nothing else. **Compute it once, freeze it,
and every spend is one lookup.**
- **The full table, to the epoch where `k` reaches zero: 7,910 entries, 123.6 KB.** The worst
  case is **7,909 steps (659 years).** `[MEASURED — reference/phase1-math]`
- On Aleo the table beat computing the rule **77× on fee** (`../archive/experiments/aleo-upkeep/RESULTS.md`). On AGC's
  own chain, before the cutover, the lookup was a node-side array read, so the case only got stronger.
  `[DERIVED]`
- **In the proof, `k` is private.** The circuit looks it up by the private age in the tree of the table,
  and proves `owed` against it; the node sees neither. **The loop never enters the circuit.** Measured on Aleo, a
  full 2,036-step loop *in* a circuit ran out of memory at 10.3 GB. `[MEASURED]`

### 4.4 Lazy, not swept

`[INHERITED]` **Decay is settled when a note moves, never by a background sweep.** Nothing
ever walks the set of notes or the set of treasuries.

⛔ **ONE NAMED, BOUNDED EXCEPTION — the Foundation (Mechanism 4, §6a, D-66 F9/B, added 2026-10-08.)**
At each epoch boundary the Foundation's **public** balance is decayed and **300** city counters are credited (`FOUNDATION_SPILL_CITIES`, defined in `mechanisms.md` §2):
**O(301) writes, a number fixed in the design forever.** ⛔ **The rule above still stands as written** — 301 is not a
set walk, and ⛔ **nothing walks the notes or the treasuries.** ⭐ **Why it cannot be lazy like everything else:** a
holder's coins are note commitments, so **consensus cannot see a balance to take 0.5% of** — only the holder can, by
spending. **The Foundation's balance is public precisely so that consensus can compute the spill**, and that is the
whole of what makes this exception necessary. ✅ **I-10 holds: nobody can make 301 grow.**
⚠️ **This is the only exception, and it is written here so §6a.3's claim has something to point at.** ⛔ **A second
exception is a design change, not a precedent.**

### 4.5 The holder chooses the city

`[DECIDED 2026-09-17]` The wallet designates a city. **It must be on the roster**, and the
choice is **free and revisable**: a wallet setting, not a claim about where anyone lives.
**Nothing about location is proved**, which is what made the old OR-proof disappear.
`[OPEN — Q-C7, was Q4]` Per spend, or once per wallet?

### 4.6 What the wallet shows

`[DECIDED 2026-09-18]` **At any moment, the value the holder actually owns**
(`a − owed` at today's epoch), and **when sending**, *"you own X; this routes Y to city C."*
Exact, not estimated: it is the same integer the chain will charge, computed locally with
no transaction.

### 4.7 🔴 The accounting, at a billion wallets

`[DERIVED 2026-09-18, Jean; the arithmetic is checked]` **the founder named this as the biggest
upkeep. After D-7 it is not, and here is the proof, so the claim can be checked rather than
believed.**

Each spend adds **one** public record, and consensus does **one** addition:

```
spend publishes:   city (2 B) · owed (8 B)                       // 10 bytes since Story 24.7a (12, with a 2 B age, before)
node checks:       the proof verifies (the circuit looks k(age) up in the frozen table's committed tree; the node sees no age)
node does:         demurrage_in[city] += owed                    // monotonic, §5.2
```

| at 1B wallets, one payment each per month | |
|---|---|
| spends per second | **386** |
| demurrage bytes on chain | **4.6 KB/s**, 0.08% of the transaction bytes |
| counter writes | **386/s**, into a 28,414-entry table |
| the entire state it touches | **0.91 MB**: two `u128` counters × 28,414 cities |
| holders who do not transact | **cost nothing** (§4.2) |

✅ **Exact and auditable by anyone.** Every `(city, owed)` pair is on chain, so any observer
can re-add them and check each city's counter to the unit. **No holder, no prover, no batch,
no trust.**

✅ **The note pool is auditable the same way (Story 16.4, I-12).** Every amount that enters or leaves the note tree is public, so the
legitimate total is computed from the blocks alone: `pool(h) = Σ coinbase + Σ Foundation payment amounts + Σ release amounts − Σ payment fees − Σ owed`,
the last two over **both** payment lists (a one-input payment: one `fee`, one `owed`; a two-input payment: one `fee`, `owed_a + owed_b`), and
`in_tree(h)` is `pool(h)` less the coinbases not yet matured (a coinbase enters the tree `M` blocks late). It is defined once in
`reference/phase1-math/src/note_pool.rs`, computed by `audit::audit_note_pool` (which also checks the state's per-height reward, coinbase amount and
public-note amounts against it, and names the lowest height where they part) and reproduced from block files alone by `agc_pool_total`. ⛔ **It is an
offline audit, not a validity rule:** no block path calls it, no block is refused on its result, and nothing is stored or committed to. ⚠️ **A
counterfeit inside the hidden pool (a payment whose hidden outputs exceed its hidden input, possible only through a soundness break) changes no public
number, so this total does not detect it in normal operation. It is detectable only at a crossing, when notes move to a new pool with their amounts
public (I-12) and the crossed sum exceeds this total. This is accepted on the record** (D-804 (b), the soundness ceiling; `epic-16-context.md` item 6).
A height kept only as a pruned record cannot be totalled (DW-860).

📐 **Where the cost really is:** the **proof bytes** (§9) and **the miners' pay** (§2.2).
Demurrage accounting is the cheapest part of the transaction.

⚠️ **Why the accounting is not batched per city:** batching would hide individual amounts,
but at 10-second blocks, **about 93% of non-empty per-city totals are a single deposit** anyway (386 spends/s over
D-808's 28,414 cities; Jean's 88% was derived on a 15,000-city roster). It takes windows of roughly twenty minutes (about
ten on 15,000 cities) before an average city's total hides anything, and **small
cities never hide** (J-4). `[DERIVED — Jean]` **Per-spend publication is the cheap, exact
choice, and §7 records its cost.**

---

## 5. Mechanism 1 — the annual city deposit

### 5.1 The amount

⛔ **Mechanism 1 has no sunset (D-208, replacing D-104 and D-207):** each city's genesis rate (its own frozen `agc_per_year`) continues in every 25-year term, and at a
term boundary the Foundation MAY decide a different accrual per city for the next term, within `CITY_ACCRUAL_CEILING`. A dormant city may be
removed by that decision. The term length and the ceiling are defined in `mechanisms.md` §2 and the rules in §3 (this section defines neither).

⛔ **`[DECIDED — D-9, 2026-09-18, zones re-based by D-809, 2026-11-13, landed with Story 1.24; supersedes the flat 10,512/city/yr figure below]`
Five zones by REGION population, each city classified once at genesis and never re-tiered.** Quoted for exposition;
⛔ the floors (`ZONE_POPULATION_FLOOR`), the amounts (`ZONE_DEPOSIT`), the country adjustment and ceiling (D-843; D-809's `COUNTRY_CAP` until Story 1.26 lands) and the total
(`CITY_ACCRUAL_CEILING`) are DEFINED only in `mechanisms.md` §2:

| zone | region population at genesis | AGC/city/yr, before the country adjustment | cities on the genesis roster |
|---|---|---|---|
| Z1 | ≥ 3,000,000 | 60,000 | 167 |
| Z2 | 1,000,000 – <3,000,000 | 40,000 | 899 |
| Z3 | 300,000 – <1,000,000 | 20,000 | 5,349 |
| Z4 | 100,000 – <300,000 | 8,000 | 9,219 |
| Z5 | < 100,000 | 4,000 | 12,780 |

A city's region is its own area plus a 30 km band (each populated cell goes to the smallest city of the same country
within 30 km). ⛔ **D-843 (founder, 2026-11-28; landing with Story 1.26; it replaces D-809's flat 9 % country cap):** each country's amount is then scaled by a factor that follows its population, land and GDP (World Bank inputs; a cut never reaches a country's first 2,000,000 AGC), and no country receives more than its ceiling, at most 9 % of the yearly total; the excess is NOT minted. On the genesis roster China (6.40 %), India (5.08 %) and the United States (9.00 %) are held to the ceiling (`mechanisms.md` §2 defines the rule; this page quotes it). Each amount is rounded DOWN to whole AGC and
frozen per city as the roster's `agc_per_year`, which is the city's genesis rate: ⛔ the chain reads that amount, never
the zone's (D-809 item 7). The total is 236,732,605 AGC a year (`mechanisms.md` §2; it was 229,836,200 under D-809 with China 0.472401 and India 0.453869, history from Story 1.26).

`ROSTER_MIN_POPULATION` is **15,000**. ⛔ **The roster is D-806's UN-first list (founder, 2026-11-13; it replaced D-9's
GeoNames ≥15,000 cut of 34,100 cities):** every UN World Urbanization Prospects 2025 city (Degree of Urbanisation,
≥ 50,000, with its JRC boundary) is one city, and every GeoNames place over 15,000 that is not part of one is one city,
reviewed country by country (the social layer's `roster-2026-11/`, outside this repository since D-807). D-808 (founder, 2026-11-13) resolved its duplicates and conflicts country by country, leaving **28,414 cities**, landed with Story 1.24 (it was 28,536 under D-806: 515 Z1, 612 Z2, 5,434 Z3, 9,285 Z4, 12,690 Z5 on D-9's own-population bands). A UN city's population is the UN's 2025 figure (for a fragmented US
city, the residents within its legal limits if larger); a town's is GeoNames'. ⭐ **How zones are allotted is ruled by D-809 (founder, 2026-11-13) and landed with Story 1.24:** the zone comes from the region population on the ladder above, and the amount is then adjusted by country (D-843, replacing D-809's 9 % country cap); the lean file's `population` column is that region population. Population is read from named snapshots **once, at genesis**, for both
roster admission and zone assignment; there is no live population oracle and no re-tiering
as a city's population changes afterward, and no correction of a wrong classification (D-16). Full numbers, the attack-surface reasoning this
rests on, and what remains open (why these five amounts, `X`'s resizing, data-quality skew
by zone): an internal planning record (not published).

✅ **The roster is committed and hashed, the same pattern as the `k` table (§4.3): D-806 (after D-19,
Story 1.17; the lean file of D-807).** `Resources/city-zone-roster.csv` holds only what the chain needs:
`city_index,city_uid,name,country_iso2,latitude,longitude,population,zone,agc_per_year` (`city_index` is the row
position and the consensus id; `city_uid` is a town's geonameid, or 10¹⁰ + a UN city's code, ascending) — sha256
`2e68c4d92a180771ba1e966f20e78688bf5b3e135184b0c2d5143fd34bf1b698` (Story 1.26, D-843; `977b2e9a…` under Story 1.24, `bbe5d4e4…` before it). It is projected by `Resources/build_roster.py`
from the social layer's `roster-2026-11/city-roster.csv` (pinned by its sha256; its own inputs pinned in
`roster-2026-11/build/INPUTS.sha256`), which lives OUTSIDE this repository with every other city fact the chain does
not need (boundaries, merged places, the 30 km bands, the review, continents): D-807; it has its own private repository and never comes into this one.
`python3 Resources/build_roster.py --verify` checks the committed file on its own (header, row rules, totals,
canonical bytes, pin) and, where the source is present, re-projects it byte for byte; `reference/phase1-math/tests/roster.rs` checks row
count, recomputes every zone, the country adjustment and ceiling and every `agc_per_year` from the file (D-809, D-843), the zone counts and the total, the `city_uid` rule, that a population on a band floor is in the higher zone (D-16),
and the committed hash. ⛔ The snapshots are never re-downloaded — GeoNames moves, genesis does
not, and a roster rebuilt from updated data is a different chain.

> ⚠️ *Superseded, kept for the arithmetic in §5.2–§5.4 below, which still applies per-zone:*
> 10,512 AGC per city per year, identical for every roster city, was **876 AGC per city per
> month** exactly. `[INHERITED — archive/eras/monero/Earth-as-a-mechanism.md §0A]` Its justification
> never carried over either — it was derived from Monero's tail emission, which AGC no
> longer has. ✅ **Q-C8 closed by D-13:** the five zone amounts are final as set (`economy.md` §5).

### 5.2 A city has two counters, not a balance

`[INHERITED — R-6]` **Both only ever go up; the balance is derived.**

```
admission_epoch[city] : u32    // WRITE-ONCE, part of the roster record
zone[city]             : u8     // WRITE-ONCE, part of the roster record — D-9
demurrage_in[city]    : u128   // Mechanism 2 adds to it
outflow[city]         : u128   // Mechanism 3 adds to it
encumbered_total[city]    : u128   // D-44: Mechanism 3 adds the award total, on claim
disencumbered_total[city] : u128   // D-44: adds on each release, and on expiry of the remainder

deposit_in(city)      = floor((epoch_now - admission_epoch[city]) * agc_per_year[city] / 12)   // D-809: the city's OWN frozen genesis rate, never ANNUAL_DEPOSIT[zone]; D-208: the genesis schedule, no end; a Foundation decision replaces a term's rate, never the past: the node computes `entitlement(genesis_rate, schedule, ...)` (Story 10.3, `[CANDIDATE]`; rate entries, additions (10.4) and removals (10.5), which stop a removed city's accrual at its removal epoch), which equals `deposit_in` exactly where no decision is stored
inflow(city)          = entitlement(city) + demurrage_in[city]   // Story 10.3: = deposit_in(city) with no decision; the cap is 10 % of this term-aware `available`
encumbered_live(city) = encumbered_total[city] - disencumbered_total[city]
available(city)       = inflow(city) - outflow[city] - encumbered_live(city)
```

⭐ **Story 10.5 (D-211, D-215 item 3, `[CANDIDATE]`): a city can be REMOVED, at the Foundation's discretion, with a public reason.** A term decision may name a city for removal (`mechanisms.md` §3 item 8). The chain enforces only arithmetic: **timing** (sealed in the last two years of a term and by the notice cutoff), **zero encumbrance at the boundary** (an award unsettled and unexpired at the boundary; one that has expired but is not pruned counts as zero, D-215 (ii)) and **a present reason**, recorded on chain. A removal that is not applicable is SKIPPED and the rest of the decision applies. From the seal, the named city registers no new award, so it can reach zero encumbrance in time (a replacement seal lifts that). The removal is **a permanent flag on the city's row** (`removed_epoch`, written by the last block of the epoch before the boundary, rewound with the row; a removed city's row carries 4 more bytes and every other row is byte-for-byte what it was): from the boundary no claim, sync, release or cancellation is accepted on it, **a spend naming it is refused by name** (`CityRemoved`; nothing is lost, the wallet re-chooses), it accrues nothing more, and its counters stay readable. Its seat in Mechanism 4's walk is kept and its share is credited to its own inert counter and never minted. ⛔ **No coins are burned:** a city holds no coins (D-13), so what is abandoned is the entitlement not yet minted and the right to mint the demurrage routed to it later; the demurrage was charged at holders' spends. ⚠️ **This deliberately amends D-45's "a dormant city is frozen, never confiscated" and answers Q-C18, and it gives the Foundation's director discretion over any city's future income at each term's end.** ⛔ **The chain does not check that a removal's reason is true: legitimacy is not enforced, publicity is the control.**

⭐ **Story 10.7 (D-208, `[CANDIDATE]`): the term decision is LIVE across the first boundary on ten processes (LocalNet, a 10-block epoch by configuration, so the boundary is height 3,000).** What the run showed, and what it did not (`private-testnet.md` §5.10, `testnet/results/story-10-7/`): a seal and its chunk offered to a node that does not mine reach the miner by relay and land; a replacement seal before the cutoff un-names a city and its three chunks land two a block (`TERM_CHUNKS_PER_BLOCK`); a decision one base unit over `CITY_ACCRUAL_CEILING`, a removal sealed before the removal window, a replayed older revision and a seal after the cutoff are each refused by all ten lanes in the same words and change nothing; a node killed and restarted mid-term reads the same complete decision from disk; a partition forked just before the boundary, with both halves crossing it, heals to one tip and one schedule; and after the boundary every sampled city's entitlement on all ten nodes (`available - demurrage_in`, no award on those cities) equals `phase1_math::entitlement` through the `term_schedule` bin (a removed city frozen at its removal epoch, the added city accruing, every other city on the genesis schedule). A second network with NO decision crossed the same boundary on the genesis schedule. ⚠️ **Loopback proves agreement, not propagation; nothing here is certified (I-9).** **Still NOT live:** a real signer (the decision is signed by the LocalNet key; m-of-n meets no live block), a payment naming an ADDED city (the wallet's `send` refuses an id past the genesis roster: `CityNotYetAdmitted` is unit-tested only), and the SKIP of an encumbered removal (the new-award freeze and the 6-epoch award expiry window mean a city named for removal cannot be encumbered at the boundary, so only a unit test reaches that path).

`[DECIDED — D-44]` **The last two are the Work-In-Progress encumbrance**, which closes Q-C11: an
award's total is set aside when the worker claims it, so a city cannot spend money out from under
work already begun. ⛔ **They are a monotonic pair, never one counter that decrements** — an
encumbrance that goes down on expiry would reintroduce exactly the underflow class this section
eliminates. Cost: **0.91 MB → 1.82 MB** of state across 28,414 cities `[DERIVED]` (1.83 MB on D-806's 28,536).

`ANNUAL_DEPOSIT` is a 5-entry, genesis-frozen table of **annual** amounts in base units (one per
zone, from §5.1), replacing the single `DEPOSIT_PER_CITY_PER_EPOCH` constant. `[DECIDED — D-14]`
**The entitlement is worked out from the yearly figure and rounded down once**, never accumulated
from a rounded monthly rate: four of the five amounts do not divide by 12 even at 9 decimals
(40,000 ÷ 12 = 3,333.333333333… AGC). It is exact at every whole year, and within a year it is
below the true value by less than one base unit, which never accumulates. `zone[city]` is written once,
at the same genesis moment as `admission_epoch[city]`, from the same population snapshot.
`[DECIDED — D-9]` ⭐ **Since D-809 (Story 1.24) the rate a city accrues at is its own `agc_per_year` from the roster**
(the zone amount after the country adjustment of D-843, whole AGC); `ANNUAL_DEPOSIT` is the ladder the roster was built from, and
⛔ the chain never reads `ANNUAL_DEPOSIT[zone]` for a city's accrual.

### 5.2z ⛔ Every table in consensus state is written in the block's one atomic batch

`[DECIDED 2026-10-04]` **A block applies through a single write transaction across *every* table in
consensus state — the note tree, the root window, the nullifier set, the width windows, the city
counters, the WIPF pair, the city keys, the award store, and anything added later.** Applying a block
or rolling one back **changes all of them or none.**

⛔ **A table that commits its own writes is a consensus split waiting for a crash.** Two tables at
different heights disagree the moment anything reads them, and nothing about it is visible in a test
that does not inject a fault. The rule and the environment-level batch come from **Story 2.6b**.

📐 **This is stated here, once, because it binds every story that adds state — not only the one that
invented it.** A new table is not finished when it works; it is finished when it is inside the batch
and a fault-injection test proves it.

⭐ **Story 6.4 (D-224): eviction is part of the batch too.** On a node that prunes (`prune_proofs`: ON in the home-node preset, Story 16.27; off in the miner preset and in a node with no setting, which keeps every block), the undo journals of the
heights strictly below `RootWindow::rewind_floor()` (the tip minus 1,440 once the chain is longer than the root retention) are dropped **in the same
atomic batch** that evicts the root window's own rows: the note tree's per-block journal, the nullifier set's by-height record and the city counters'
journal. The line is that one definition (`AgcChainState::rewind_floor`) and there is no second constant; a cursor (`META_JOURNALS_EVICTED`, in the
chain index, bumped in the same batch) says how far it has got, so a crash leaves one floor and not two. A rewind refuses a target below the floor
before it reads a journal, and reads only the journals of `(target, tip]`, all above it. The kept-block files are not consensus state and are pruned
by the host after each commit (Story 6.4; `design.md` §9)

### 5.2a The monthly commitment cap

`[DECIDED 2026-10-04 — the founder]` **In any epoch, a city may move at most 10% of its available funds
from its treasury into the Work-In-Progress Fund. There is no floor (D-209, the founder).**

```
cap(city, epoch) = available(city) * 10 / 100   // D-209: plain, no floor, at every epoch
```

(D-209 withdraws the floor of D-45, D-204, D-205 and D-208: `phase1_math::Treasury::cap_for(available, epoch)` is `available × 10 / 100`. A young city's first-month cap is therefore small, and a plain cap is a maximum task size.)

measured at the epoch boundary and frozen for that epoch, so two claims in one block cannot
disagree about the base. The cap governs the **claim** (treasury → WIPF), **not** the release:
money already committed pays out on its checkpoints without further limit.

✅ `[DECIDED 2026-10-05 — the founder, D-51]` **The boundary measurement is STORED, not recomputed.** Each
city carries three fields in consensus state — `cap_epoch`, `epoch_cap` and `claimed_in_epoch` —
written by an explicit `open_epoch` at the boundary, which must be called once per epoch with a
strictly increasing epoch; a claim into an epoch that was never opened is rejected. The fields are
**assigned, never decremented**, so §5.2's no-decrement rule is untouched. **Cost: 40 B a city,
1.14 MB across the roster** (§5.2's counters go 1.83 MB → **2.97 MB**) `[DERIVED]`.

⛔ **Recomputation was considered and rejected on the evidence.** `available` moves *mid-epoch* from
four independent causes — demurrage credits, releases, expiries and cancellations — so a node partway
through an epoch can recover the boundary value only from state as of the boundary height. That is a
snapshot by another name, or an archival requirement for every node, and strictly more expensive than
1.14 MB. ⭐ **I-10 holds either way: this state grows with the genesis-frozen roster of 28,414, never
with usage, so no miner, spammer or founder can inflate it.**

**Why there is no floor (D-209).** `10% of available` equals one month's income only at month 10, so a
young city's cap is below its monthly income until then (a Z5 city's first-epoch cap is 33.33 AGC, a Z1
city's 500 AGC). D-45 floored it at a twelfth of the zone deposit; D-204, D-205 and D-208 refined the
floor; the founder withdrew all of it for simplicity: ***"10% cap is the final rule. Apply it everywhere."***
No new constant, and no second definition of the rule anywhere: the node stores `epoch_cap` from `cap_for`.

`[Story 11.1]` **No format change and no migration.** `epoch_cap` is one of the seven 16-byte fields of the stored city row
(`city_counters.rs`, `CityState::encode`), so it is part of the persisted consensus city state (the atomic batch of each block, and the snapshot a rewind restores); D-209 changes the value written, not the field. No
genesis exists, so there is nothing to migrate. The node proves it with a differential test against `Treasury::cap_for` and a static
guard that fails the build if a floor returns (`city_counters/tests.rs`).

**What it is for.** It bounds what the holder of a city's signing key can take per epoch: at most a tenth
of what the treasury holds, so the take is a geometric decay that never empties it. This also closes
E-2's drain (a floor larger than 10 % of a small balance emptied a treasury linearly): with no floor
there is nothing to drain faster than 10 % an epoch. `[DECIDED D-209; Epic 11 proves it on the node]`

⚠️ **The accepted cost: the cap is a maximum task size**, because an award encumbers in full at
claim. `[DERIVED]` A city with 27,000 available may start a task of at most 2,700; on deposits
alone a Z3 city reaches a 6,000 AGC task at month 36, Z4 at month 90, Z5 at month 180. **For a
civic treasury this is the intended limit, not a defect** — a city that has received 27,000 in its
life should not commit 6,000 to one job. ⬜ *A refinement that lets unused allowance accumulate was
considered and rejected: it raises the biggest task and the biggest single theft by the same
factor.*

✅ `[CONFIRMED 2026-10-04 — the founder]` **The cap applies to that one flow and no other. Releases from the
WIPF are uncapped** and must stay so: exposure is already bounded at commitment — a thief who commits
his 10% and releases it the same day still takes 10% that month — so a second cap buys nothing against
an attacker and would only strand a worker whose money is already set aside.
⛔ **That includes the FEE of a stage sync and of a stage release (D-205, Story 9.11, DW-525):** it is outside the cap and
does not move `claimed_in_epoch` (`Treasury::charge_fee_uncapped`); R-14 (`fee <= available`) still bounds it. An award's fee still
counts against the cap; a cancellation's does not (D-829, Story 17.14). **Test vectors** (`mechanisms.md` §11, T16-T18): Z5 at epoch 1, cap = 10 % of available (33.33 AGC, D-209: no floor);
a claim above 10 % of available is refused, on either side of a term boundary; a city whose awards fill the cap can still sync and release.

⛔ **A city's funds never decay. There is no demurrage on a treasury, at any rate, ever.**
`[DECIDED 2026-10-04 — the founder]` It is **structural, not an exemption**: demurrage is charged on a
note when it moves, a city holds no notes, and the coins are minted only at payout (D-13). There
is no object to charge. ⚠️ **The asymmetry is the mechanism, not a gap in it** — a holder's loss
*is* the city's gain, and a gain that evaporated would not be a gain. A city that has organised
nothing, or whose social layer has been shut down, **loses nothing while it waits**; the accepted
cost is unbounded accumulation (**Q-C18**). ⛔ The Monero-era **Air** drain
(`../archive/eras/monero/Air-as-a-mechanism.md`) is archived and contradicts this; it is not to be revived.

⛔ **A decrementing balance has an underflow bug class that monotonic counters do not.**
`outflow += amount` after checking `outflow + amount ≤ inflow` cannot go negative, because
nothing ever subtracts. And **they are the city's public accounts**: total ever received and
total ever paid, for any city, forever.

### 5.3 Mechanism 1 needs no transaction

`deposit_in` is a pure function of the epoch. **Nothing is claimed, nothing is swept, no
roster is iterated.** `[DERIVED 2026-09-17]`

### 5.4 Two traps

- ⛔ **A late-admitted city must not get a windfall.** `admission_epoch` is **write-once, in
  the roster record**. A default of zero is the natural thing to write, and it is a silent
  mint. There is no late admission after D-9: the roster and every `zone[city]` are written
  once, at genesis, from one snapshot — this trap now applies to genesis construction, not
  to an ongoing process.
- ⛔ **The formula assumes the rate never changed retroactively.** `✅ CLOSED by D-208 (Q-C9, was Q14):` a rate changes only by the Foundation's decision at a 25-year term boundary,
  from that boundary forward, within `CITY_ACCRUAL_CEILING`; nothing accrued before a boundary is recomputed (`mechanisms.md` §3).
- ⛔ **New under D-9: a permanently wrong classification has no remedy.** `zone[city]` is
  write-once forever, not just write-once-until-admission. A city whose genesis-snapshot
  population was wrong, stale, or exactly on a boundary stays in that zone for the life of
  the chain. `[OPEN — flagged by D-9, no question number assigned yet]`

### 5.5 Mint at payout, not at accrual

`[DECIDED — D-13, was Q15]` The deposit is an **entitlement**. **Consensus mints only when a
city pays out**, and only the part of the payment its demurrage inflow does not cover. Supply
therefore grows only when a city delivers value. ⚠️ **On AGC's own chain the minting rule is
consensus code**, with no program owner and no upgrade key (which is what Q3 was on Aleo).

---

## 6. Mechanism 3 — the city payout

`[DECIDED 2026-09-17]` **Carried over whole.** It is base-independent, and the full
reasoning is in [`../archive/eras/aleo/phase-1.md`](../archive/eras/aleo/phase-1.md) §6. The rules
that bind:

### 6.1 What crosses between the layers

**A CODE** (the award) and **progress checkpoints**, both **carried by the user's
wallet**, neither forgeable by it. The chain never contacts aggora.org. **No oracle, no bridge.**

⛔ **CORRECTED 2026-10-05 (D-54).** This paragraph said *"signed progress attestations"* and
*"it verifies signatures over statements the decision layer authored"*. **That is the pre-D-45
design.** Under **D-45 and D-47 shape A** the award carries **one** signature from the single key
the city's entry in the social-layer list names, and **every checkpoint after it is a link in a
pre-generated hash chain, verified with one hash and no signature at all.** The chain verifies
*one* signature per award, not one per checkpoint.

⚠️ **What the social layer owes, and it is load-bearing (D-54, Jean's assumption 1).** The social
layer **must publish a public award's winner and price no later than it releases `k₁`.** This is
the condition under which publishing a payout's amount on-chain is **confirmation of an
already-public procurement rather than disclosure** — which is what makes the amended I-7
acceptable (§10). ⛔ **If aggora.org ever anonymises the winner or omits the amount, the chain
becomes the sole discloser and this flips from a civic-treasury property into a privacy
failure**, and I-7's amendment must be re-opened. 🔴 **There is no live social-layer requirements
document:** `archive/eras/monero/Social_layer_Aggora_Requirements.md` exists only in the read-only archive,
so this obligation is recorded here, in the authority. ⭐ **Story 16.19 (2026-11-16) wrote the chain's side of the interface:**

The contract between the chain and the social layer, with the assumptions and the bound on each compromise, is [`social-layer-contract.md`](social-layer-contract.md).

### 6.1a How a worker claims: the wallet signs, and nothing is sent

`[DECIDED 2026-10-04 — D-44]` Three shapes are ⛔ **rejected, and stay rejected:**

1. ⛔ **The chain contacting the social layer** — reading a city's address and releasing money on the
   reply. Validity would stop being a function of the block's bytes, so nodes that got different
   replies would build different chains (**N-2**); it is an unbounded node cost any stranger can
   raise (**I-10, D-26**); and it would make aggora.org the payer, which is §6.2's ⛔.
2. ⛔ **Sending a private key anywhere.** Sending a secret proves you had it and ends you having it.
   ✅ **The wallet signs** a message naming the award and the stage; the chain checks that signature
   against the public key the CODE commits to. No secret moves and no reply is needed.
3. ⛔ **The platform generating the worker's key.** A key aggora.org generated is a key aggora.org
   knows. ✅ **The worker's wallet generates the work key `W`** and carries only its public half in
   the bid, bound to the task immutably at allotment; a binding is never edited, and re-allotment is
   the only repair (`../archive/eras/monero/Social_layer_Aggora_Requirements.md` §2.2, §2.4).

**The path, in full** `[REWRITTEN 2026-10-04 — D-45; the earlier text here still said "judges"]`:
the worker bids and the city selects (D-46) → **the city's single key signs the `Award`**, which
carries `C` → the wallet submits it with `k₁`; the chain checks the one signature, checks
`H(TAG_AWARD_COMMIT, code, k₁) = C` (⛔ **superseded by D-132: `C` commits to `K₁`, the public key of `k₁`, and the first
sync carries `K₁`, the payee and a `k₁` signature over them, never `k₁`; `mechanisms.md` §5 items 1, 1a, Story 9.7**) (⚠️ **tagged Poseidon2, absorbing `code`, since D-59/D-60**), **binds that
wallet as the payee**, and **encumbers** the total (§5.2, under §5.2a's
monthly cap) → at each checkpoint the social layer releases the next link `kᵢ`, which the wallet
fetches **over any transport** and submits; **the chain checks
`H(TAG_PROGRESS_LINK, code, ctx, G_hi, G_lo, kᵢ) = kᵢ₋₁ (Story 17.12, D-829; `mechanisms.md` §5 item 2)` (⚠️ **tagged Poseidon2 since D-59/D-60**) — one hash, no
signature, no lookup** — and pays that tranche out of the WIPF. ⚠️ **The claim is what secures the money**, so a wallet must present the sync as the step that
protects the worker, never as a formality (D-44 item 5c).

### 6.2 ⛔ SUPERSEDED BY D-45 — there are no judges

`[2026-10-04]` **the founder's design has no judge registry, no quorum and no `m`-of-`n`.** A task's award
carries **one signature, from the single key the city's entry in the social-layer list names**, and
each checkpoint afterwards is a link in a hash chain that verifies with no signature at all
([`Proposed_ultimate_solution.md`](decisions/payout-design-statement.md), D-45). **§6.2 and §6.3 below are
kept as the dated record of the superseded design.** ⚠️ The ⛔ they state still binds — *whoever signs
can pay themselves from that treasury* — which is why D-45 item 4 sets one key per city and D-45
item 6 caps what any key can move in a month.

### 6.2 ~~Who signs: the judges, not aggora.org~~ (superseded)

`[INHERITED — G5 RESOLVED 2026-08-10: "the verifiers sign, not the platform"]` The award and
each attestation carry **`m` signatures from `m` distinct keys** in the city's on-chain judge
registry. ⛔ **If only aggora.org signs, aggora.org can pay itself from any treasury.**
✅ **On AGC's own chain, signature checks are native consensus code**, so Aleo's Q9 does not
arise.

### 6.3 ~~The judge registry is on-chain~~ (superseded by D-45)

`[RECOMMENDED]` `judges[city] → {pubkeys, m}` lives in consensus state. **If aggora.org is
seized, existing judges can still sign and treasuries never freeze.** ~~`[OPEN — Q-C10, was
Q10]` How a city's judge set is changed is **the largest operational risk in Phase 1.**~~
⛔ **Q-C10 DOES NOT ARISE — D-45: there are no judges.** The successor concern is key custody, decided:
**28,414 distinct keys**, hardware-token custody for the MVP, and re-pointing as the recovery path: ⭐ **ruled and built (D-812, D-814, Story 16.24)** as a city RE-KEY that two different keys sign (the Foundation's signer and the founder checkpoint key), effective three epochs after its seal, with a freeze from the block after the seal and a void of the old key's open awards at the switch (`docs/mechanisms.md` §5 item 11). `[CANDIDATE]`; custody and the watcher are Stories 16.8, 16.19 and 16.20.

### 6.4 The two objects

The **Award** is signed over a digest of **every** field. ⛔ Leave out one and something is
exposed: omit `total` and an award can be inflated; omit `city` and it can be redirected; omit `C`
and any chain pays it; omit `code` and a link is not bound to its own award.

⛔ **CORRECTED 2026-10-05 (D-54).** This read *"each is signed"*, and the warning *"omit `code`
and one award's attestation releases another's"* was written for the **signed** attestation of the
superseded design. **Under D-45/D-47 the progress step carries no signature**, so that warning
does not carry over — and **nothing currently binds a link value to its award.** Today the
separation rests entirely on the social layer never reusing a secret across awards.

✅ **H-1 gap — CLOSED by D-59 (2026-10-08). Kept for the reasoning.** §6.1a and this
section specify the key chain as a **bare, untagged hash** — `C = H(k₁)` and `H(kᵢ) = kᵢ₋₁`. That
is **two roles sharing one function**: a value is simultaneously a valid award commitment and a
valid chain link. H-1 exists precisely so nobody has to find the exploit first. Required:

- **`TAG_AWARD_COMMIT`** and **`TAG_PROGRESS_LINK`** — new ASCII domain tags. ✅ **No collision**
  with the five frozen in `circuits/payment/src/tags.nr` (`TAG_PK`, `TAG_NOTE`, `TAG_NODE`,
  `TAG_NULLIFIER`, `TAG_CIPHERTEXT`), and ✅ **no circuit change and no verifying-key re-freeze**,
  because the payout path is native consensus code and not the payment circuit.
- ⭐ **The link tag must absorb `code`:** `kᵢ₋₁ = H(TAG_PROGRESS_LINK, code, ctx, G_hi, G_lo, kᵢ)`. This makes a link
  useless outside its own award **by construction**, restoring what the old signed-attestation
  warning used to provide. No circularity: `code` is an independent field of the Award, so it is
  known at pre-generation time under D-47.

✅ **CLOSED 2026-10-08 (D-59), and `code` is a signed field only.** The two tags are adopted with
the shipped convention — **`AGC/v1/award-commit`** and **`AGC/v1/progress-link`**. ⛔ **The hash is
POSEIDON2 (D-52 item 5, corrected into D-59 by D-60)**, through the node's **one** `Poseidon2` handle,
with both tags registered in `chain_storage/poseidon2.rs` beside the five — **one registry, not one
format**. ✅ The separate `AGC/v1/award` **signature digest** stays SHA-256 over `canonical_bytes`
(a different role; **DW-153 CLOSED by D-61 §6** — Ed25519 is SHA-512 internally, so SHA-2 cannot leave that
signature's trust base; moving it to Poseidon2 would make **signature checking depend on the `bb` pipe**; and
Poseidon2 over a variable-length byte string needs a packing convention that does not exist). ⭐ **And the commitment absorbs `code` too, not
only the links**, which is what makes the duplicate-`code` question disappear:

```
C      = H(TAG_AWARD_COMMIT,  code, K₁_hi, K₁_lo, expiry_epoch, city)   // the commitment role; K₁ is the public key of k₁
kᵢ₋₁   = H(TAG_PROGRESS_LINK, code, ctx, G_hi, G_lo, kᵢ)      // the link role
```

⛔ **`code` and every `kᵢ` are BN254 FIELD ELEMENTS — the social layer samples them strictly below the
modulus** (D-61 §5, 2026-10-08). The pinned `bb` **refuses** a 32-byte value at or above `r` (measured, not
assumed: D-61 §1), and that refusal **breaks the hasher's pipe**, so `Poseidon2::sponge` guards every input with
`is_canonical_field` before writing it. ⛔ **Consensus gains no rejection from this**: a non-canonical `kᵢ` simply
cannot hash, so it cannot verify, and *"a link that does not verify pays nothing"* was already the rule; a
non-canonical `code` is city-signed and leaves that award **structurally unclaimable**. 🔴 **CORRECTED 2026-10-08 by
D-62 §0** — this read *"nothing encumbers before the first sync, and D-13 mints at payout, so nothing is stranded"*,
**and that was false**: `AwardStore::register` calls `cities.claim`, so **the total is encumbered at REGISTRATION**
and a non-canonical `code` therefore **freezes it until `expiry`** releases the remainder. Self-inflicted (only the
city's own key can sign it), bounded by that city's §5.2a 10% monthly cap, and temporary rather than permanent — but
it makes the sampling rule below **load-bearing, not hygiene**. ⭐ **Consensus does not get a rule; the thing
that chooses the numbers gets a constraint** — 254 bits, not 256. ⚠️ **Do not "harden" this into a registration
rejection:** a value that cannot be hashed cannot match a commitment, and a commitment that cannot be matched is
already refused.

⛔ **No duplicate-`code` rejection exists, and adding one is refused** (D-59 §2): the chain is
deterministic downward from any link, so two awards sharing a link share `k₁`, hence share `C` —
and **a duplicate `C` is already rejected** (§6.1a; `awards.rs:311`). ⭐ **A shared link implies a
shared head, and a shared head is already refused.** An unreachable consensus rejection is a
liability, not a guard. ⚠️ **This holds only because `code` is in the head; remove it there and the
separation falls back on the social layer's seed discipline.**

```
Award    { code, city, total, schedule, C, expiry }   + one signature from city_key[city]
Progress { bps, epoch } + the released link kᵢ        // addressed by C; the encoding is Story 5.3's
```

⛔ **`recipient` is DELETED (D-45):** the payee binds at the first sync, to the wallet that
presents `k₁`, so the social layer never holds a destination key (**I-3 / N-1**).
📐 **`schedule` is per-award DATA, not a constant.** `[2500, 5000, 7500, 10000]` and
§2.5's `[3333, 6666, 10000]` are **examples of one field**; the constants are `MAX_CHECKPOINTS`
and D-52's two rules (strictly increasing, ends at `10000`). ⚠️ **Read either list as normative and
you build a four-tranche-only chain.**
⛔ **`C` is the award's identity and the store key.** `code` is **not** an identity (D-59 §4):
§6.4's old `Progress { code, … }` was pre-D-45 text, carried in the same block as `recipient`.

### 6.5 Progress ratchets, and `due` is computed from the total

```
on Progress(code, bps):
    require bps > progress[code]                  // ⛔ strictly greater: the replay guard
    due = total * bps / 10000 - released[code]    // self-correcting, no dust at 100%
    require due <= encumbered(code) - released[code]   // R-14, D-45: out of this award's own WIPF share
    outflow[city] += due
    disencumbered_total[city] += due              // §5.2's pair moves with the payout
    released[code] += due ; progress[code] = bps
```

⚠️ `[CORRECTED 2026-10-05 — D-51]` **The third line used to read `outflow[city] + due <= inflow(city)`,
which is the pre-D-45 rule.** Since D-45 a release is paid out of the Work-In-Progress Fund: the award's
total was already checked against `available` and set aside **at claim**, under §5.2a's cap. Testing a
release against `inflow` again both double-counts the guard and omits the pair's second half, which is
what makes the encumbrance monotonic. **R-14 still holds, and more tightly** — an award can never release
more than it encumbered. ✅ This is what `release_tranche` in `reference/phase1-math` already does
(`advance` → `disencumber` → `outflow`); the doc, not the model, was stale.

`[VERIFIED — reference/phase1-math: four tranches pay exactly the total; a replay pays
nothing; progress cannot walk back]`

### 6.5a Cancellation releases the encumbrance

`[DECIDED 2026-10-04 — D-46]` **The city's key signs a cancellation for a code; the chain releases
that award's remaining encumbrance** and the task returns to the social layer's pool.

```
on Cancel(code)  signed by the key at pointer[city]:
    disencumbered_total[city] += encumbered(code) - released[code]
```

**Why it is needed:** D-45's WIPF encumbers an award's total on chain, so **an abandoned task would
otherwise sterilise its money for the full six months**. ✅ **It grants no new power** — the social
layer can already strand a worker by withholding the next chain link — so it is bounded by exactly
the trust already extended. ⛔ **The ratchet still stands and there is still no clawback:** tranches
already paid are gone, and `progress` never walks back.

### 6.6 Still open, and carried over unchanged

~~**Q-C11** encumber at approval~~ ✅ **CLOSED by D-45: encumber at claim**, as the monotonic
pair in §5.2, under §5.2a's monthly cap ·
~~**Q-C12** downward revision and cancellation~~ ✅ **ANSWERED by D-46: the ratchet stands, there is
no clawback, and cancellation is on-chain** (§6.5a) ·
~~**Q-C13** bearer CODE or named recipient~~ ✅ **ANSWERED by D-132 (founder, 2026-10-19, option B): bearer until
claimed, then bound, and the claim is signed by `k₁`** (`mechanisms.md` §5 items 1, 1a; Story 9.7). The record that follows is
kept as it stood: ⚠️ **OPEN, `P5`, the founder's** (corrected by D-127; `open-questions.md`
Q-C13, D-123 §4, D-124 §3.3). D-45 **built** the bearer form, bearer until claimed and then bound: the award
carries no `recipient`, and the wallet presenting `k₁` at the first sync becomes the payee, which keeps I-3/N-1.
The code implements that form as `[CANDIDATE]`. **The question itself is not closed.** The founder decides it in a
supervised sitting before Story 2.20, with **DW-157** (under bearer, a waiting first sync exposes `k₁` and the
payee is under no hash or signature) on its agenda (D-127 §4) ·
~~**Q-C14** standing panel or judges drawn per case~~ ⛔ **DOES NOT ARISE — D-45, there are no
judges**; a draw was G14's only consumer here ·
~~**Q-C34** what stops a worthless bid~~ ✅ **CLOSED by D-46: the social layer's, not consensus'** ·
**Q-C33** the encumbrance is a second public quantity against I-7 (new, D-45 item 6; **to Jean with
Q-C15**) · ⛔ **no clawback**: a reversal power would be a seizure power.

---

## 6a. Mechanism 4 — the Foundation

> ⭐ **NORMATIVE: [`mechanisms.md`](mechanisms.md) §6.** This section is the narrative; ⛔ **the rules and every
> constant live there**, and where the two differ **that document is correct.**

`[DECIDED 2026-10-08 — D-66 (all sections), D-67, D-69, D-70. The founder is the design owner.]`
✅ **F1–F14 are now ALL closed** — F13 settled by **D-74** (300 cities a month, cutting the longest wait from 28.4 to 9.47 years on the 34,100-city roster; 7.93 years on D-806's 28,536; 7.89 years on D-808's 28,414).

⛔ **The Foundation is NOT a city and NOT a treasury. It is a different entity with a different function** (D-66 §18).
**Its function:** to **propagate the work of AGC and pay the people who propagate it**, and in future to **convene a
UN-like council**. **For the lean MVP the founder is its director.**

### 6a.1 What it is

| | rule |
|---|---|
| **form** | a **named public account holding coins** — a **plaintext** balance, ⛔ **not a note commitment** |
| **authority** | a **threshold signer set**, at **1-of-1** holding the founder's key. ⭐ **Shaped so m-of-n later is a configuration change, not a hard fork** — ⚠️ deliberately unlike a **city**, which D-45 fixes at exactly one key |
| **mint** | ⛔ **+3,000,000 AGC whenever `epoch % 12 == 0`, starting at genesis.** A pure block count, ⛔ **no calendar, no pro-rata, no first-year special case** (D-70) |
| **decay** | the **ordinary 995/1000 per epoch**, flooring at every step — ⛔ **the same rate as every other holder** (D-69; the founder: *"thumb rule for everyone, even the foundation"*). It settles **every** epoch, so **n is always 1** and ⛔ **`k_table.bin` is read, never regenerated** |
| **spill** | that decay split **equally** across **300 cities** (D-74; ⛔ **was 100 — the founder chose the knob**), at permutation positions ⛔ **`(epoch × 300 + i) mod 28,414` for `i` in `0..299` — a CIRCULAR walk.** Each gets `floor(owed / 300)`; the **remainder (0–299 base units) stays with the Foundation** and keeps decaying — ⛔ **no rule may create value that rounding did not take** |
| **selection** | a **permutation of all 28,414 cities frozen before genesis**, hash-pinned like `k_table.bin` and the roster, and ⛔ **derived from a domain-separated hash of the roster file so that nobody chooses the shuffle.** ⛔ **No randomness: a block hash is miner-grindable.** Every city is selected **exactly once per LAP of 94.71 epochs (7.89 years)**, and ⭐ **because `gcd(28,414, 300) = 2` the walk returns to position 0 after exactly 14,207 epochs = 150 complete laps** (`reference/phase1-math/tests/permutation.rs`). ⛔ **28,414 is NOT divisible by 300** (94.71), which is why the walk is **circular**: a non-circular walk would end a cycle with a short group of 214 cities, ⛔ **and that month would pay 214 cities MORE each, breaking the equal-amount rule (F4).** ⭐ The circular form reduces to the simple one whenever the count divides 28,414 |
| **paying a person** | the public balance **decrements** and a **note is created** for the recipient — ⭐ **Mechanism 3's payout path reused** (the pattern: a side input staged in the block's one batch, and the coinbase's note derivation from the public amount; since Story 2.19 Mechanism 3's release creates its spendable note by the same path). ⛔ **No minting here:** a payment moves value and total supply is unchanged, ⚠️ **unlike a city's payout, which mints** (D-13). **Story 8.5:** the authorisation, the mandatory bounded purpose (⛔ naming the work, never a person: I-2), the sequence number, the weight and fee rules, the derived note, the boundary ordering and the undo are defined in `mechanisms.md` §6.6 and are not restated here. **Alignment:** the note tree's leaf count is `1 (the network's first leaf, Story 16.38) + matured coinbases + 2 × nullifiers − 2 × two-input payments + Foundation payments made + releases made` (`check_aligned`). ✅ The production route is the block's fourth list (Story 8.7d, D-206, below and §2.6): the old "no production route until payments are in the block body" is superseded. |
| **issuance** | ⛔ **a THIRD stream beside the block reward and Mechanism 1.** It **never enters `already_generated_coins`**, so the block-reward curve is untouched and ⭐ **R-23 holds: miners keep 100% of what they mine** (D-69). ⭐ **Story 8.6:** total issuance = block emission + city mints + **N × 3,000,000 after N years** (the 3,000,000 is defined in `mechanisms.md` §2; D-70), of which the node reports the Foundation's term exactly through an accessor (`AgcChainState::foundation_cumulative_issuance`; ⚠️ not yet an RPC or metric, and the other two streams are not summed by any node path), and it ⚠️ **exceeds `MONEY_SUPPLY` BY DESIGN** (that constant bounds the block-reward curve only); the Foundation's contribution is a **rate**, 3M a year forever (`economy.md` §7-§8). ⚠️ `archive/eras/monero`'s **R-21** (*"two mechanisms create supply"*) therefore reads unamended in the archive, forever |
| **the carrier** | ✅ **Story 8.7d (D-206): the FOURTH body list** (§2.6). A payment is `seq, amount, pk, tag_field, purpose, fee` and the signer set's signatures; **at most 1 a block (2 before Story 17.16), each at least 1 AGC, applied LAST** (after the boundary, awards, stage actions and cancellations). In a node's pool it is **kind 5 of `submit_agc_item`**, in its own quota (`LANE_MAX_FOUNDATION`), its `seq` checked at admission, dropped (not held) when a reorg moves `paid`; a template takes ordinary payments first and the Foundation's last, so **a Foundation payment never delays or evicts an ordinary one**. ⛔ **No monthly or yearly cap** (the founder: the director must not be rationed). |
| **the LocalNet signer** | ✅ **Story 8.7d:** the ten-node legs need a key somebody holds. Under the Cargo feature **`localnet-foundation-signer`** (off in every release profile) the genesis signer is a **1-of-1 key whose seed is PUBLISHED and worthless** (`chain_storage/foundation/localnet_signer.rs`), **honoured on LocalNet alone**: on any other network the node refuses to start **before an identity is made or a database opens** (the `failpoints` feature, D-115, is the precedent). A default-features build cannot resolve the seed (`foundation_localnet_seed_is_unreachable_in_a_default_features_build`), CI greps the default release binary for its bytes (`testnet/scripts/check_no_localnet_seed.sh`), and the ten-node legs build with the feature, print that it was on, and start a `--network testnet` node with it to see the refusal (`agc_live.py foundation-signer`, DW-529). ⚠️ **m-of-n is proved by a unit test only** (three keys, threshold two): **no block runs it live, so the first time an m-of-n set meets a real block is MainNet** (Jean's soft dissent, kept). The founder's real key is an operations task before genesis. |
| **node cost** | **O(301) per epoch, fixed forever.** ✅ **I-10 holds: nobody can make 301 grow** |

### 6a.2 Why it cannot accumulate, and where the money ends up

⭐ **The decay bounds it.** Mint 3M a year, bleed 0.5% a month, and the balance **converges to ~51,389,932 AGC**,
after which ⭐ **the entire 3,000,000 a year passes through to the cities and the Foundation retains nothing.** It is a
**pass-through with a ~17-year buffer, not a treasury.** ⚠️ **Year one spills only ~175,132 AGC**, which across 300 cities is **50.0 AGC in month 1** and **~48.6 AGC on
average** in year one; at steady state a selected city receives **~856.5 AGC** in its month. ⛔ **Every per-city figure
in any AGC document states its YEAR** (D-73) — the balance ramps from 3M to ~51.4M over ~17 years, so an unqualified
per-city number misleads by default.

⚠️ **This is the exact inverse of Q-C18**, where a city treasury may accumulate without limit and the founder accepted it —
and the reason is structural: ⭐ **the Foundation holds COINS and a city holds COUNTERS.**

### 6a.3 ⛔ What this changes, and what it does not

- ✅ **D-45 is untouched and still STRUCTURAL: coins decay, counters never do.** Nothing here makes a city's funds
  decay; the Foundation differs from a holder **only in that its balance is public.**
- ⛔ **§4.4's rule stands with ONE named, bounded exception.** *"Decay is settled when a note moves, never by a
  background sweep. Nothing ever walks the set of notes or the set of treasuries"* — ⭐ **301 writes is not a set
  walk**, and the exception is written down as an exception rather than assumed.
- ⛔ **The 10% monthly commitment cap (§5.2a) does NOT apply.** That is a **city** rule, and porting it here is the
  named error. ⭐ **A city's single key is made safe by a CAP; the Foundation's single key is made safe by BEING
  WATCHED.**
- ⛔ **The Foundation is not on the roster** (28,414 stays 28,414), has **no zone**, receives **no Mechanism 1
  deposit**, and ⛔ **can never appear in its own permutation.**
- ⛔ **I-2: the payment's stated purpose describes THE WORK, NEVER THE PERSON.** A public, mandatory,
  director-written field naming a person would put **a name in consensus state forever** — an identity layer by the
  back door. ⚠️ **Consensus cannot enforce prose, so this is a documented obligation on the director.**
- ✅ **F13 / Q-C35 SETTLED by D-74:** the timing spread was **28.4 years** under the ⛔ **superseded** 100-per-month count; the founder chose **300**,
  cutting the longest wait to **9.47 years** (**7.89 years** on D-808's 28,414-city roster; 7.93 on D-806's 28,536) — ⭐ **a 3× flattening, and the knob was the count, never the method.**
  ⚠️ **The ordering advantage is reduced, not eliminated:** position 1 is still paid before position 28,414, and
  ⛔ **treasuries never decay (D-45)**, so an early city holds usable funds longer. **R-24 holds on amount within an epoch** (equal sums per group, an order nobody chose, every city once per lap; cumulative totals differ by position, 7.6× after the first lap and 1.11× after 100 years on D-808's roster, as on D-806's (9× and 1.13× on the 34,100-city roster), D-205 / E-4) and the residual timing spread is **accepted on the record.**

---

## 7. What is public, and the costs accepted on the record

| per spend, public | why |
|---|---|
| **the chosen city** | consensus credits it |
| **`owed`** | consensus adds it to the counter |
| **the note's `age`** | *before Story 24.7a (2026-12-09): consensus checked `k` against the table; since the cutover the age is private and the circuit does the lookup* |
| **the fee** | miners collect it |

📐 **Dated note, 2026-12-08 (Story 24.7c, D-909; updated Story 24.7a, 2026-12-09: THE CUTOVER HAS LANDED, merge 27bd6c93, so read "running" and "before" below as the statement before it) `[CANDIDATE]`:** this table, and every row of "The privacy statement" below that says the **age is published**, describe the
statement BEFORE the cutover. The circuits that now run (the fold of `payment_v2` and `payment2_v2` into `circuits/plonk/payment`, `payment2`) keep the age private,
so since the cutover the "note's `age`" row is gone and the nullifier is computed over the note's blinding `r` as well. The note-tree
root, the epoch, the city, `owed`, the fee, the nullifier, both output commitments, both ciphertexts and view tags, the trailer flag and trailer, and a two-input spend's second
`(city, owed)` stay public. Expect **fewer links as traffic grows**; some linking remains, and no figure for it with a private age is measured on real
traffic.

📐 **Dated note, 2026-12-09 (Story 24.7b, D-848, D-901 items 3 and 4) `[CANDIDATE]`:** what a payer's WALLET FILE now adds to what is public and what is not. **Public, and new in kind:** a
**first payment is visible as one** (its 800 B handshake trailer rides on slot 0 and the flag byte says so), and so is a repeat (751 B); the 4-byte tag of a repeat is the same for
every output of one pair at one counter, so **two live copies of one wallet file link their payments** (equal tags) and a restore that reused an old counter would too. The wallet
therefore discards its pair keys after a restore from the seed (no tag is reused: D-901 item 3) and, when its scan meets a payment of its own the file did not build, after a file
copied back from a backup (`docs/wallet/wallet-ux.md`, recovery item 4, lists what that does not catch). A repeated counter never repeats a keystream, because each output's key binds its
commitment. **Not public, and unchanged:** the amounts and the age (private since Story 24.7a); **`owed` and the city stay public (K-2)**. **D-804 is reversed for payments after genesis** (basis: D-848 and D-901: the note key has an ML-KEM-512 half; the combiner has no proof in this repository, I-9) (`docs/security/crypto-assumptions.md` §3), and **AGC is not called quantum-safe (D-844).** The payee's look-back reads only blocks the scan has already read; **but a repeat found in an
earlier block makes the scan go back to that block and ask its node for the blocks from there again**, and each such restart uses one of the scan's eight, so what the node is asked depends on where
the wallet was paid, and a hostile payer can make a scan stop ("the chain kept changing") until it is run again; nothing is lost by that. This is the one place the node's request log is not a
function of the chain alone (ledger DW-2146).

⛔ **Mechanism 4 adds a second public surface (D-66 F9/B, 2026-10-08):**

| the Foundation, public | why |
|---|---|
| **its whole balance** | ⭐ **consensus cannot compute 0.5% of a balance it cannot see** — coins are note commitments, so **automatic monthly payment REQUIRES a public balance.** There is no third option |
| **every payment's amount and time** | the account is public, so its movements are |
| **every payment's stated purpose** | ⛔ **publicity is what makes a single key safe**, and publicity fails if a payment says nothing |
| **the 300 cities credited each epoch** | derived by anyone from the frozen permutation |

**Still private under Mechanism 4:** ⭐ **the people it pays.** A payment reveals **an amount and a time, never a
recipient** — the same **K-2** class of leak already accepted, and **I-7** (D-54) already holds that outflow counters
are public by necessity.

📐 **Dated note, 2026-11-28 (Story 22.6, D-836) `[CANDIDATE]`:** *"never a recipient"* is false for a payee who gave the key of their address. The
payment publishes the recipient's `pk`, and the address carries it, so anyone who was ever given the address can list
the Foundation payments made to it (and the blocks that person mined; finding L4 of
an internal security record (not published)). With a key never shown with a name the payment
names nobody by itself; its note's later spend can still be matched to it (`mechanisms.md` §6.6 item 7 and §8, their
dated notes of 2026-11-28). Story 22.12.

**What a payment hides, and what it does not (Story 17.11, 2026-12-09; replaces the earlier one-line "Private:" claim, which said more than the code gives).** A payment hides the spender, the recipient and the note amounts inside the commitments, **except** where the public `(city, owed)` of a spend, the block's epoch and the fee, a public key (a coinbase's, a Foundation payee's) or the other party to the payment gives them away. It does **not** hide the link from a note to its later spend when the note is held across an epoch boundary (weaker since Story 24.7a, which took the age out of the public tuple; weaker is not gone). A payer can always recognise the recipient's later spend and its city, and a recipient can follow the change. A coinbase note and a Foundation note have public openings and can be followed into their spend. Moving a note first only delays the link. The linkage of notes is therefore not private, and no document says it is. The sentence to quote is the one in "The privacy statement" below, with its two bold parts, and the figures there are of a model, not of traffic; none is copied here. `[CANDIDATE]`; nothing clears I-9.

✅ **K-2, accepted by the founder on 2026-09-18, recorded as a cost:**
- ⚠️ **Amended by D-234 (founder, 2026-11-06), effective with Story 14.7:** a two-input spend publishes two tuples in one transaction, which links the two ages on the public record. 📐 **Story 24.7a, 2026-12-09: since the cutover the ages are private and the two tuples are `(city, owed)`; the link between the two notes' ages is gone, the join of two pairs in one transaction stays.**
  ⭐ **The cost, stated (Story 14.7, built and measured; ⭐ LIVE on the node since Story 14.8a, the block's sixth list, D-813; `[CANDIDATE]`):** the second `(city, owed, age)` tuple (📐 *Story 24.7a, 2026-12-09: a spend publishes `(city, owed)` and no age since the cutover, so the join below is weaker, of two `owed` values and two cities and the epoch; the sentence is the cost as measured then, K-2 as it stood*) **links the two notes' ages
  in one public transaction**: an observer learns that two notes, held for those two times (each with an amount recoverable from its `owed`), were spent together, which is a
  sharper fingerprint than either tuple alone and is exactly the join a holder who has been careful to spend one note at a time avoids. The wallet therefore uses the
  two-input circuit **only when no single note can pay** (`wallet/src/plonk_pay.rs` `build_payment_plonk`), never to pad, and a payment that would take three or more notes takes
  more than one transaction (each links only its own two). The two tuples are credited to their own cities (`mechanisms.md` §4 item 3); no constant changes. Size and time, measured
  on this server: **822 B** (310 B before a 512 B proof) against the one-input 778 B; prove **8.0 s at 1 thread, 2.4 s at 4** (one-input 4.1 s at 1 thread), against the ruled
  "about 820 B and about 23 s on slow cores" (the phone figure is Story 3.6's, now measured 2026-11-15 on a Galaxy A36 with the final prover: one-input 2.5 s and 167 MB on all cores, two-input 4.8 s and 360 MB; 14.1 s and 27.8 s with the proof forced onto the four slow cores; `docs/research/phone-proving.md`, `testnet/results/story-3-6/`); the key is one circuit of 82,349 constraints in a 2^17 domain (131,075 powers of tau).
  📐 **Dated note, 2026-11-28 (Story 22.6, D-836) `[CANDIDATE]`:** a second thing is public: **a two-input payment says that no single note covered
  it**, which bounds the hidden payment from below and the change from above (DW-1022; the statement and its conditions
  are in [`note-encryption.md`](note-encryption.md), "A two-input payment says that no single note covered it"). This
  states a cost; it does not rewrite K-2.
- **The amount is recoverable:** `a ≈ owed · 2^64 / (2^64 − k(age))`. This was already
  conceded in the amount-privacy trilemma. `[INHERITED — archive/eras/monero/amount-privacy-trilemma.md]`
- **New since D-7: `age` is the true holding time.** Under monthly refresh every age read
  about one month; now a spend says *"held for 14 months."* **With the chosen city, that is
  a behavioural fingerprint.** Accepted because it is what makes the accounting exact, cheap
  and public (§4.7).

  📐 **Dated note, 2026-12-08 (Story 24.7c, D-909; updated Story 24.7a, 2026-12-09, the cutover has landed) `[CANDIDATE]`:** K-2 above is the founder's accepted text and is not rewritten. ⭐ **Its acceptance of publishing the holding time (the age) is HISTORY since the cutover: the age is private. What the founder accepted for `owed` and the city is still in force.** It states the cost of the statement BEFORE the cutover. The
  circuits that run now publish no age, so since the cutover a spend no longer says how long a note was held. It still
  publishes `owed`, which depends on the amount and that holding time (derived: with the age private, one relation in two unknowns), and the chosen city,
  and a two-input spend still joins two `(city, owed)` pairs in one transaction. Fewer links as traffic grows; some linking remains.

  📐 **K-2 AMENDED, 2026-12-11 (Story 22.30, D-837 item 6, D-923) `[CANDIDATE]`:** the room's text on the founder's delegation, marked loudly; **the founder may reverse it before Story 1.12.** The bullets above stand as he accepted them on 2026-09-18 for what remains public: `owed`, the city, the epoch and the fee, and with the fee the payment's length, which tells a first payment from a repeat one and one input from two (statement 1 of "What a fee and the free public bytes reveal", below). The age has been private since Story 24.7a, except that for a non-zero amount `owed` 0 marks an age-0 spend (`circuits/plonk/payment/spend.go::owedHolds`; DW-2273).
  - **A note's link to its later spend.** Measured (model: the profiles are assumptions written by the project; epoch 1; age published): the share of payments whose two outputs an observer matches to later spends, at 100 payments an epoch, `random` 62.2 % [60.4, 63.9] of 2845, `people` 0.0 % [0.0, 0.1] of 3000, `people` without sweeps 2.5 % [2.0, 3.2] of 3000; at 10000, `random` 36.8 % [35.1, 38.5], `people` 0.0 % [0.0, 0.1], without sweeps 2.3 % [1.8, 2.9] [source: testnet/results/story-22-24/REPORT.md:31,35,41,45] [source: testnet/results/story-22-24/REPORT.md:151,155,171,175,191,195] [source: testnet/results/story-22-24/REPORT.md:507] [source: testnet/results/story-22-24/REPORT.md:509] [source: testnet/results/story-22-24/REPORT.md:511]. A match can be wrong (`random`, 100: 26 wrong of 1769; `random`, 10000: wrong 118 of 1104; `people` without sweeps, 10000: 61 wrong of 69). At about one payment an epoch the creator of a spent output is certain for 100.0 % [99.8, 100.0] of 1980 outputs under `random` with the age published [source: testnet/results/story-22-24/REPORT.md:483], and, with the age hidden (MODELLED only, today's format), for 64.8 % [62.7, 66.9] of 1980 [source: testnet/results/story-22-24/REPORT.md:484]. Age hidden, MODELLED only: `random` at 10000, 31.5 % [29.9, 33.2] [source: testnet/results/story-22-24/REPORT.md:151,155,158,161,165,168,191,195,201,205]. The spread is of assumed behaviours, not a measure of protection; no real traffic, no better observer. Fewer links as traffic grows (here under `random` from 100 to 10000 payments an epoch, and not from one to a few: launch row), never linkage removed.
  - **Counterparty tracing (not measured).** The sender holds the opening of the note it made, so at a later spend it recognises that spend and its city; the recipient reads the payer's city and the spent note's amount and can follow the change. Story 22.24's observer does not have what a counterparty knows.
  - **The city** is public on every spend and cuts both ways (the sentence below stands). Measured (model; matched payments only, the model's change keeps the payer's city): the change picked by city, `random`, 1628 right and 0 wrong at 100 payments an epoch, 959 and 13 at 10000 [source: testnet/results/story-22-24/REPORT.md:35,55,75,401,409,417] [source: testnet/results/story-22-24/REPORT.md:155,175,195,449,457,465]. A real holder's city choice is not measured.
  - **The change label:** nothing is public about it. The wallet draws the change's slot at random and the circuit binds neither slot (`wallet/src/pair_pay.rs::choose_slot`; Stories 22.3, 24.7a), so the slot does not label the change; the change can still be guessed by city.

⚠️ **The chosen city is a linkability hint, and it cuts both ways.** A holder who always
chooses city C can be followed by that choice. *Rotating protects the holder and starves the
city they care about.* `[INHERITED — archive/eras/aleo/phase-1.md §5.2]` Recorded, not solved.

**Every city's counters are public, always.** For a civic treasury that is the point.

### The privacy statement: who learns what, and who accepted it (Story 22.29a, D-836; written 2026-12-05) `[CANDIDATE]`

Read from the code on 2026-12-05; figures added on 2026-12-07 (Story 22.29). **No figure here was measured on real people's traffic: the linkage
figures come from a model whose behaviour profiles the project wrote, the network figures from ten nodes on one machine. Nothing here is audited and
nothing clears I-9.** Each figure follows the word Measured, in bold (or stands in a row of the launch table), with the file and lines it was copied from
(`testnet/scripts/check_privacy_figures.py` checks that they are there, not that they support the sentence). `random`, `people` and `people` without
sweeps are the three behaviour profiles. In `random` a payment spends a random note of an earlier epoch (never one made in the same epoch; a few spend two) and pays a random part of it; in `people` notes are
held for assumed times, amounts are often round, coinbases are all equal and most releases are swept at once; the control is `people` with no sweep
(`bench/traffic_profiles/README.md`). An epoch is 43,200 blocks, about 30 days (`mechanisms.md` §2), so payments an epoch are roughly payments a
month; the model puts one block in an epoch. Every figure is for **today's** design (Stories 22.8, 22.12, 22.13 and 22.19 are not built). It starts from section 5 of
an internal security record (not published) ("the report"; the L numbers are its findings). Where the
report and the code differ, the code is stated and the difference is named. A citation is `file::symbol`. **"Not yet accepted"** means no decision in
[`decision-record.md`](decisions/decision-record.md) accepts that party learning that thing; it does not mean the thing is being fixed. The list is what
reading found, not a proof that nothing else is learned. Not every id is the founder's own word: D-837 and D-853 are the room's rulings on the founder's
delegation, and D-45 and D-66 are design decisions that do not word an acceptance. The parties are taken **one at a time**: two that work together (a
social layer that also runs the node a payee uses) can join what each learns, and that is not analysed (Story 22.28 measured the social layer with the
chain alone).

**The sentence.** A payment hides who pays whom and the amounts inside the commitments, **except where a public tuple, a public key or the other
party gives them away (below)**; it does not hide the link from a note to its later spend when the note is held past an epoch boundary, **and moving
it first only delays that link**; it hides nothing from the other party to the payment about that coin's next move; and it gives no cover on the
network for the node a payment came from.

The two parts in bold are not in the report's sentence. Without them it claims more than the code gives: a spend at age 1 or more publishes `owed`,
from which the spent note's amount can be recovered (K-2, above), a coinbase and a Foundation payment publish the payee's `pk`, and a sweep makes a new
note whose own later spend is linkable in the same way. Never quote the sentence without them. The paragraph "What a payment hides, and what it does not" earlier in this section says the same in short.

**How often (added 2026-12-07).** The sentence says what the design does not hide, not that a link is found every time. From a hundred to ten thousand payments an
epoch (the largest volume run), the one chain observer measured, on the first epoch's notes and payments, finds the link from a note to its later spend often under one assumed
behaviour and rarely or never under another (the chain observer's rows; later epochs differ). At about one payment an epoch the creator of a spent output is certain in all or nearly all cases under every
profile (the launch row below, which also gives the volumes in between). The spread is not a measure of protection: a better observer may find more.

#### What each party learns

📐 **Dated note, Story 24.7a, 2026-12-09 `[CANDIDATE]`:** the cutover has landed. **Every row below that says the age is published, or that a spend's `owed` and age give the amount, describes the statement before it.** Since the cutover a spend publishes the city, `owed`, the epoch and the fee, and no age. With the age private, an observer sees `owed`, the epoch and the city, not the age. `owed` fixes the amount only through the unknown age (`a ≈ owed · 2^64 / (2^64 − k(age))`, the age anywhere from 0 to `min(epoch, 7,909)`), so the amount falls in a wider width than when the age was given (derived; no figure for it is measured on real traffic). The `(owed, age)` join is weaker, not gone: for a note whose amount and creation epoch are public (a coinbase, a Foundation payment, a release) the `owed` its spend must show at a given epoch is computable, so a spend whose `owed` equals it is still a candidate; `owed` alone collides more often than `(owed, age)` did, and `owed = 0` at age 0 still gives no figure. The measured shares below ("age published") are of the old statement; the "age hidden" figures are of a model (the profiles are assumptions written by the project), not of traffic on the new statement.

| party | what it learns (read from the code) | accepted by |
|---|---|---|
| **The chain observer** (anyone with the blocks) | Per spend: the city, `owed`, the age and the fee, in clear (`wallet/src/plonk_pay.rs::build_core`). From `owed` and age 1 or more, the spent note's amount. **Measured (model: the profiles are assumptions written by the project; age hidden is MODELLED, the fix does not exist).** Share of payments of epoch 1 whose two outputs are matched to later spends, age published, then age hidden: at 100 payments an epoch under `random` 62.2 % [60.4, 63.9], then 62.2 % [60.4, 63.9], of 2845, with 26 wrong of 1769 matched in both; at 1000, 49.5 % [47.7, 51.3], then 49.9 % [48.1, 51.7], of 3000, with wrong matches going from 43 of 1486 matched to 75 of 1496; at 10000, 36.8 % [35.1, 38.5], then 31.5 % [29.9, 33.2], of 3000 (wrong 118 of 1104, then 98 of 945); under `people` without sweeps at 10000, 2.3 % [1.8, 2.9], then 2.5 % [2.0, 3.1], of 3000 (wrong 61 of 69, then 68 of 74). A later epoch can differ: at 10000 under `random`, the matched share of epoch 4 rises from 7.3 % [6.4, 8.3] to 15.6 % [14.4, 17.0] of 3000 with the age hidden, mostly wrong in both (134 of 218 matched, then 400 of 469). The share of later-spent outputs of epoch 1 with exactly one paired creator at 10000 under `random` goes from 52.4 % [50.6, 54.1] to 42.5 % [40.7, 44.2], of 3000 [source: testnet/results/story-22-24/REPORT.md:335,339,345,349] [source: testnet/results/story-22-24/REPORT.md:31,35,41,45] [source: testnet/results/story-22-24/REPORT.md:91,95,101,105] [source: testnet/results/story-22-24/REPORT.md:151,155,158,161,165,168,191,195,201,205]. It does not show the age-free payment's new size and fee. | **K-2** (above; the founder, 2026-09-18) for the city, `owed` and the age. K-2 does not name the fee (its mark is in the marks row below). D-837 item 1 rules that the age leaves the statement; **not built** (Stories 17.26, 17.27) |
| | A two-input payment: two such tuples joined in one transaction (`wallet/src/plonk_pay.rs::build_payment_plonk`) | **D-234** |
| | The city can be followed: a wallet has one default city, and every ordinary payment publishes it unless `--city` names another (`wallet/src/main.rs::city_override`). **Measured (model: the profiles are assumptions written by the project).** From a matched payment of epoch 1, where exactly one of its two matched later spends was in the payer's own city, that one was taken as the change. At 100 payments an epoch: `random` 1628 right and 0 wrong, `people` with sweeps 0 and 0, without sweeps 74 and 0. At 1000: 1372 and 1, 0 and 0, 86 and 0. At 10000: 959 and 13, 0 and 0, 26 and 0. Matched payments, rightly or not, in the same order: at 100, 1769, 0 and 76; at 1000, 1486, 0 and 88; at 10000, 1104, 0 and 69, so a 0 and 0 means nothing was tried [source: testnet/results/story-22-24/REPORT.md:35,55,75,401,409,417] [source: testnet/results/story-22-24/REPORT.md:95,115,135,425,433,441] [source: testnet/results/story-22-24/REPORT.md:155,175,195,449,457,465]. These are counts over matched payments only; the model's change keeps the payer's city, and what a real holder's city choice gives away is not measured. | **K-2** (its age bullet names the chosen city as part of the fingerprint; following by that choice is "recorded, not solved") |
| | A spend at age 0 publishes a city that is credited nothing, and a sweep's city is drawn at random over the roster (`wallet/src/send.rs::random_roster_city`), which may stand out (L7; not measured) | **not yet accepted** (Story 22.8) |
| | Payments built at the same tip publish the same root, and the distance from a payment's root to its inclusion shows how long it waited (`wallet/src/plonk_pay.rs::build_core`). Release notes swept one after another at the same tip share a root and may land in one block; the report says this links their one-time keys (a sweep takes one note a run, `wallet/src/main.rs::sweep`) (L8) | **not yet accepted** |
| | A two-input payment also says that no single note covered it (`wallet/src/plonk_pay.rs::build_payment_plonk` takes two notes only when one cannot pay) | **not yet accepted** (stated by Story 22.6; padding is undecided and the founder's, DW-1325) |
| | Which earlier output a spend came from (L1): at age 1 or more the age names the epoch the note was made in and `owed` fits only a narrow range of amounts, and the wallet picks the smallest covering note of age 1 or more, taking an age-0 note only when no older one covers (`wallet/src/send.rs::select_inner`). How often depends on how people are assumed to behave (below), and at the lowest volumes the link can be certain even where no match is made (the launch row below). A sweep (`wallet/src/send.rs::plan_sweep`) delays this and does not break it (L2). **Measured (model: the profiles are assumptions written by the project; age published; outputs made in epoch 1).** Of later-spent outputs (sampled at the larger volumes), the share whose spend has exactly one paired creator (a public note that fits, or a payment whose other output also fits a later spend; this reading can miss the true creator), at 100 payments an epoch: `random` 80.1 % [78.9, 81.2] of 4603 (wrong 35 of 3686); `people` with sweeps 0.0 % [0.0, 0.1] of 2949; `people` without sweeps 9.2 % [8.2, 10.2] of 3073 (wrong 4 of 282). At 1000: `random` 73.1 % [71.5, 74.7] of 3000 (wrong 29 of 2194); `people` 0.0 % [0.0, 0.1] of 3000; without sweeps 10.5 % [9.5, 11.6] of 3000 (wrong 18 of 315). At 10000: `random` 52.4 % [50.6, 54.1] of 3000 (wrong 38 of 1571); `people` 0.0 % [0.0, 0.1] of 3000; without sweeps 4.9 % [4.2, 5.8] of 3000 (wrong 23 of 148) [source: testnet/results/story-22-24/REPORT.md:215,219,235,239,255,259] [source: testnet/results/story-22-24/REPORT.md:275,279,295,299,315,319] [source: testnet/results/story-22-24/REPORT.md:335,339,355,359,375,379]. **Measured (model: the profiles are assumptions written by the project).** Payments of epoch 1 whose two outputs are matched, at 1000: `random` 49.5 % [47.7, 51.3] of 3000 (43 matches wrong), `people` 0.0 % [0.0, 0.1], without sweeps 2.9 % [2.4, 3.6] (18 wrong of 88). At 10000: `random` 36.8 % [35.1, 38.5] (118 wrong), `people` 0.0 % [0.0, 0.1], without sweeps 2.3 % [1.8, 2.9] (61 wrong of 69) [source: testnet/results/story-22-24/REPORT.md:91,95,111,115,131,135] [source: testnet/results/story-22-24/REPORT.md:151,155,171,175,191,195]. Runs: **Measured** seeds 30 of 30 at 100, 5 of 5 at 1000 and at 10000; with the seed as the unit the widest half-width of these matched shares is 3.92 points [source: testnet/results/story-22-24/REPORT.md:21,22,23,26]. `random` and `people` give very different results at 100, 1000 and 10000. Neither is a claim, and they are not known to be bounds: the truth may lie outside them on either side. `people` with sweeps matching nothing means this observer stops (an age-0 spend carries no amount), not that no method works. It does not show the network, standing wallets or more than one block an epoch. Whether a swept note is followed is not answered by this observer: its join past a sweep needs a pair of later spends, the modelled sweep leaves none, and it never made a right match (not measured: 22-24-linkage-is-measured-at-three-volumes); the social layer's row has a model of it | the K-2 amended on 2026-12-11 (Story 22.30, D-923), under the K-2 block above, names it, with the matched shares of the chain observer's row and the launch row (not this row's paired-creator shares) |
| | A coinbase, a Foundation payment and a release publish their amounts, so such a note can be followed into its spend (L4), and a release, through its sweep, into the payee's first ordinary payment (L2). Such follows were frequent under `random`; under `people` with sweeps no coinbase of epoch 1 was followed, but some releases and Foundation notes were. **Measured (model: the profiles are assumptions written by the project; notes of epoch 1; right and wrong follows, of the notes asked).** At 100 payments an epoch, `random`: coinbase 91 and 0 of 120, Foundation 72 and 0 of 90, release 73 and 0 of 90; `people` with sweeps: coinbase 0 and 0 of 180, Foundation 18 and 0 of 30, release 9 and 0 of 90 [source: testnet/results/story-22-24/REPORT.md:401,409]. **Measured (model: the profiles are assumptions written by the project).** At 1000, `random`: coinbase 137 and 0 of 170, Foundation 135 and 0 of 165, release 138 and 0 of 165; `people` with sweeps: coinbase 0 and 0 of 330, Foundation 2 and 0 of 5, release 14 and 2 of 165. At 10000, `random`: coinbase 146 and 0 of 184, Foundation 139 and 0 of 161, release 123 and 0 of 155; `people` with sweeps: coinbase 0 and 0 of 338, Foundation 1 and 0 of 1, release 13 and 14 of 161 [source: testnet/results/story-22-24/REPORT.md:425,433] [source: testnet/results/story-22-24/REPORT.md:449,457]. **Measured (model: the profiles are assumptions written by the project).** Under `people` without sweeps, releases followed right and wrong: at 100, 33 and 0 of 90; at 1000, 64 and 2 of 165; at 10000, 54 and 13 of 172 [source: testnet/results/story-22-24/REPORT.md:417,441,465]. The model's `people` coinbases all have one amount, which a real chain's do not, so their zero likely flatters the design. **Measured (one live closed test network, not people: every spent note a coinbase).** With 100 payments, 69 coinbase notes were followed to one spend, 0.0 % wrong, in a sample of 100 drawn from all 150 exported, of which 100 were spent; with 500 payments, 73, in a sample of 100 drawn from all 750 exported, of which 500 were spent. The samples include notes never spent, so these are not shares of the spent notes. Neither run could match a payment to later spends, since their recipients' outputs are never spent. In each run all of the 100 sampled spends had exactly one candidate [source: bench/traffic_profiles/README.md:142,143,146] [source: bench/traffic_profiles/results_live/v100/observe.txt:6,12,15] [source: bench/traffic_profiles/results_live/v500/observe.txt:6,12,15]; that rests on this chain's distinct coinbase amounts and one coinbase a wallet, and filler coinbases were left out of the export, so the candidate sets are smaller than the chain's. **Measured (model: the profiles are assumptions written by the project).** With no name attached, under `people` with releases spread through the epoch, the observer's own joins followed a release of epoch 1 to ordinary spending 177 times and wrongly 5 times, of 2502 releases, at 100 payments an epoch; at 1000, 179 times and wrongly 383, of 2508; at 10000, 226 times and wrongly 259, of 2664 [source: testnet/results/story-22-28/REPORT.md:200,204] [source: testnet/results/story-22-28/REPORT.md:220,224] [source: testnet/results/story-22-28/REPORT.md:240,244]. The lookup past a sweep in the social layer's row needs no secret; this observer does not try that single-spend lookup (its own join past a sweep needs a pair of later spends) | release: **D-205**; the rewritten I-7 row of 2026-12-11 (section 10; Story 22.30, D-923) names this linkage. Coinbase and Foundation notes: **not yet accepted** (DW-1074) |
| | Every Mechanism 3 item: an award with its city, total, schedule, code, `C` and expiry, a cancellation, the payee's one-time key at the first sync, and each release (`node/base_layer/core/src/chain_storage/awards.rs::SignedAward`, `node/base_layer/core/src/blocks/agc_block/items.rs::StageAction`); and every city's counters | **I-7** as amended (D-54, section 10) for the counters; **D-205** for the release; for the items' other fields, public by design (D-45), **no decision words an acceptance** |
| | Which output of a payment is the change (L5). Before Story 24.7a it was in its own slot and the circuit bound it to the spender's key (`circuits/plonk/payment/circuit.go::OutChange`, gone). **Since Story 24.7a the circuit binds neither slot, both tags are 4 bytes, and since Story 22.3 the wallet draws the slot of the change with the operating system's random generator, one unbiased bit for each payment** (`wallet/src/pair_pay.rs::choose_slot`), so the slot does not label the change; the change stays under the spent note's own key in whichever slot (D-907 item 2). What the labelled slot added was not measured (not measured: 22-24-linkage-is-measured-at-three-volumes; its observer picks the change by city, not by slot). **What remains by reading (D-907 item 1):** a recipient tag repeats if a counter repeats (two live copies of one store) and a change tag never does, so in that already linked case the repeating output is the recipient's; a first payment shows that it is a first payment (the flag and its 800 B), which is no slot's role. This does not say payments cannot be linked | D-837 item 2 (ruled yes; the label is removed): the circuit's half by Stories 17.26a and 24.7a, the wallet's by Story 22.3. The remaining marks: **not yet accepted** |
| | Every public note's opening: a coinbase, a Foundation payment and a stage release can be recomputed from public data (`node/base_layer/core/src/blocks/agc_block/notes.rs::derive_coinbase_note`, `node/base_layer/core/src/blocks/agc_block/notes.rs::release_note_opening`). A Foundation payment's amount, time and purpose | **D-66** for the Foundation account; **D-205** (D-203 option A) for the release leaf; for the coinbase: **not yet accepted** |
| | Marks a sender or miner leaves: a fee above the floor, the coinbase's 32 free bytes and `pk`, the Foundation's free bytes and text (the three statements below). A default node also keeps each header's Monero coinbase prefix, which anyone with the headers reads and which the report infers may lead to a payout address (L21) | the fee: **D-837 item 4** (not refused). The free bytes and the repeated miner `pk`: **not yet accepted** |
| | The ephemeral keys, ciphertexts and view tags are not proved to be a real encryption (`circuits/plonk/payment/circuit.go::CtRecipient` binds a digest of the bytes, not their meaning). So a sender or its software can mark a payment there, or put the recipient's note opening there, in clear or for a third party, who can then follow the recipient's spend. A wrong view tag or a bad opening also means the recipient's wallet never shows the payment (L9; before Story 22.15 it had no command to import it, and since it does, 2026-12-09: `agc-wallet import-note` takes the opening the sender's `sent` prints and the scan then keeps the note, one note at a time; the wallet no longer promises its scan finds every payment) | **not yet accepted** |
| | Anyone who records the chain and can later break the note key exchange reads the recipient and amount of every past payment to an address it knows | **D-804** item 1(a). D-848 replaces the encryption (Story 24.7), **not built**: today's code is as D-804 found it |
| **The counterparty** (the person who paid you, or whom you paid) | The sender holds the opening of the note it made for the recipient, and its wallet records it (`wallet/src/store.rs::SentRecord`, `agc-wallet sent`). When that note is later spent at age 1 or more, the published `owed` lets the sender recognise it, with its city (L6). How often was not measured, here or in the next row (not measured: 22-24-linkage-is-measured-at-three-volumes; the observer has not what a counterparty knows) | the K-2 amended on 2026-12-11 (Story 22.30, D-923) names counterparty tracing, and says it was not measured |
| | The recipient knows which payment paid it, so it reads that payment's public tuple: the payer's city, and at age 1 or more the spent note's amount. The spent amount is the amount paid, the change, `owed` and the fee together (`circuits/plonk/payment/circuit.go`, the constraint marked `why:conservation`), so it gets the payer's change within the width `owed` allows, and can look for that change's later spend. The wallet's smallest-note choice (`wallet/src/send.rs::select_inner`) helps it guess what is spent next (L6) | the K-2 amended on 2026-12-11 (Story 22.30, D-923) names counterparty tracing, and says it was not measured |
| **The address holder** (anyone ever given your address) | A wallet has one address (`wallet/src/keys.rs::assemble`, `wallet/src/keys.rs::Address`), given to every payer, so any two payers can compare it and know they paid one wallet | **D-906** item 2 (the room, 2026-12-07; not the founder's own word): not MVP, [`address-research-note.md`](research/address-research-note.md) |
| | The blocks you mined with your address's key as the coinbase `pk`, and the Foundation payments made to that key, since both publish it (`node/base_layer/core/src/blocks/agc_block/notes.rs::derive_coinbase_note`, `node/base_layer/core/src/chain_storage/foundation.rs::FoundationPayment`) (L4). Their amounts are public, so such a note can be followed into its spend, as a sweep can (L2): often under `random`; under `people` with sweeps no coinbase of epoch 1 was followed, but some Foundation payments were (figures in the chain observer's public-amount row, for public notes in general; what a holder of your address finds was not itself measured, not measured: 22-24-linkage-is-measured-at-three-volumes) | **not yet accepted** (Story 22.12, DW-1074, DW-198) |
| | It does not read your other encrypted payments, short of a break of the key exchange | for the break: **D-804** item 1(a) |
| **The wallet's node** | Your network address, on an unencrypted connection (a node off the machine needs `--allow-plaintext`, `wallet/src/grpc.rs::check_plaintext`). The home node preset opens a loopback door for the owner's own wallet since Story 21.25 (`node/common/config/presets/c_base_node_b_non_mining_allow_methods.toml`, `grpc_enabled = true` on `127.0.0.1:18142`, the wallet's eight routes only; it was off before), so a holder who runs the home node uses their own node by default (L17 is the case of a holder who does not) | **not yet accepted** (D-803 accepts *trusting* your own node; it says nothing of what that node learns) |
| | Where each scan starts, to within a bucket of 16 blocks by default (`--scan-bucket` widens it): the wallet's last scanned height plus one, and a block named by `rescan --from`, are rounded down to the start of their bucket and the scan reads the blocks of the bucket below it again (`wallet/src/scan.rs::sync_into`, the cover read). Within a bucket that can still name one wallet while few use a node, and a first scan or a restore, which starts at block 1, is told apart from a routine one (L12) | **stated, Story 22.9** (the residual is in `docs/wallet/wallet-ux.md` rule 3; acceptance is the room's or the founder's, not this story's) |
| | When it asks. A node can also serve crafted outputs sealed to an address and time the wallet's next request, to test whether the wallet holds it (L15; read, not run or measured). A scan's requests do **not** otherwise say which outputs are yours: since Story 16.9 the wallet fetches whole blocks, whatever matches (`wallet/src/grpc.rs::fetch_whole_block`) | timing: **stated, Story 22.10** (the requests of a window are sent together, then the blocks are processed; the gap between windows still shows the run's work; not measured on a wire: Story 22.21; acceptance is the room's or the founder's, not this story's). The download this costs: **D-837 item 5** |
| | The whole payment and its nullifier, from your address. The wallet asks where a payment is before it submits it, and that question carries the payment's bytes, so the node holds them whether or not a submit follows (`wallet/src/route.rs::offer`, `wallet/src/grpc.rs::status`). `send` and `sweep` hand it to the node they have just scanned, which ties the scan, and its starting height, to the payment (DW-528) | **not yet accepted** (DW-528) |
| | On `status`, **one undecided payment of the outbox a run**, drawn at random, only when the wallet's own scan has no checked record of it; a payment the scan has decided is settled with no node asked (`wallet/src/status.rs::check_outbox_with`, `wallet/src/submit.rs::decide_from_scan`) (L14). A node that sees several runs from one address learns the undecided payments one by one | **stated, Story 22.11** (the residual is in `docs/wallet/wallet-ux.md` rule 3; acceptance is the room's or the founder's, not this story's) |
| **The second node** (the user's choice) | On a scan with `--second-node`, the same network address and the same starting height (`wallet/src/store.rs::second_scan_copy`) | **not yet accepted** (D-803 provides the second node as a check) |
| | On `status`, **nothing about any payment**: the second node is named and never called (Story 22.11). Until Story 21.23 compares headers over whole windows, `status --second-node` makes no cross-check, so the archive rests on the wallet's scan of the first node | **stated, Story 22.11** (the interim loss is in `docs/wallet/wallet-ux.md` section 6.5) |
| **A peer** | The node's network address (plain TCP, section 9) | **D-853** (plain TCP is the only supported transport and gives no IP privacy) |
| | Every admitted payment is sent whole to every active connection but the sender, with no delay and no stem (`node/applications/agc_node/src/agc_relay.rs::offer`), so a peer connected to many nodes can estimate which node one came from, which for a home node is the payer's address (L18); a peer connected to all ten nodes of the one-machine runs below named it nearly every time, and a peer that reaches only some was not measured. **No origin privacy** (below). **Measured (ten nodes with ten addresses on one machine, a spy connected to all ten, the project's own payments).** On a test network of ten nodes on one machine, with no network latency, a spy connected to all ten named the sending node of 351 of 360 payments. This says nothing about a real network or about a spy that reaches only some nodes. The node whose delivery arrived first was the origin for 96.7 % to 99.2 % of payments over three runs, pooled 97.5 % (351 of 360), against 10.0 % by chance [source: testnet/results/story-22-25/RESULTS.md:42,56]. **Measured (the same spy on loopback, one run).** 119 of 120 payments, 99.2 % [source: testnet/results/story-22-22/RESULTS.md:25] [source: testnet/results/story-22-25/RESULTS.md:39]. It does not show real latency, loss or routing, a spy that reaches only some of the nodes, or a larger or sparser network: the address runs' mesh was near complete (the loopback run's was not recorded), and payments entered one at a time with no other traffic | **D-906** item 1 (the room, 2026-12-07; not the founder's own word) |
| | Whether a node holds a payment: a fetch now answers from the named block alone (`node/base_layer/core/src/agc_service/relay.rs::serve_fetch`, Story 22.17), but a compact announcement and a submit still tell held from not held (DW-1400, DW-1401), and a refused item that is not a payment still says what the node's lane holds (DW-1402) | **not yet accepted** |
| | Which node first pushes a block, which points to its miner (`node/applications/agc_node/src/agc_block_relay.rs::send_compact`); the report infers that the Monero data in the header may lead to a payout address (L21). The node's user agent, which gives its build, and an identity that lasts across address changes (`node/applications/agc_node/src/bootstrap.rs::APP_VERSION_NUMBER`) (L22). The report also says the peer service hands out identity keys with addresses (L22), and infers that with more than 16 peers a stable set of 16 gets each item first (L23); neither was re-read. Not a peer but whoever reads the node's logs: relay outcomes by peer (`node/applications/agc_node/src/agc_relay.rs`); the report says a seized log gives arrival times (L23; what the default log settings keep was not checked). **Measured (the same one-machine spy).** The first node to deliver a block was its origin 100 % of the time in all three runs (90 of 90), though only 5 of each run's 30 blocks carried payments [source: testnet/results/story-22-25/RESULTS.md:57] [source: testnet/results/story-22-25/RESULTS.md:21]. The same limits as the row above | That a block's first pusher is not covered: **D-906** item 1 (by design). The rest: **not yet accepted** (Story 22.19) |
| **The social layer** | By design: the person, the award, the one-time key, the hash chain, the amounts and times (`wallet/src/keys.rs::award_pk`; [`social-layer-contract.md`](social-layer-contract.md)) | **D-45** (the design). Its website's own security is outside this record: **D-802** |
| | Beyond the design: the payee's later spending, since the release note is public. A sweep only delays this, and a late sweep publishes an `owed` that points back to the release (`wallet/src/send.rs::SweepPlan`) (L2). **Measured (model: the profiles are assumptions written by the project, `people` only; releases of epoch 1, spread through the epoch; a scripted social layer with the chain alone).** Payees whose ordinary spending is reached: at 100 payments an epoch 42.5 % [40.6, 44.4] of 2502 payees, and 99.9 % [99.5, 100.0] of the 1064 who had such spending, with 0.2 % [0.1, 0.7] of claims wrong (834 of 834 seeds) [source: testnet/results/story-22-28/REPORT.md:24,28]. **Measured (model: the profiles are assumptions written by the project).** At 1000: 42.5 % [40.5, 44.4] of 2508, 98.4 % [97.5, 99.0] of 1082, wrong claims 1.6 % [1.0, 2.5]. At 10000: 38.7 % [36.9, 40.6] of 2664, 88.3 % [86.4, 90.1] of 1167, wrong claims 13.1 % [11.3, 15.1] [source: testnet/results/story-22-28/REPORT.md:60,64] [source: testnet/results/story-22-28/REPORT.md:96,100]. **Measured (model: the profiles are assumptions written by the project).** Payees who swept in the epoch of the release were reached no less than those who did not, at the one volume quoted here: at 100, 43.8 % [41.7, 46.0] against 36.8 % [32.6, 41.2] [source: testnet/results/story-22-28/REPORT.md:24,36]. It does not show real award amounts or behaviour (the model's amounts are nearly all distinct and its sweep is exactly the one looked for, both of which help the social layer), more than one release a payee, or a social layer that also runs a node. Every later spend in the model is at age 1 or more: a payee who spends the swept note in the same epoch defeats this lookup, which favours the social layer here | **D-205** (D-203 option A, with wallet obligations W-1 to W-3); the I-7 row rewritten 2026-12-11 (Story 22.30, D-923) says a sweep delays the link and does not break it |
| | Beyond the design: it can time a release so that it cannot be swept at age 0 (a release carries no signature, `node/base_layer/core/src/blocks/agc_block/items.rs::StageAction`) (L3). **Measured (model: the profiles are assumptions written by the project; releases of epoch 1 at the epoch's end).** Reached: at 100 payments an epoch 35.3 % [33.4, 37.2] of 2502 payees, 100.0 % [99.6, 100.0] of the 883 who had ordinary spending, wrong claims 59.7 % [57.6, 61.7]; at 1000, 38.5 % [36.6, 40.4] of 2508, wrong 56.2 % [54.2, 58.3]; at 10000, 34.3 % [32.6, 36.2] of 2664, wrong 57.0 % [54.9, 59.1] [source: testnet/results/story-22-28/REPORT.md:42,46] [source: testnet/results/story-22-28/REPORT.md:78,82] [source: testnet/results/story-22-28/REPORT.md:114,118]. Most wrong claims name the payee's own sweep. These are different worlds from the row above, so the two are not a paired comparison of what timing buys | **D-837 item 3** accepts that such a note cannot be swept at age 0 (below); that another party may choose to force it: **not yet accepted** |
| **The device** (whoever holds it without the passphrase) | From the wallet file: notes, spent nullifiers, height, sent records and seed are encrypted. In clear are that it is an AGC wallet, its format version, key-derivation settings, salt and nonce (`wallet/src/store.rs::MAGIC`), and the file's size and times, which may say how much and when it was used | **not yet accepted** |
| | ⭐ **Story 22.14 (D-836): SEALED under a key from the seed** (XChaCha20-Poly1305, `wallet/src/seal.rs`): every payment file of `outbox/`, `outbox/refused/`, `outbox/abandoned/` and `archive/` and each archive record, with each payment file named by a keyed hash, not by its bytes; `--details-stdin` takes `send`'s and `award-pk`'s details off the process list. **In clear:** that the files exist, their number, sizes (a sealed payment is 45 bytes longer than its wire), times and directories, the `.unanswered` marker names, and any file written before the story; `city set`'s value, `--node` and `--wallet` stay arguments, which a shell may keep and other local users may see while the command runs (L16). The wallet never deletes the files. `docs/security/wallet-threat-model.md`, "The files beside the wallet" | **not yet accepted** (Story 22.14 built the means) |
| | Secrets in memory, swap and core dumps: [`wallet-threat-model.md`](security/wallet-threat-model.md) | **not yet accepted** (AGC-15's entries) |

**Not a row: whoever is on the network path.** The wallet's connection to a node and the peer connections are plain TCP with no TLS of the wallet's own, so an
internet provider or anyone on the wire can read what passes on the wallet's link (scan heights, payments, status questions) and see which node sends a
payment on first. **Not yet accepted** for the wallet's link; for peers, D-853 says there is no IP privacy.

#### Mining and Foundation payments: one-time keys (Story 22.12, D-836, D-913; added 2026-12-09) `[CANDIDATE]`

**What this buys, exactly: your address no longer lists what you mined or received.** The wallet derives a fresh key for each block it mines (`Keys::coinbase_pk`: the seed and the
height) and hands the Foundation's director a fresh key for each payment (`agc-wallet foundation-pk`, once for one payment). `agc_miner --coinbase-keys FILE` pays each block the key of
its own height and refuses to mine a height the file does not cover. The node is unchanged: it forms the coinbase and the Foundation note from the `pk` it is handed (no consensus
rule, no byte, no genesis moves). The scan finds a coinbase by the note's own `r`, which is the height it was mined at (one HMAC and one hash a public note, no gap limit, so a
restore from the phrase finds every block it ever mined), and a Foundation payee by a window of 20 keys past the highest index handed out or found (a restore with no counter finds a
payee within 20 of the highest it knows, and not one beyond; the stored counter widens it).

**What it does not buy.**
- **The amount stays public.** A coinbase and a Foundation payment are public notes, with their amounts. The wallet keeps them out of every ordinary payment and sweeps each alone, and
  the sweep inherits L2 (Story 22.13): the swept note's value can be worked out from the public amount, so its next spend can be matched to it by anyone doing arithmetic on the open chain.
- **Story 22.13's figures model city-award payees, NOT miners or Foundation payees.** A coinbase amount is public and near-constant, and a miner is the several-releases case the
  model leaves out, so the lookup there is probably easier. That is reasoned and unmeasured (D-913 Q2 iii). The wallet keeps today's sweep and builds none of the arms (D-913), and one
  sweep is built against one root (DW-2184): two notes swept against the same root would tie each other together, which hurts a miner most.
- **A miner is still the first to relay its blocks** (L21's first leg: the first node seen with a block is likely its miner's; Story 22.19).
- **What the Monero data in a header reveals about the miner.** `[READ]` (`node/base_layer/core/src/proof_of_work/monero_rx/pow_data.rs`, `MoneroPowData`; `helpers.rs`): the
  header's proof-of-work data carries the Monero block header, the coinbase transaction's prefix (the part hashed before the extra field: its version, unlock time, inputs and
  outputs, so the one-time output keys that pay the Monero miner), the coinbase's whole raw extra field (which holds the merge-mining tag and whatever else the Monero miner put
  there, such as a transaction public key or an extra nonce), the merkle proofs and the RandomX key. `[INFERRED]`, not read from a P2Pool sidechain's code or run: where the
  Monero side is a P2Pool sidechain, the sidechain publishes its own shares and payout split beside the Monero block, so a header's Monero coinbase may lead to a payout address
  there; and a solo Monero miner's coinbase outputs are one-time keys of a Monero address's owner. **No claim is made that the header keeps the miner private**, and AGC's one-time
  coinbase key does nothing for what the Monero side carries.

#### The launch row: thin traffic (Story 22.24; added 2026-12-07) `[CANDIDATE]`

Model: the profiles are assumptions written by the project. Epoch 1, age published. The **candidate set** is every creator the public fields cannot exclude,
counted in notes. **One creator** means that set holds one payment or public note, so the link is certain in this model (it is not the **paired**
reading of the chain observer's row, which is narrower, can be wrong, and under `random` leaves one creator far more often). **Matched** is the share of
payments for which exactly one pair of later spends fits; a matched payment can be matched wrongly.

| payments an epoch | profile | seeds | median candidate set, notes | one creator, of outputs asked | matched, of payments evaluated | matched wrongly | source |
|---|---|---|---|---|---|---|---|
| 1 | `random` | 2500 | 2 | 100.0 % [99.8, 100.0] of 1980 | 13.4 % [12.1, 14.8] of 2498 | 0 of 334 | [source: testnet/results/story-22-24/REPORT.md:483] |
| 1 | `people` | 2500 | 2 | 100.0 % [97.4, 100.0] of 145 | 0.1 % [0.0, 0.3] of 2500 | 0 of 2 | [source: testnet/results/story-22-24/REPORT.md:485] |
| 1 | `people`, no sweeps | 2500 | 2 | 99.9 % [99.5, 100.0] of 1237 | 4.7 % [3.9, 5.6] of 2500 | 0 of 117 | [source: testnet/results/story-22-24/REPORT.md:487] |
| 5 | `random` | 500 | 6 | 14.7 % [13.6, 15.9] of 3727 | 59.9 % [57.9, 61.9] of 2393 | 0 of 1434 | [source: testnet/results/story-22-24/REPORT.md:489] |
| 5 | `people` | 500 | 10 | 0.3 % [0.1, 0.6] of 1855 | 6.8 % [5.9, 7.9] of 2500 | 123 of 170 | [source: testnet/results/story-22-24/REPORT.md:491] |
| 5 | `people`, no sweeps | 500 | 10 | 2.6 % [2.0, 3.3] of 2273 | 35.1 % [33.3, 37.0] of 2500 | 569 of 878 | [source: testnet/results/story-22-24/REPORT.md:493] |
| 10 | `random` | 250 | 12 | 5.4 % [4.7, 6.2] of 3797 | 63.5 % [61.5, 65.4] of 2374 | 2 of 1507 | [source: testnet/results/story-22-24/REPORT.md:495] |
| 10 | `people` | 250 | 20 | 0.3 % [0.2, 0.6] of 2251 | 5.8 % [4.9, 6.7] of 2500 | 108 of 144 | [source: testnet/results/story-22-24/REPORT.md:497] |
| 10 | `people`, no sweeps | 250 | 20 | 1.8 % [1.3, 2.4] of 2470 | 21.6 % [20.1, 23.3] of 2500 | 382 of 541 | [source: testnet/results/story-22-24/REPORT.md:499] |
| 25 | `random` | 100 | 28 | 1.3 % [1.0, 1.7] of 3868 | 64.4 % [62.5, 66.3] of 2380 | 5 of 1533 | [source: testnet/results/story-22-24/REPORT.md:501] |
| 25 | `people` | 100 | 46 | 0.2 % [0.1, 0.5] of 2464 | 1.1 % [0.7, 1.6] of 2500 | 8 of 27 | [source: testnet/results/story-22-24/REPORT.md:503] |
| 25 | `people`, no sweeps | 100 | 46 | 1.1 % [0.8, 1.6] of 2576 | 4.5 % [3.7, 5.4] of 2500 | 29 of 112 | [source: testnet/results/story-22-24/REPORT.md:505] |
| 100 | `random` | 30 | 110 | 0.1 % [0.0, 0.2] of 4603 | 62.2 % [60.4, 63.9] of 2845 | 26 of 1769 | [source: testnet/results/story-22-24/REPORT.md:507] |
| 100 | `people` | 30 | 182 | 0.0 % [0.0, 0.1] of 2949 | 0.0 % [0.0, 0.1] of 3000 | 0 of 0 | [source: testnet/results/story-22-24/REPORT.md:509] |
| 100 | `people`, no sweeps | 30 | 184 | 0.1 % [0.0, 0.2] of 3073 | 2.5 % [2.0, 3.2] of 3000 | 4 of 76 | [source: testnet/results/story-22-24/REPORT.md:511] |

**What the table says.** **Measured (model: the profiles are assumptions written by the project).** At 1 payment an epoch there is no cover: the creator of a spent output is certain for 100.0 % of them
under `random` and `people` and 99.9 % without sweeps (the `people` figure rests on 145 outputs). From 5 payments an epoch a certain link is the
exception, at most 14.7 %, but the median candidate set at 5 to 25 is only 6 to 46 notes. The size of that set is not the protection a user gets: under
`random` at 5 to 25 an epoch the observer's narrower, paired reading left exactly one creator for 77.0 % to 80.6 % of the table's outputs asked (wrong 0, 6 and 12 times), but under `people` for only 1.7 %, 2.6 % and 2.4 % (wrong 0, 6 and 1) and without sweeps for 12.5 %, 10.4 % and 9.9 % (wrong 15, 11 and 18)
[source: testnet/results/story-22-24/REPORT.md:483,485,487] [source: testnet/results/story-22-24/REPORT.md:489,495,501] [source: testnet/results/story-22-24/REPORT.md:503,505] [source: testnet/results/story-22-24/REPORT.md:491,493,497,499]. **Measured (model: the profiles are assumptions written by the project; age hidden is MODELLED, the fix does not exist).** With the age hidden, at 1 payment an epoch the link is certain for 64.8 % [62.7, 66.9] of 1980 outputs under `random`, 52.4 % [44.3, 60.4] of 145 under `people` and 64.4 % [61.7, 67.0] of 1237 without sweeps [source: testnet/results/story-22-24/REPORT.md:484,486,488]. The matched share does not fall steadily with volume, and at some volumes
most `people` matches are wrong. **These figures give no number of users above which an observer stops matching.** They do not show a real
epoch's many coinbases (the model has one block an epoch), standing wallets, or the order inside an epoch, which could narrow the sets further.

#### Four things stated outright

1. **The position-based routes leak for a third-party client.** The node serves ciphertexts by exact position (`GetAgcCiphertexts`,
   `node/applications/agc_node/src/grpc/agc_encrypted_outputs.rs::ciphertexts_at`) and view tags by range (`GetViewTags`,
   `node/base_layer/core/src/chain_storage/agc_selector.rs::read_view_tags`). A client that asks for the positions that matched it **tells the node which
   outputs matched**. The shipped wallet does not (it takes whole blocks, DW-361); the routes stay served and nothing makes another client do the same.
   DW-88, DW-364, DW-365 and DW-1061 are the open ledger entries on these routes' limits and behaviour. **Not yet accepted.**
2. **A fee above the floor marks a payment** (Story 22.5): statement 1 below. D-837 item 4.
3. **One address is given to every payer** (Story 22.16): the address holder's first row above. **D-906** item 2: not MVP, accepted by the room.
   Any two who have it can tell they paid the same wallet, and anyone who has it can list the coinbases and Foundation payments made to its key. Two
   separate seeds give two addresses; their coins cannot be spent together, and moving coins between them, or using one node and network address for both,
   can link them.
4. **The coinbase stamp, Story 22.4, is not built: D-837 item 3 ruled NO and accepted the residual**, in these words: *"a note appended in an epoch's
   last 1,440 blocks, a coinbase included, cannot be swept at age 0."* The code gives something narrower for most notes and one block wider for a
   coinbase. A coinbase is stamped with the epoch it was mined in and enters the tree `AGC_COINBASE_MATURITY` blocks later
   (`node/base_layer/transaction_components/src/consensus/consensus_constants.rs::AGC_COINBASE_MATURITY_MAINNET`), so the coinbases **mined** in the last
   maturity-plus-one blocks of an epoch cannot be spent at age 0 (1,441 on MainNet, DW-1327). A release note, a Foundation note or a payment's output is stamped as it is
   appended, so only one made in the epoch's **last** block cannot (a spend must carry the current epoch, `node/base_layer/core/src/validation/payment/mod.rs::WrongEpoch`);
   whoever times it can choose that block. That is the rule's limit only: a sweep still has to be scanned for, proved and mined before the epoch ends, so
   a note made shortly before the end can miss it too (read, not measured).

📐 **Dated note, 2026-12-07 (D-906) `[CANDIDATE]`. AGC gives no origin privacy.** Someone connected to your node, and to enough others, can tie your
node's network address to your payment, and so to the public city and, at age 1 or more, the spent note's amount. Whoever watches your link may infer it,
and a node you borrow sees your address and your payment directly. **No relay cover is built** (no stem phase); blocks get none by design, for propagation
speed. What was measured is narrow (ten nodes on one machine, no latency; Story 22.25). The reasons and the trigger to reopen:
[`relay-origin-research-note.md`](research/relay-origin-research-note.md). **The sweep of a payout delays the link to the payee's later spending and does not
break it;** what replaces or keeps it is open (Story 22.13, D-906 item 3).

**What changed since the report.** L11 is closed (the wallet checks every public note's opening before it matches `pk`, `wallet/src/scan.rs::scan_public`,
Story 21.1). L13 is closed (the wallet asks for the whole term, not one city, `wallet/src/main.rs::check_term`, Story 21.5; section 9's note of
2026-11-28 saying otherwise is out of date). The node still serves the routes that name a city (`GetAgcCityCounter`, and `GetAgcTerm` asked with a
city), so a third-party client that calls them tells the node its city. The second node is now sent no payment at all (Story 22.11; it was sent one in two cases, Story 21.9). A peer's fetch no longer
reads the pool (Story 22.17; other ways to ask the same remain, in the peer row above). Tor left the default build (Story 22.18, D-853). D-804's acceptance is reversed for the
future by D-848, whose build has not happened. The wallet still warns that waiting for the next epoch avoids an age-0 publication
(`wallet/src/send.rs::AGE_ZERO_WARNING`); **that sentence is wrong the other way round** (waiting is what makes the age 1 or more; L17, Story 22.8).

#### What a fee and the free public bytes reveal (Story 22.5, D-836; written 2026-12-05) `[CANDIDATE]`

Read from the code on 2026-12-05; nothing here was measured on traffic, and nothing clears I-9. Finding L10 of
an internal security record (not published). These are the marks of this finding, not every
public byte of the chain: for one, a payment's ephemeral key, ciphertexts and view tags are not proved to be a real encryption, so a sender can put
other bytes there (the same report, finding L9).

**1. A payment whose fee is above the floor is marked by it.** The fee is public in the payment's bytes, in the clear, and stays in the block.
The stock wallet pays exactly the floor of the payment's size, `FEE_PRICE_PER_BYTE` x bytes: 695,532 base units for a one-input payment or a
sweep (778 B) and 734,868 for a two-input payment (822 B), and it offers no setting for another fee (`wallet/src/send.rs`, `fee_for_size`;
`wallet/src/plonk_pay.rs`; the fees the builders write are tested by `wallet/tests/story_22_5.rs`). The node refuses a fee below the floor and **accepts any fee at or above
it** (`node/base_layer/core/src/validation/payment/mod.rs`, `RejectReason::FeeBelowFloor`). So another wallet, or a payer who bids, publishes a
figure that sets the payment apart, and a habit of unusual fees can join one payer's payments to each other. A fee above the floor does buy
something:

- the pool, when full, evicts only entries with a strictly lower fee per byte than the newcomer (so a floor-fee payment evicts no other
  floor-fee payment: if there is no room it is refused, and the stock wallet cannot bid), and a block template takes payments highest fee
  per byte first (`node/base_layer/core/src/validation/payment/mempool_priority.rs`, `PaymentMempool::plan_admission` and `select_for_block`;
  `node/base_layer/core/src/agc_service/template.rs`, `build_template_reserving`);
- under the median rule of D-30 as amended by D-34, the template skips a payment whose fee does not cover the width penalty it newly causes
  (`select_for_block`; `reference/phase1-math/src/lib.rs`, `width_penalty`, `max_block_bytes`). From that formula: a floor fee covers it up to a
  block whose fee weight (its bytes without the header, `blocks/agc_block/codec.rs`, `fee_weight`) is about 1.5 times the effective median `M`;
  from there to the limit, `2M` or the absolute ceiling if lower, only a fee above the floor (less than twice the floor is enough) is worth a
  miner's taking. [`fees.md`](fees.md) §4.4; row H-2 in its §5.1 is the dated record of the earlier rule.

The bid can be one base unit: floor + 1 outranks every stock-wallet payment of either shape, in a template and in a full pool, and a
stock-wallet payer cannot answer it. Among equal fees per byte the order is by first nullifier (the higher goes first), not by arrival
(`mempool_priority.rs`, `PriorityKey`).

So the fee is **not made uniform** here: that would reopen D-25, D-30 and Q-C29. D-837 item 4 (the room, on the founder's delegation) has ruled that a
fee above the floor is not refused; the founder keeps retroactive review. **Ruled by D-837 item 4 and recorded in D-923 (Story 22.30); the dated note below holds the reasons and the floors on today's sizes.**

📐 **Dated note, 2026-12-11 (Story 22.30, D-837 item 4, D-923) `[CANDIDATE]`:** **a fee above the floor is not refused** (the room, on the founder's delegation; the founder keeps retroactive review). Why: it is the only congestion priority, and under D-30's median rule as amended by D-34 it is what pays a miner to widen a block past about 1.5 times the effective median `M` (above). D-25 and D-30 stand. The mark it puts on a payment is statement 1 above; the stock wallet pays exactly the floor and offers no other fee. **Q-C29, reconciled** (the sentence "Q-C29 is open" is not repeated bare): the question as asked, whether the fixed price per byte lets the median widen for real demand, was CLOSED by D-34 (`fees.md` line 9 and §5.3; `open-questions.md`, Q-C29), which is why refusing a high fee would reopen it. What stays open, in `fees.md`'s own words (§5.3, row H-8): "A fee market with honest demand is still not modelled"; and the rational default template is passed down to Stories 2.6 and 4.1 (row JR-4). **The floors on today's wire sizes** `[DERIVED]`: `FEE_PRICE_PER_BYTE` 894 (`reference/phase1-math/src/lib.rs`) times the size the wallet writes (`wallet/src/pair_pay.rs`: `WIRE_LEN` 751, `WIRE_LEN_TWO` 793, `WIRE_LEN_FIRST` 1,551, `WIRE_LEN_TWO_FIRST` 1,593; `wallet/src/send.rs::fee_for_size`): 894 x 751 = 671,394 for a repeat payment of one input and for a sweep; 894 x 793 = 708,942 for two inputs; 894 x 1,551 = 1,386,594 for a first payment of one input; 894 x 1,593 = 1,424,142 for two. The 695,532 and 734,868 above are the 778 B and 822 B layout's (Story 14.8), and so is the file `wallet/src/plonk_pay.rs`. So the fee also tells a first payment from a repeat one and one input from two, as the length does.

**2. A coinbase carries 32 public bytes that nothing constrains: its `tag_field`.** Whoever asks a node for a block template chooses them,
with the coinbase `pk`, in that request (`GetAgcBlockTemplate`: `node/applications/agc_node/src/grpc/agc_blocks.rs`, `template`;
`node/base_layer/core/src/agc_service/template.rs`, `build_template_bytes`). The shipped `agc_miner` sends what `--coinbase-tag` says; without
`--coinbase-pk` it sends not zeros but its `--miner-index` plus one in each of the 32 bytes (`node/applications/agc_node/src/bin/agc_miner.rs`,
`coinbase_of`, `coinbase`). The node settings `agc_miner_pk` and `agc_miner_tag_field` reach no template today: only tests call the function
that reads them (`node/applications/agc_node/src/config.rs`, `agc_miner`). Any 32 bytes are valid
(`node/base_layer/core/src/blocks/agc_block/mod.rs`, `CoinbaseOutput`). They are not part of the note's commitment
(`blocks/agc_block/notes.rs`, `derive_coinbase_note`), but the header commits to them through `body_root`, they are stored beside the note's leaf,
and everyone who has the block (a pruned block keeps its coinbase: `blocks/agc_block/pruned.rs`) or asks a node for its public notes
(`GetAgcPublicNotes`; `blocks/agc_block/notes.rs`, `PublicOpening`) sees them. A miner who puts anything but zeros there can mark its blocks or
publish a message for ever. **Zeros do not unmark a miner:** the other thing it chooses in the coinbase is `pk`, and a miner that sends the same
`pk` with every request (`agc_miner` sends one for its whole run) has its blocks grouped by it (finding L4 of the same report, DW-1074). Nor is
the coinbase the only place a miner writes: a default node also keeps each header's proof-of-work data, which carries the Monero coinbase prefix (§2.6).

**3. A Foundation payment carries the same 32 free bytes, and a purpose text.** Whoever builds and signs the payment writes both
(`node/base_layer/core/src/chain_storage/foundation.rs`, `FoundationPayment`; both are inside the signed digest, `FoundationPayment::digest`).
The `tag_field` is checked by no rule (`FoundationPayment::check_form`) and travels with the recipient's note. The purpose is public, mandatory,
UTF-8 text of at most `FOUNDATION_PURPOSE_MAX_BYTES` ([`mechanisms.md`](mechanisms.md) §2), with control and bidirectional characters and blank
text refused (`foundation.rs`, `purpose_char_is_not_text`, `purpose_char_is_blank`). Blank text is refused only when every character is blank, so
a purpose with visible words can also carry invisible ones (zero-width joiners, variation selectors, tag characters): a hidden message or mark. The
chain judges nothing else about it. It stays in the block and in the node's record of the payment, beside the height, amount
and fee (`FoundationAccount::apply_payments`). **It is meant to name the work and never a person (D-68, I-2). That is an obligation on the
director, not a validity rule:** the chain would accept a name. Both fields are counted in the payment's fee (`FoundationPayment::wire_size`).

---

## 7a. What a wallet trusts (Story 21.33, D-803, D-835) `[CANDIDATE]`

**The rule is D-803 (founder, 2026-11-13): a wallet trusts its own node, and a second node of the user's choosing can cross-check it.** This section states what that means for a holder. It defines no constant and moves no byte; it clears nothing (I-9). The same four answers, in the same order, are in `wallet/README.md` ("What this wallet trusts, and what it checks itself"), in the wallet's first run (`wallet/src/words.rs::FIRST_RUN_TRUST`), in `SECURITY.md` and in `docs/operations/incident-runbook.md` section 6.

1. **What the wallet checks for itself.** A note it shows opens with the user's keys, and the note tree the wallet builds from what it scanned has the root the node reports (the scan). Every block it read is hashed and linked to its parent back to the network's genesis, with each block's note root, and the newest block's date is held against the wallet's clock (Story 21.18). A payment of the user's own is "in a block" only if its output commitments are among the leaves of a block the wallet scanned (Story 21.9); a receipt is checked the same way (Story 21.26b). **It checks no proof of work** (the cost of doing so is the research note `docs/research/wallet-checks-headers-and-work-research-note.md`, Story 21.27).
2. **What is the node's word.** What a node says that the wallet has not read in a block itself: a payment's pending or "seen" state, its depth, the tip and its age, the evidence it attaches, a city's removal, term data. Each such sentence of the wallet names the node it came from (Story 21.21), and a node that says it is not synced, or whose newest block is old, is said so and not used to decide anything (Story 21.20).
3. **What a second node adds.** Two endpoints, resolved and compared as machines, not as spellings, whose block hashes and note roots are compared over a range of headers; the second node is never sent a payment (Stories 21.11, 21.23). **What it does not add:** independence. One operator running two nodes, or one intermediary on two unencrypted links (Story 21.14's rewriter), passes. Two nodes that agree are not proof. The links to the user's own node can be encrypted by an SSH tunnel (Story 21.24a) or a pinned certificate (Story 21.24b). How to choose a second node that is someone else's: [`second-node.md`](operations/second-node.md) (Story 21.32).
4. **What neither can show.** A lie both nodes repeat; a chain a node invented that is consistent with itself, or a chain with more work than the honest one, since no work is checked; and the metadata of the user's requests to their own node, which section 7's privacy statement lists.

**A founder checkpoint (Story 21.31, D-837 item 8, D-915; 2026-12-11) `[CANDIDATE]`.** The wallet holds the newest founder checkpoint it has seen (from its node's read-only route `GetAgcFounderCheckpoint` or a file the user gives), checks its hybrid signature against the founder key compiled into it, and holds the chain it scans to it: a chain whose block at the checkpoint's height is another is refused, and so is a reorganisation below it. On MainNet and TestNet the founder key's SLH-DSA half is a placeholder until Story 23.8, so the wallet says none is held and none can be made yet; on LocalNet the key is published and the wallet says so. It binds only a checkpoint taken while the wallet's scanned tip and the checkpoint's block are both below block 7,650,100 (`R_b`; the wallet cannot see `R_a`). ⚠️ "This wallet checks no proof of work: a stolen founder key could vouch for an invented chain, and this wallet would call it vouched for." `docs/wallet/wallet-ux.md` section 6.7b has the whole statement.

The record of what is built is the matrix an internal security record (not published), whose section 5 sentence is brought up to date there.

## 7b. How a node chooses and judges its peers, and what it depends on (Story 20.26, D-834) `[CANDIDATE]`

**The rule is Epic 20's (D-834): count what this node did, never what a peer says.** An identity costs nothing, so each defence below is keyed by something a peer cannot make for free: the address range a connection comes from, the direction of the connection (did this node dial it), or work this node has checked itself. This section states that policy and the dependence that the benchmark's category AGC-09 asks to be stated. It is node policy: no wire format, validity rule or constant of [`mechanisms.md`](mechanisms.md) §2 moves. It defines no constant; each one is quoted with its file. It clears nothing (I-9).

**How each claim is marked.**
- **[measured]**: a result file with its date and commit. All measured figures come from one operator's machines, mostly on loopback. Four of the runs cited were made on a commit plus uncommitted files, and the result file says so: the seed leg (`8a458d86` plus seven node files), Story 20.22a (`637784d8` plus its scripts; no node file), Story 20.22b (`6ca3eb03` plus its scripts and one test module) and Story 16.17 (`77690d05` plus 13 node files). Story 20.22a and Story 20.22b ran each leg once, so a range quoted from them spans different legs, not repeated trials.
- **[by test]**: a named test whose run is recorded in its story's close. Every story cited here ran its named tests before 2026-12-09, except where *run owed* is written.
- **[by reading]**: a file and line that was read, not run.

1. **Identities are free.** A node id is a hash of a public key (`node/comms/core/src/peer_manager/node_id.rs`, `NodeId::from_key`), so it costs nothing to make. Nothing a peer says about itself counts as standing: not its addresses, its tip or its work [by reading]. The only standing a peer can earn is *proven* (Story 20.5):
   - It is earned only when this node applied at least one block the peer delivered in a sync. A copied header, or one already in the verified cache, earns none [by test: `story_20_5_replaying_the_next_header_gains_no_standing_when_one_block_behind`].
   - It lasts `PROVEN_STANDING_PERIOD` after it was last earned: two hours, the long ban period (`node/base_layer/core/src/agc_service/proven_ledger.rs:23`). It can end sooner: the ledger holds at most `PROVEN_LEDGER_CAPACITY` = 1,024 inbound entries, least recently used out (`proven_ledger.rs:12, :26`) [by reading].
   - At most `PROVEN_PEERS_PER_ADDRESS_RANGE` = 4 proven inbound identities of one range hold the exemption from the address limits at once (`node/applications/agc_node/src/agc_peer_sync.rs:197`) [by test: `story_20_5_few_proven_peers_of_one_address_range_hold_the_session_exemption`].
   - Copying the next honest block, not only its header, still earns standing (DW-1379, open).

2. **What is counted by address range.** Unless a line says otherwise, a range is the IPv4 /16 or IPv6 /32 that `pool_address_group` reads (`node/comms/core/src/connection_manager/listener.rs:459`). Loopback is exempt from every limit below, except that, when `p2p.tor_forwarder_loopback` is set, loopback inbound becomes one counted group for the listener, RPC and proven-cap limits that item 7 lists. The operator's `listener_per_ip_exempt_cidrs` lift the listener's and the RPC server's limits (`node/comms/core/src/protocol/rpc/server/mod.rs:283-285`); the outbound pool reads its own list, `dht.pool_group_exempt_cidrs`, which the operator is asked to set to the same ranges (`node/comms/dht/src/config.rs:139-144`). `listener_per_ip_exempt_cidrs` also lifts the sync gate's turn per range for a peer on a listed address, and with it the gate's reading of that range's penalty (`stranger_range` in `node/applications/agc_node/src/agc_peer_sync.rs`) [by test: `an_exempt_address_is_not_held_to_its_ranges_turn`]. The penalty itself is still counted with no exemption (`penalisable_range` in `node/applications/agc_node/src/agc_range_penalty.rs`), so a ban of a listed peer counts against its range [by reading].
   - **The outbound pool** (Stories 18.9 and 20.3): at most `max_pool_peers_per_address_group` = 3 peers a range and `max_pool_onion_peers` = 2 onion peers (`node/comms/dht/src/config.rs:301-302`). The cap counts every address the dialer would try, and a DNS name by the addresses it resolves to [by test: `story_20_3_twelve_names_that_resolve_to_one_machine_take_at_most_the_cap`].
   - **The inbound listener:**
     - 500 places in all (`DEFAULT_MAX_INBOUND_CONNECTIONS`, `node/comms/core/src/connection_manager/manager.rs:204`).
     - 32 connections per IPv4 address or IPv6 /64, and 4 handshakes in flight from one source (`manager.rs:263-265`).
     - Story 20.18 added a range cap of `INBOUND_RANGE_CAP_ADDRESSES` x 32 = 64 per /24 or /48 (`listener.rs:137`), and a handshake bucket per source that holds `HANDSHAKE_RATE_BURST` = 32 and refills one every 2 s (`listener.rs:142-151`) [by test: `story_20_18_`].
     - Two runs read red against the listener (item 8). In one (DW-1769), 16 addresses, two in each of eight /24s of one /16, held all 500 places: two addresses of 32 each make exactly the /24 cap of 64, so neither cap refused them, and 8 ranges were enough.
     - Since then one /16 (IPv6: one /32) holds at most a quarter of the inbound places and of the handshake slots: 125 of the 500 and 25 of the 100 (`INBOUND_NETWORK_SHARE`, `listener.rs`) [by test: `dw_1768_`, `dw_1769_`]. An attacker now needs four such networks. It raises the price of the attack and does not end it.
   - **RPC sessions** (Story 18.7): 100 in all, of which 30 are reserved for peers the node dialled or proven peers, and 8 per address (`node/base_layer/p2p/src/config.rs:304-308`) [by reading]. One /16 (IPv6: one /32) holds at most a quarter of the other 70, so 17 [by test: `dw_1769_one_network_cannot_take_every_general_session`]. The run that asked for this: 16 addresses of one network, held to 125 of the 500 inbound places, still took all 70 sessions, and three honest peers of another network were refused (2026-12-23, at `920cb748`, before the change; item 8). The 32 handshakes in progress follow the same two rules: 8 are kept for those chosen peers, and one network holds at most 6 of the other 24 [by test: `dw_2045_`]. Peers whose connection the server cannot read count together as one network, `0.0.0.0` (`UNKNOWN_SOURCE`, `listener.rs`) [by test: `dw_1126_`].
   - **Sync streams** (Stories 18.8, 15.3 and 20.12b) (`node/base_layer/core/src/base_node/sync/agc_sync/push_slots.rs`):
     - `MAX_CONCURRENT_STREAMS` = 16 for the whole node, and at most `MAX_STREAMS_PER_ADDRESS` = 4 from one source [by reading].
     - The serving budget is `SERVING_WINDOW_BYTES`, 1 GiB a minute [by reading].
     - `RESERVED_CHOSEN_STREAMS` = 4 stream places, and a quarter of the bytes, are kept from strangers [by test: `story_20_12b_a_reader_taking_one_item_per_59_s_from_four_address_ranges_keeps_all_sixteen_places`; measured: stream-pin and stream-drip pass on the address network, with no independent red control (DW-1756), item 8].
     - Of the strangers' 12 places, the first 6 are for any network. Each of the other 6 goes to a network (IPv4 /16, IPv6 /32) that holds no stream, and that had none cut for slowness in the last `STREAM_CUT_WAIT` [by test: `dw_1497_`]. A network that must wait is told "retry later". The bounds: one address holds 4 places and leaves its network 2; two addresses can hold the first 6 and make the rest of their own /16 wait; seven networks that keep to the rate floor can hold all 12.
   - **Block pushes** (Story 20.12a): one range may make `FREE_PUSHES_PER_RANGE` = 96 pushes a minute that add nothing. One push slot is kept that no stranger may take (`push_slots.rs:30-43`) [by test: `story_20_12a_two_identities_looping_already_known_pushes_do_not_keep_an_honest_push_out`].
   - **Relayed payments** (DW-1073): the budget for checking proofs (`node/base_layer/core/src/agc_service/junk_defence.rs`) keeps half for peers with a payment history. Of the other half, strangers may lose at most `STRANGER_PROOFS_PER_SEC` = 26 failed proofs a second and `STRANGER_PROOF_BURST` = 52 at once; the rest is for peers this node dialled or its operator named. While fewer than half of the 52 are left, a range that has sent `STRANGER_PROOFS_PER_RANGE` = 16 failed proofs in its minute waits [by test: `dw_1073_`]. The strangers' rate is about 98 ranges' worth, so the limit bounds a flood from fewer; a stranger with no history shares its own range's part. Loopback inbound, a Tor forwarder's peers included, has no range: only the 26 and the 52 hold there, not the bound by range.
   - **The sync gate** (Story 20.10): strangers get one turn per range every `STRANGER_RANGE_INTERVAL`, 60 s (`node/applications/agc_node/src/agc_sync_gate.rs`) [by reading; by test: `k_ids_cannot_chain_the_gate_past_a_stated_bound`]. After its turn a range goes to the back of the queue, so a stranger waits for the turn in progress and at most one turn of each range that came before it [by test: `a_stranger_waits_for_one_turn_of_each_other_range_and_not_for_each_identity`].
   - **Penalties:** the penalty a ban carries to its range (item 5).
   - **Tor:** item 7.

3. **The pool, the tables and the anchors.**
   - **The pool** is 12 peers (`num_neighbouring_nodes` 6 plus `num_random_nodes` 6, `node/comms/dht/src/config.rs:205-206`) [by reading]. Only a peer on a connection this node dialled enters it. A peer that connected in is served but never pooled (`node/comms/dht/src/connectivity/mod.rs:28`), and the recovery floor counts outbound connections only (`node/comms/core/src/connectivity/manager.rs:691-693`, Story 20.1) [by test: `inbound_connections_never_enter_the_outbound_pool`, `story_20_1_the_recovery_floor_counts_outbound_connections_only`].
   - **The seeds** (Story 27.3; `redial_seeds` in `node/comms/core/src/connectivity/manager.rs`). For dialling, only a connection this node dialled counts as having reached a seed. Until it has one, and afterwards while it has fewer outbound connections than the recovery floor, the node dials each seed that is not connected. After a dial the seed waits 1, 2 and 4 pool refreshes, then ten minutes' worth, each time with a random part of up to half as much again added (at the default two-minute refresh, 16 minutes at most). Until a seed is reached the node dials at most one a refresh, the least tried first and in random order among equals. Inbound connections change none of this. A seed connection that is the node's only outbound one is not closed for its age. The reach is forgotten when no outbound connection is left [by test: `story_27_3_`].
     - **The schedule starts again only after a connection that lasted** `seed_redial_reset_age`, 5 minutes (`node/comms/core/src/connectivity/config.rs`). A seed that accepts and soon drops connections is then dialled like one that is down. This protects a seed that is struggling after a restart; a healthy seed that restarts is still dialled at each node's next refresh, since the earlier connection had lasted [by test: `story_27_3_a_seed_that_drops_us_soon_keeps_its_backoff`].
     - **A seed reached late is asked for peers.** The node asks the seeds again when a seed is connected, in either direction, while it has fewer outbound connections than the recovery floor (`SeedStrapRetry`, `node/comms/dht/src/network_discovery/state_machine.rs`). It does so at most once in ten minutes, and not within ten minutes of an answer that left it a usable peer that is not a seed. This covers a seed that was down at start, a restart with a table of peers that are gone, and a long outage [by test: `story_27_3_a_seed_reached_after_a_failed_seed_strap_is_asked_for_peers`, `story_27_3_a_node_restarted_with_dead_peers_asks_a_seed_it_reaches`, `story_27_3_after_a_long_outage_a_seed_reached_is_asked_again`, `story_27_3_a_seed_that_gives_nothing_is_asked_at_most_once_in_ten_minutes`].
     - **Load on a seed that is down, or that accepts and soon drops:** at the default refresh the redial schedule makes at most 8 dials from one node in the first hour and 6 an hour after it; the random part and the one-a-refresh rule only lower that [by test: `story_27_3_a_seed_that_is_down_is_dialled_on_a_schedule_strangers_cannot_move`]. The peer pool may dial the same seed too, under its own doubling backoff of 30 s to 10 minutes (`DIAL_BACKOFF_BASE`, `DIAL_BACKOFF_MAX`, `node/comms/dht/src/connectivity/mod.rs`): at most 10 in the first hour and 6 after [by reading]. While another seed is connected, asking again adds at most 7 in the first hour and 6 an hour after. A thousand newcomers therefore make at most about 25,000 dials to one such seed in the first hour (7 a second) and 18,000 an hour after (5 a second), plus one first-contact sync attempt at each start [by reading].
     - **Load on a healthy seed from a node that stays below the floor:** an old seed connection is closed after `max_seed_peer_age`, 15 minutes, when another outbound one exists, and dialled again, about 4 times an hour; asking for peers adds at most 6 an hour. Asking uses a connection that is already up and leaves it up; only one opened for the question is closed after it [by test: `story_27_3_a_connection_already_up_survives_a_rerun`, `story_27_3_a_connection_seed_strap_opened_is_closed`].
   - **"Seen"** means this node dialled the row and it answered. An inbound handshake marks nothing seen, and the rows one source can add are capped (Story 20.2) [by test: `inbound_handshake_does_not_mark_claimed_addresses_seen`].
   - **The two tables** (`node/comms/core/src/peer_manager/address_tables.rs:37-64`, Story 20.15b). The pool draws from "tried" (peers this node dialled that answered: 32 buckets of 8, at most 2 buckets for one range) and "new" (every other row: 64 buckets of 16, at most 8 buckets for one source range). Rows are placed by a keyed hash and drawn by range, not by row. An attacker holding R ranges, against H honest ones, gets a share of draws bounded by R/(R+H) [by test: `story_20_15b_the_attackers_share_of_the_pool_is_at_most_linear_in_its_ranges_and_flat_in_rows_and_identities`]. That bound does not hold today: rows are grouped by the range they claim, and Story 20.22b's simulated day read 0.202 against a bound of 0.024 at R = 1 (DW-1454, open) [by test: the simulated day in the test module of `address_tables.rs`, run 2026-12-07 at Story 20.22b's close, `1dd34813`; a simulation, not a live leg].
   - **Anchors** (`node/applications/agc_node/src/agc_anchors.rs:52-60`, Story 20.15a). An anchor is a peer this node dialled that stayed connected for `MIN_UPTIME` (10 minutes) [by reading]. Anchors are ranked first by proven standing. Up to `MAX_ANCHORS` = 4 are kept in `agc_anchors.dat` and dialled first after a restart [by test: `story_20_15a_anchors_are_dialled_first_and_an_inbound_flood_takes_none_of_their_places`]. The ranking puts proven peers first, then the oldest, with no limit by address range (`agc_anchors.rs:81-86`). Copying the next block still earns standing (DW-1379), so attacker peers in the outbound pool that are proven, and older than every proven honest peer there, take all four anchors from as few as two ranges and keep them across a restart [by reading; no test or leg shows it].
   - **Pinned peers** (`node/applications/agc_node/src/agc_pinned.rs`, Story 20.16, [`eclipse-runbook.md`](operations/eclipse-runbook.md) §2). An operator may pin up to 8 peers (`MAX_PINNED_PEERS`, `node/comms/core/src/peer_manager/manager.rs:108`). A pinned peer is always redialled, sits outside the twelve, and is never banned at the connection layer. With `connect_only` set, the node talks to its pinned peers alone [by test: `story_20_16_`].
   - **What the operator sees** (Story 20.25: `node/applications/agc_node/src/eclipse_view.rs` and `alerts.rs`, [`eclipse-runbook.md`](operations/eclipse-runbook.md) §4): inbound against outbound connections, the number of distinct addresses and ranges, and four eclipse alerts [by test: `story_20_25_`].

4. **The sync gate.** One peer at a time syncs this node.
   - **Who goes first.** A waiter belongs to one of four classes. From lowest to highest: `Penalised` (a new inbound stranger from a penalised range), `Inbound`, `Dialed`, `Proven` (`agc_sync_gate.rs:202`). Ties are broken by arrival, never by the size of a claim [by test: `same_slot_tie_does_not_favour_the_larger_claim`].
   - **When a holder loses the gate.**
     - A holder with no verified progress after `ZERO_WORK_LIMIT` (15 s, `:55`) loses the gate and is boxed.
     - A sync ends at its ceiling, `sync_ceiling` (`:68`): 5 s for each block above the fork it found, plus 30 s. The declared length is clamped to between 1 and `MAX_AGC_SYNC_HEADERS` (= `MAX_BRANCH_LEN` = 1,440), so a ceiling is always between 35 s (one block) and 7,230 s (Story 20.11) [by test: `story_20_11_a_claim_one_block_ahead_above_1440_gets_a_ceiling_near_35s`].
     - Before the ceiling, each lane is held to a pace floor (Stories 18.8 and 20.11).
     - Only new work buys time. A header and the body under it are new once in a sync, however many rounds show them. They are known by the header's mining hash, so other bytes around the same proof of work are no new header. What is sent again still counts for the pace floor, which asks how fast a peer sends. This node's own headers earn nothing. A round leaves to the ceiling only the time of the blocks it showed for the first time [by test: `dw_2423_a_few_headers_shown_again_do_not_lengthen_the_ceiling`, `dw_2423_a_split_answered_too_low_earns_nothing_for_this_nodes_own_headers`].
     - A sync that waits for its peer for `NOTHING_NEW_LIMIT` (350 s, the ceiling of one batch) without new work, in headers or bodies, ends, and the peer is set aside for the short period (240 s by default): not a ban, no score, and a restart forgets it. Each new header, body or full piece takes 5 s off that time, and this node's own work, checking a block or weighing and switching to a branch, is not in it [by test: `dw_2423_headers_shown_again_do_not_keep_the_gate`, `dw_2423_bodies_served_again_under_a_long_ceiling_do_not_keep_the_gate`, `a_peer_is_not_set_aside_for_the_time_this_node_checks_its_blocks`, `a_peer_is_not_set_aside_for_the_time_this_node_weighs_its_branch`]. The bodies of one answer count when the answer is complete, so an answer that takes longer than 350 s ends the sync, whatever its pace. So an honest peer whose chain is replaced has about 350 s to send again what this node already saw: 1,440 headers at up to about 243 ms each, or 70 blocks at 5 s each. A slower one is set aside and asked again. A peer that keeps bringing new headers or bodies can still hold the gate to the ceiling.
     - A piece counts only when it is full, and only provisionally until its block matches its header (Story 20.4) [by test: `junk_pieces_do_not_keep_the_gate`].
   - **The stated bound** (`:173-186`, Story 20.10). A peer this node dialled, and that keeps asking, is granted the gate within `DIALLED_PERIOD + d x (turn + WAITER_TTL) + WAITER_TTL`, however many hostile identities there are. `DIALLED_PERIOD` is 120 s, `WAITER_TTL` is 32 s, `d` is the number of dialled peers waiting, and `turn` is the longest hold of one grant. The bound assumes what `:180-183` states:
     - The peer asks at least once every `WAITER_TTL`, and stays connected and heavier.
     - `d` counts only peers this node dialled, at most `MAX_DIALLED_WAITERS` (16) for `DIALLED_GRANT_BOUND`. Nothing in the gate enforces that limit (DW-1434, open).
     - `turn` is at most `MAX_TURN` (7,230 s): a sync that keeps delivering verified work.
   - **The bound evaluated.** For one dialled peer and a 46 s holder turn (the turn Story 20.22a's legs were judged by), it is 230 s. That is the time to be granted the gate; Story 20.22a judged the time to hold the honest block, so its bounds add a 10 s tip answer and the sync's own ceiling: 230 + 10 + 35 = 275 s for one block, and 230 + 10 + 55 = 295 s for five (`testnet/results/story-20-22/RESULTS.md`). In the worst case, `DIALLED_GRANT_BOUND`, it is about 32 hours. [by reading; by test: `story_20_10_two_proven_identities_taking_turns_do_not_starve_a_dialled_unproven_waiter`, `k_ids_cannot_chain_the_gate_past_a_stated_bound`. These tests run with one dialled waiter only (DW-1440).]

5. **Bans, boxes and penalties.**
   - **Bans are by identity** (`node/base_layer/core/src/agc_service/ban_policy.rs:47-65`, `FaultClass`):
     - two hours (`DEFAULT_BAN_PERIOD`) for a protocol violation: bad proof of work, junk, a claim not met, malformed items;
     - 240 s (`DEFAULT_SHORT_BAN_PERIOD`) for a stalled stream or bad pieces.
   - **Never a ban** (`FaultClass::term`, `FaultClass::of_sync_error`) [by reading]: a tip that is not heavier, a tip on another valid fork, a refusal that depends on the clock, a limit of this node's own, a seed not admitted, a spent budget, a pruned peer (`PrunedBelow`), a transport error.
   - **Boxes.** A peer that loses the gate with no verified work is boxed (`NotHeavierBox`, `agc_sync_gate.rs:211`): its claims read "not heavier" until the box ends. A box is not a ban. A holder with no verified progress after `ZERO_WORK_LIMIT`, or one under the pace floor, is boxed for the long ban period (2 h by default); a sync that ends with no verified work and its claim unmet, or with an unnamed fault, is boxed for the short one (240 s by default). So is a peer whose branch forks deeper than this node can rewind, even when all its headers were good (DW-1095) (`node/applications/agc_node/src/agc_peer_sync.rs:662-664, :840-853, :887-890`) [by reading].
     - An honest slow peer is released when it proves work (Story 20.13) [by test: `story_20_13_an_honest_header_download_over_15s_is_boxed_before_the_fix_and_is_not_after`; measured: the loopback leg `serve-thin`, `testnet/results/story-20-13/`, read red with the fix reverted].
     - A liar that hangs up is boxed for the short period (Story 20.4) [by test: `story_20_4_a_liar_that_hangs_up_is_boxed_for_the_short_period_and_never_banned`].
     - An honest server that answers "retry later" because its serving budget is spent was boxed for the same 240 s, even a pinned one (DW-1770, which read red in a run: item 8). When the answer comes within 5 s, the box is now 30 s [by test: `dw_1770_`].
   - **Range penalties** (`node/applications/agc_node/src/agc_range_penalty.rs:65-82`, Story 20.19). Each ban also adds units to the range of the banned peer's connection:
     - a long ban adds 4 units and a short ban adds 1;
     - one unit decays every `UNIT_DECAY` (6 h);
     - a range is penalised at `PENALTY_THRESHOLD` = 2 units, and holds at most `MAX_UNITS` = 16;
     - the table holds at most `MAX_RANGES_PENALISED` = 1,024 ranges. When it is full of live penalties, a new range is recorded only if its units are strictly more than the lowest live score, which it then replaces; otherwise the ban is not counted against its range (`agc_range_penalty.rs:166-176`) [by reading].

     New identities from a penalised range wait as `Penalised`, behind every other stranger, and are never refused [by test: `story_20_19_a_banned_identity_returning_on_the_same_range_is_a_lowest_class_stranger`]. The range is a /16, coarser than the /24 the story named (DW-1466). An attacker can therefore lower the honest newcomers of its own range on purpose (`docs/design.md` §9, the Story 20.19 paragraph).

6. **What survives a restart.**
   - **Kept, with the time each entry has left** (the time the node was down counts as time passed). The proven ledger, AGC's own bans, the `NotHeavier` boxes (but not the box of a peer that showed a branch deeper than this node can rewind: a repair or a resync makes it the peer to ask) and the range penalties are kept in `agc_standing.dat`, which is checked every `SAVE_INTERVAL` (60 s) and rewritten only when its set of rows has changed (see Losses) (`node/applications/agc_node/src/agc_standing.rs:3-19, :77`, Stories 20.14 and 20.19) [by test: `restart_does_not_hand_the_gate_to_strangers`]. The time down is read from the wall clock (`now - saved at`, `agc_standing.rs:238-239`): a clock that went back counts as no time, and a clock set forward counts as time passed, so a large forward jump expires every row at once. A file that is corrupt, foreign, over-long or a symlink is refused by name and the node starts with none of these tables (`agc_standing.rs:22-31`) [by reading]. A range keeps its score less one unit for each whole `UNIT_DECAY` the node was down; the part of a step already run when the file was written is lost, because a restored range starts its step again (`agc_range_penalty.rs:213-223`), so a node restarted more often than every 6 h decays its range penalties more slowly than one that runs on [by reading].
   - **Also kept:** the anchors (item 3), and the peer database. The tried and new tables are rebuilt from the peer database at start (`address_tables.rs`). The comms layer's own ban is a column of that database (`banned_until`, `node/comms/core/src/peer_manager/storage/schema.rs:20`), so it is kept by wall clock, but it is not reconciled with AGC's ledger (DW-415, open) [by reading].
   - **Not kept:**
     - The seed credits (`agc_standing.rs:11`). Keeping them would mean editing a consensus-path file (`toolchain/consensus_paths.txt`) and keeping, on disk, state an attacker can grow (I-10). What a restart gives away is small: at most `SEED_BUCKET_BURST` (2) RandomX builds for strangers, then one every `SEED_REFILL` (90 s), and a dialled peer has its own allowance, `SEED_DIALLED_BURST` (2) (`node/base_layer/core/src/chain_storage/agc_state/pow_gate.rs:30-45`, Story 19.5) [by reading]. This is an accepted limit (DW-612).
     - The verified-header cache and the connected pool.
   - **Losses.** A SIGKILL loses everything written since the file last changed, which can be far more than 60 s. The file is rewritten only when the set of rows changes (`agc_standing.rs:304-308`), and renewing a peer that is already proven (`proven_ledger.rs`, `record`) does not change that set. So a peer that kept earning standing for hours is restored with the time it had at the last write, and its standing may already have run out. The code's own comment (`agc_standing.rs:76`) says a restart loses at most `SAVE_INTERVAL`. A graceful stop writes the file whole [by reading]. Standing restored after a host reboot can be dropped, which fails toward treating the peer as a stranger (DW-1443, open): the restored age is subtracted from the process's monotonic clock, which starts again near zero after a reboot, and the subtraction fails (`proven_ledger.rs`, `restore_aged`) [by reading; the unit tests use paused time and cannot show it].
   - **The restart runs** [measured 2026-12-24, `testnet/results/story-20-23/`, commit `95c1439c`, ten nodes on one server, loopback or one bridge]. The legs re-run every attack of Stories 20.22a and 20.22b with the victim SIGKILLed and restarted under attack. All 15 read pass on the restart clauses. Three of the attack tools inside them did not: `stream-pin` and `serve-drain` read fail and `junk-pieces` read invalid (the honest block took 36.0 s under attack, 1.8 s with none). For the first two the likely cause is the restart itself [by reading]; Story 27.5 runs them without one (that folder's `README.md`).
   - **Time to be served again** [measured, the same files]. A block mined while the node was down was held 3.0 to 35.0 s after the restart. A block mined later was held 1.0 to 8.1 s after it was mined. Each restarted node restored its standing with one proven peer; the ten address-network legs also read their anchor. No leg saved a ban before the kill, so restoring a ban was not shown.

7. **Seeds and Tor.**
   - **Seeds.** AGC names no seed: `peer_seeds` and `dns_seeds` are empty in every build and preset (`node/common/config/presets/b_peer_seeds.toml`). Who runs a seed is the founder's to name (epics.md story 20.27b, DW-1069), and this section names no operator.
     - A DNS seed's answer must pass DNSSEC by default (Story 20.27a, [`eclipse-runbook.md`](operations/eclipse-runbook.md) §6) [by test: `story_20_27a_`].
     - With one hostile seed beside an honest one, a fresh node reached the tip in 144 to 227 s. With every seed hostile, it never did [measured: `testnet/results/story-20-27a/seed-leg.json`, 2026-12-07, at `8a458d86` plus seven uncommitted node files; three samples a case, on the ten-node address network].
   - **Tor.** A default build has no Tor and refuses a Tor transport (Story 22.18, D-853, [`tor-research-note.md`](research/tor-research-note.md)).
     - A local Tor daemon forwards its onion peers from 127.0.0.1, which every address-keyed limit exempts.
     - On a node put behind such a daemon (the opt-in `libtor` build, or set up by hand), the setting `p2p.tor_forwarder_loopback` (default off) puts all loopback inbound connections in one group, with these limits (`listener.rs:399-407`, Story 20.28) [by test: `story_20_28_loopback_is_counted_in_the_tor_group_only_when_set`; no Tor daemon has ever been run]:
       - `TOR_GROUP_MAX_INBOUND_CONNECTIONS` = 8 connections;
       - `TOR_GROUP_MAX_INBOUND_HANDSHAKES` = 2 handshakes;
       - `TOR_GROUP_MAX_SESSIONS` = 8 RPC sessions;
       - the onion range (`PoolAddressGroup::Onion`) for the proven cap: the whole group shares that one range's `PROVEN_PEERS_PER_ADDRESS_RANGE` = 4 places, as any range does.
     - This is Story 20.28's answer. Two gaps remain. The gate's range turn, the range penalty, the range bound on relayed payments (item 2) and the operator's view still read a loopback peer as having no range (DW-1472). One hostile onion client can fill the group of 8.

8. **What a node depends on.**
   - **The statement.** A node needs at least one honest peer, on the heaviest chain, that it can reach and that it dialled itself, from its tables, an anchor, a pinned peer or a seed. A node far behind also needs one honest archive (a peer that still keeps the blocks it is missing). Any node that must sync needs that peer to have a free place in its serving budget. Unless the serving peer dialled it, has it as proven within the per-range limit, or pinned it, the syncing node is a stranger there. Strangers together may hold twelve of the sixteen stream places and three quarters of a window's serving bytes (`RESERVED_CHOSEN_STREAMS` and `RESERVED_CHOSEN_SERVING_BYTES`, `node/base_layer/core/src/base_node/sync/agc_sync/push_slots.rs`) [by reading]. One network may hold at most six of those twelve places, and the other six go one each to networks that hold none (`ServingBudget::open_places`, item 2) [by test: `dw_1497_`]. When strangers spend that budget, the node told "retry later" boxes the peer as not heavier for the short ban period (240 s by default, `agc_peer_sync.rs:662`), and the bound of item 4 starts again after each box [measured: Story 20.22b, DW-1770, below; only the stream places were drained, the byte budget never was (DW-1771)].
   - **Not every honest peer is an archive.** A node that prunes cannot serve a peer below its pruning floor. The home preset prunes by default (`prune_proofs = true`, `node/common/config/presets/c_base_node_b_non_mining_allow_methods.toml`, Story 16.27). A node finds an archive only through the gate's order. The count of full-block peers in its status line is advisory and nothing reads it (`node/applications/agc_node/src/archive_census.rs:9-12`) [by reading].
   - **The honest peer need not already be proven.** After `DIALLED_PERIOD`, a waiter the node dialled is served ahead of every class (item 4).
   - **Only before the rewind cap.** One honest dialled peer rescues a node only while the hostile branch it follows is no deeper than the rewind cap (`MAX_REWIND_DEPTH` = 1,440 blocks). Past it, the node cannot rewind to the honest chain without a human (item 9).
   - **A fresh default node meets none of this today.** With no anchors, no pinned peer and no named seed, it has no peer it dialled, so it cannot meet this statement until a seed is named (epics.md story 20.27b) or its operator names peers [by reading: `node/common/config/presets/b_peer_seeds.toml`].
   - **Finding the archive is untested.** No test or run yet shows a far-behind node finding the one honest archive among pruned honest peers. Story 20.23's leg `one-honest-archive` ran on 2026-12-24: a new node, 1,500 blocks behind, with one honest archive among seven hostile seeds, reached the honest tip 193.5 s after the honest node was reachable (`testnet/results/story-20-23/one-honest-archive.json`, commit `52628695`). The other seven were hostile, not pruned honest peers.

   **With such a peer:**
   - **[by reading]** While it keeps a free serving place (the statement), it is granted the gate within the bound of item 4: 230 s for one dialled peer with the 46 s holder turn that Story 20.22a used. In the worst case the bound allows (16 dialled waiters, each holding a full 1,440-block sync), it is about 32 hours, and that case rests on a limit of 16 dialled waiters that nothing enforces (DW-1434, item 4). Under a sustained drain of its serving budget, the bound starts again after each box and gives no limit.
   - **[measured: Story 20.22a]** (`testnet/results/story-20-22/RESULTS.md`, 2026-12-07, server, at `637784d8` plus the story's uncommitted scripts, one sample a leg). The dialled honest peer's block arrived:
     - in 0.33 to 0.36 s on the four legs on the address network (16 hostile identities from 4 addresses in one /16; bound 275 s);
     - in 2.2 to 12.8 s on the three valid gate legs on loopback (tip-flood, header-replay, gate-chain; 10 identities from one address; bound 295 s). The two invalid legs read 1.67 s (push-squat) and 35.52 s (junk-pieces); they are not counted as evidence.

     The limits of that run:
     - Of the nine legs, 7 pass and 2 read invalid (push-squat and junk-pieces: their red control did not read red, DW-1754).
     - The four passes on the address network have no independent red control (DW-1756).
     - The five gate legs ran on loopback only, where every address limit is exempt (DW-1753).
     - Gate chaining was not run with churn (DW-1752).
   - **[measured: Story 20.22b]** (`testnet/results/story-20-22/connection-legs.md`, 2026-12-07, at `6ca3eb03` plus uncommitted scripts and one test module; not a ten-node run). Three legs pass and three read red against the node:
     - Slow handshakes held from 30 addresses kept an honest newcomer from syncing within 200 s (DW-1768). Since then one address network holds at most a quarter of the handshake slots, so this takes four networks [by test: `dw_1768_`]. Repeated 2026-12-23: the newcomer synced in 8.1 s, against 7.9 s with no attack [measured: `testnet/results/story-20-22/2026-12-23/README.md`].
     - 16 addresses held all 500 inbound places and kept every other inbound peer out (DW-1769). One address network now holds at most a quarter of the places, so this takes four networks as well [by test: `dw_1769_`]. Repeated 2026-12-23, that alone was not enough: the attacker still took every session that is not reserved. With one network held to a quarter of those too, the newcomer synced in 8.0 s and all three honest probes were served [measured: the same file].
     - An honest server that answered "retry later" was boxed for 240 s, even as the only pinned peer (DW-1770). The box is now 30 s (item 5). Repeated 2026-12-23, the leg is invalid: the pinned newcomer's first block came after 53.9 s (24.4 to 50.2 s with no attack), but the comparison peer was not held back, so the attack is not shown to have bitten.

     In the first two legs, the node that had dialled its honest peer still got the honest block, in 0.31 s and 1.35 s. Those attacks cut off a node that depends on being dialled, not a node that dials.
   - **[measured: Story 16.17]** (`testnet/results/story-16-17/eclipse_16_17-20261116T170519.json` and the files beside it, 2026-11-16, at `77690d05` with 13 uncommitted node files, eleven nodes on loopback). Against nine passive hostile peers, one honest reachable peer brought the victim to the honest tip in 8.1 to 8.2 s, and in 3.5 s with `force_sync_peers` naming it.

   **Without such a peer, an eclipsed node follows what its peers show it.**
   - **The alerts** of Story 20.25 (`no_outbound`, `range_concentrated`, `work_not_arriving`, `gate_held`), of Story 16.20 (`stale`, `cannot_follow`) and `blocks_slow` give a reason to look, not proof. Of a total eclipse whose peers claim no more work than the node has, only `stale` and `blocks_slow` can speak, and only while blocks reach the node far too slowly ([`eclipse-runbook.md`](operations/eclipse-runbook.md) §4) [by test: `story_20_25_`, `alerts_blocks_slow_`].
   - **What the operator can do:**
     - compare tips with a node they trust;
     - pin peers, or set `connect_only` (Story 20.16); a pinned peer whose serving budget is spent is left alone for 30 s (240 s before DW-1770 was fixed; item 5);
     - resync from scratch. That took 70.1 s with `force_sync_peers` naming the honest peer [measured: Story 16.17's leg b, `testnet/results/story-16-17/eclipse_16_17-20261116T170010.json`].
   - **A hostile chain from genesis.** A node fed a hostile chain from genesis, longer than the rewind cap, cannot rewind to the honest chain without a human (item 9). In Story 16.17's leg b the victim stayed on such a chain for 180.9 s, reporting `healthy`, with no warning [measured, the same file; Story 20.25's alerts did not exist yet].
   - **How soon the alerts could speak [by reading].** `stale` needs 600 s (`ALERT_STALE_SECS`) and `work_not_arriving` needs a whole 1,200 s window (`ALERT_RATE_WINDOW_SECS`, `node/applications/agc_node/src/alerts.rs:42, :61`), so neither can speak within a minute. `range_concentrated` has no wait: it speaks at once when one range holds more than half of at least `ALERT_RANGE_MIN_OUTBOUND` outbound peers (`alerts.rs:217-221`), but it is never judged on loopback, where every peer has no range, and hostile peers spread over several ranges do not trip it. The pool admits at most 3 peers a range (item 2), so one range can hold more than half only while fewer than 6 outbound peers are connected, unless pinned peers or other connections this node dialled outside the pool share that range (`eclipse_view.rs`: `outbound` counts every dialled connection). `cannot_follow` could also speak at once, and in leg b the node never reported itself stuck.
   - **[measured: Story 20.23's leg `hostile-chain-genesis`]** (`testnet/results/story-20-23/hostile-chain-genesis.json`, 2026-12-23, eleven nodes on loopback; the node's code is that of `a4e4657c`). A node fed a hostile chain from genesis raised the alert `other_history` 28.2 s after the honest chain was shown to it: "a peer holds a chain that parts from ours deeper than this node can follow: one of the two is not the network's. Compare the tip with a node you trust. If this node is on the wrong chain it stays there until you resync it from scratch". Its health line still read `healthy`. Story 16.17's run had read nothing in 180.9 s. The alert needs one honest peer that shows the other chain; with none, nothing warns.

   **What this statement does not cover.**
   - **(a) A hostile peer that behaves.** A hostile peer that earned `Proven` by delivering real blocks, and goes on delivering them at the pace floor, breaks no rule. It can hold each turn up to `MAX_TURN`, so only the bound of hours applies, not the measured seconds. No leg has measured it.
   - **(b) No dialled peer at all.** A node with no dialled peer (a first start with no seed and no anchor; no seed is named, item 7) has nothing for the bound to apply to. It hears only the peers that dial it.
   - **(c) One operator.** The evidence is one operator's: one kernel, loopback or one bridge, no latency or loss, and every attacker address in one /16. It shows agreement, not propagation or independence. Since then three of these attacks ran between two machines on one network, over four shaped links, on 2 January 2027, and every planned run passed; the table is `testnet/results/two-host/20270102-070943/table.md`. They had one operator too.
   - **(d) Runs not made.** The manual leg `eclipse-passive` of Story 20.23 has not been run. Neither have the attacks the result files mark NOT RUN: row planting, outbound eviction and credit destruction on a live network (DW-1772), and the RandomX build-bucket drain (DW-1771).

   **What changed since the AGC-09 report's sentence of 2026-11-27.** Its §5 said a node needs "at least one honest peer that it dialled itself, that it has already recorded as proven, and that is not displaced at a restart".
   - "Already recorded as proven" is no longer needed. A dialled peer is served after `DIALLED_PERIOD` whatever its class (Story 20.10), and proven now means a block applied (Story 20.5) [by test].
   - "Not displaced at a restart" is answered in code by the standing file and the anchors (Stories 20.14 and 20.15a) [by test], with two limits by reading: hostile proven peers can take the anchors (item 3), and a SIGKILL can lose renewed standing (item 6). The live restart legs passed on 2026-12-24 (item 6); they do not test either limit.
   - "That it dialled itself" still holds. A node that only accepts connections is still cut off by DW-1768 and DW-1769 when the attacker has addresses in four networks.

9. **A node that starts from genesis among enemies (DW-632).** The question goes to the room again: should a node starting from genesis require a minimum chain work, or read a checkpoint, before it follows a chain?

   **The facts.**
   - **Checkpoints are not read while extending.** A node extending its chain never reads the compiled checkpoints, whose only caller is fork choice. The node has no minimum-chain-work rule (`node/base_layer/core/src/chain_storage/agc_state/mod.rs`; DW-632) [by reading].
   - **A long enough hostile chain needs a human.** A valid low-difficulty chain fed from genesis can be longer than the rewind cap (`MAX_REWIND_DEPTH` = 1,440 blocks, `agc_state/mod.rs:154`; the ledger's "height 721" was written when the cap was 720). The node then cannot rewind to the honest chain (`RewindTooDeep`), and only a human resync recovers it ([`incident-runbook.md`](operations/incident-runbook.md) §2.2).
   - **Story 16.17's leg b** (2026-11-16) [measured, `eclipse_16_17-20261116T170010.json`]:
     - The hostile chain had 1,500 blocks and the honest one 1,520.
     - The victim stayed on the hostile chain for 180.9 s with health `healthy`, no warning and no stuck report.
     - `--repair-agc-state 0` refused to act, because the node did not consider itself stuck.
     - The resync from scratch, naming the honest peer, took 70.1 s.
   - **D-814 and the measurement.** D-814 item 4 (2026-11-14, [`decision-record.md`](decisions/decision-record.md)) kept DW-632 low because Story 16.17 shows that the manual resync "works and is loud". The leg measured two days later showed that it works and that the node was silent. Since 2026-12-23 the node is not silent: it alerts after 28.2 s (item 8).
   - **The hashrate trigger.** A minimum chain work is a frozen constant that needs real hashrate to set. D-814's trigger was "a real solver at TestNet difficulty". `agc_miner` now solves for real (Story 19.11), so far at difficulty 1. A header mined at TestNet's floor is Story 19.12's work.
   - **Story 20.23's leg** [measured 2026-12-23, `testnet/results/story-20-23/hostile-chain-genesis.json`]. It reads fail, as its plan expected (DW-1993): the victim was still on the hostile chain after 180.6 s, because it cannot rewind that far. The clause on the warning is met. The resync from scratch, naming the honest peer, took 122.9 s. The warning makes the manual way out usable; it does not make the node choose the honest chain.
   - **The ledger disagrees with itself.** DW-632 reads `severity: medium` (re-rated by Story 17.3, 2026-11-23), while its status comment says "stays low" (D-814 §4). The severity is the room's to settle.
   - **The two options.** Either one touches consensus and is therefore a separate main-machine story at P5, never built here:
     - a minimum chain work: a frozen constant set from real hashrate;
     - a founder or compiled checkpoint read by a node that is extending its chain.
   - **The ruling is not made.** The runs that were owed have been made (item 6, and the hostile leg above). The room has not ruled on DW-632, and no deferral with a trigger is recorded here. The ruling, or the deferral, goes here with its decision id and date.

**The records.** What each finding of the AGC-09 report became is in the report's §11 (an internal security record (not published)). This story's record is `testnet/results/story-20-26/README.md`.

**Bounds ported from upstream Tari (Story 20.29, DW-938) `[CANDIDATE]`.** Each has a test whose name starts `story_20_29_`; none has been exercised on a live network.

| Bound | Value | Upstream |
|---|---|---|
| Body of a Join, Discovery or DiscoveryResponse, as received | 32 KiB; a larger one is dropped before its signature is checked; no ban | #8495 |
| New peers one direct source may have stored by Join and Discovery messages | 50 an hour (upstream's value), counted per source address range (an IPv4 /16, an IPv6 /32) as the dial quota is, or per peer on a local address; no ban | #8266, #8342 |
| One peer's sync, at first contact or in a discovery round | 30 s, then the next peer; no ban | #8266, #8354 |
| A Join carried on (only with `propagate_joins`) | once per `join_cooldown_interval` per origin, only with a claim newer than the last carried on and not older than the one held; 10,000 origins remembered | #8266 |
| One first-contact peer sync | 30 s | #8266 |
| Flood counts | a copy of a message another peer delivered first counts against the wider passed-on limit. A message somebody else signed, and ciphertext for others, count against it only on a node that forwards or propagates Joins (both off by default); otherwise they are the delivering peer's own; a disconnect no longer resets a count; checked at least every 10 s; `flood_ban_max_msg_count` 1 to 1,000,000, `flood_ban_timespan` 1 s to 86,400 s | #8322 |
| `get_peers` | returns nodes only, whatever `include_clients` says | #8322 |
| Unsigned messages | the message type is part of the dedup key; unsigned Join, Discovery and DiscoveryResponse are refused | #8347 |
| RPC client | the read deadline is set once per request, so ignored stale responses do not extend it | #8261 |
| Identity claims | each distinct claim is checked and served once | #8339 |
| Peer text in logs | a rejected address is cut at 256 bytes, an unreadable seed record at 512, both cleaned | #8314, #8316 |

**The trade in the flood counts.** AGC's node ships with `enable_forwarding` off (Story 18.16), so ciphertext a node cannot read counts against the limit on the delivering peer's own messages. An operator who turns forwarding on changes two things. The node relays such ciphertext, and it counts what it receives of it against the wider passed-on limit (twelve times the own limit with the default pool), because a relay cannot be told from a peer sending junk of its own. **Upstream's budget on what a node forwards per source and per destination (#8322) is not ported**, so the receivers' two limits are then the only bound on forwarded traffic. It must be ported before anyone turns forwarding on.

**GHSA-wh7f-8p58-g7qq (a messaging queue that outlives a failed negotiation) is not reachable.** In `node/comms/core/src/protocol/messaging/outbound.rs` a failed negotiation gets one retry on a new substream (`establish`, `MAX_SEND_RETRIES` = 1); then the queue is closed, every queued message is failed and the session exits (`run_inner`, `fail_all_pending_messages`). The whole attempt is limited to 60 s (`OUTBOUND_MESSAGE_TTL`), and a queue is bounded: 500 messages; 64 MiB once established; while it is still negotiating, one 8 MiB frame of new messages, and 64 MiB over all such queues together.

## 8. Security findings in force

`[DERIVED 2026-09-18 — Jean]` **Named with the attacker, not as categories.**

| | lens | finding | status |
|---|---|---|---|
| **K-1** | takeover | **Low fees in AGC mean a small security budget.** The cheaper the chain is to run, the cheaper it is to capture. | ✅ answered by D-8's choice, with M-1…M-3 as its cost |
| **K-2** | unmasking | `(city, owed, age)` reveals amount and holding time | ✅ **accepted by the founder** (§7); 📐 *Story 24.7a, 2026-12-09: the age is private since the cutover, so the holding time is no longer published and `owed` alone is; the acceptance is history for the age*; 📐 *Story 22.30, 2026-12-11 (D-923): **K-2 AMENDED** by the room, under the K-2 block of section 7: linkage at the measured rate, counterparty tracing, the city, nothing public about the change label* |
| **K-3** | DoS | low per-tx fee × ~8 KB proof (14.6 KB when found; D-22) ⇒ cheap block-filling | ✅ per-byte fee + median width under a 2²⁹ B ceiling; **D-25** · ~~**Q-C29**~~ ✅ closed by **D-34** (`fees.md` §5.3; a fee-market simulation is still owed before Story 1.12; corrected by D-123) |
| **K-4** | purpose | any new mint to miners competes with the equal mint to cities | ⛔ **overridden by the founder (D-10)**: miners get the block reward; dilution accepted, as in Monero |
| **M-1** | takeover | **a large Monero pool can attack AGC at ~zero cost** | ✅ checkpoints (§2.3) ⚠️ **designed and built, NOT enforced on the live node until Story 4.3 (D-123)**; retirement rule **D-27/D-29**, written as a predicate in [`launch-security.md`](security/launch-security.md) Part A (D-40). ⚠️ LS-2 there: graduation measures total hashrate, not its spread; Jean's review is done (launch-security.md §C.1, JL-1 to JL-10), the founder's to close |
| **M-2** | takeover | **if fees don't cover running an AGC node, pools skip AGC** and M-1 gets cheaper, above all **at launch**, when fees are tiny | ✅ launch plan **D-28**: P2Pool first, fair launch, founders mine openly; [`launch-security.md`](security/launch-security.md) Part B adds the per-pool limit, remedy and no-pool gate `[DECIDED, D-42]` |
| **M-3** | dependency | AGC's security follows Monero's roadmap (mining algorithm, merge-mining support) | ⬜ accepted risk; watch. **Fork path built (Story 12.10):** `ConsensusConstants.pow_variant` (RandomX v1 from height 0 on every network) per AGC-height range, checked against the Monero header's `major_version`, VMs keyed by (variant, seed). **Built (D-905 question 4, Story 19.2c, 2026-12-10) `[CANDIDATE]`:** the Monero version that names RandomX v2 is a field of the per-height entry, `randomx_v2_first_major_version`, empty (`none`) at genesis on every network (the placeholder `RANDOMX_V2_FIRST_MAJOR_VERSION` = 17 is gone from the code and the genesis manifest). While it is empty **no header is refused for its `major_version`**: its work is judged under RandomX v1, and a header whose work is not v1 work (a v2-mined header) fails as bad work and its sender is banned, as for any bad work. Where an entry names a number, a header naming a variant other than the scheduled one is refused by name (`MoneroVersionRefused`) before any merge-mining check, seed budget or RandomX machine, and never banned. The number is set only from Monero's released fork code, in a release that carries a verifier for it. Monero's v2 (its open pull request 10038) is `[UNVERIFIED]`, not a released fork. **The day Monero raises its version:** if the proof of work and the formats are unchanged, merge mining continues (the node warns its operator once of a version above 16, node policy); otherwise honest blocks are refused until AGC ships a release. **Pinned end to end (Story 19.9, D-912, 2026-12-10):** at MainNet's entry with real RandomX a version-17 header is applied on v1 work and refused as bad work without it; a block mined for TestNet's merge-mining hash is refused by name; one unit of Monero work re-presented under a second RandomX key is judged on its hash under that key and refused as ordinary low work (`AchievedDifficultyTooLow`), and only a key the node has never seen, with no budget for it, is refused by name (`SeedNotAdmitted`); a coinbase output with a target tag this release does not decode is refused by name without a ban (a malformed prefix stays a Long ban); and the operator's warning of an unknown Monero version is taken only once a header's work has cleared the target (DW-2292), so headers without the work cannot fill it. **Remains:** a `randomx-rs` release with v2 (a scheduled v2 is refused by name until then) and the hard fork that ships a v2 verifier. **Procedure written (Story 19.21, 2026-12-11) `[CANDIDATE]`:** who watches Monero and P2Pool, the lead time (the shortest Monero gave in the sample, 18 days), the path for each kind of change and the release check are in [`monero-p2pool-change-procedure.md`](operations/monero-p2pool-change-procedure.md); its role slots are OPEN until the founder names the holders, so nobody is yet bound to watch. |

**Retired by D-7, and said so unprompted by Jean:** F-3 and F-4 (both needed refresh timing
to be visible to consensus) and F-5 (the surcharge charged the diaspora 4×). Refresh and
surcharge are both gone.

---

## 9. Throughput and cost at every scale

`[DERIVED 2026-09-27 from MEASURED per-transaction figures]` One payment per wallet per
month ⚠️ **(a sizing assumption, not a rule: at ten payments a month every row's wallet count is a tenth. D-36: capacity is stated in payments, the 2²⁹ B ceiling carrying 1.68 billion a month at 6,920 B (history); the on-chain design point is ~4-10 a person a month, 168M-420M people. At 778 B under today's 2²⁵ B ceiling (`BLOCK_CEILING_BYTES`, `fees.md` §9) a ceiling block holds 43,129 payments, about 1.86 billion a month at 43,200 blocks (`[DERIVED]`; `../testnet/results/story-14-10/jean.md` R6: 62.1 M a day))**; **778 bytes per transaction** (D-234: one input; `[MEASURED]` `../circuits/plonk/README.md`, test `TestLayoutIsD234`; a two-input payment is 822 B, used only when no single note can pay, so it is a fraction of payments that no usage data yet gives: the table shows 0 % two-input and the formula for any share *s* is `bytes = 778 + 44·s`; at an assumed s = 20 % that is 786.8 B and every byte column below grows 1.1 %). **One block carries 60 s of payments** (`mechanisms.md` §2, `BLOCK_TARGET`, Story 1.25; the table below is re-derived from it, the 120 s table is history); **about 1.9 ms to verify in process** (about 526/s per core, `[MEASURED]` Story 14.5, `plonk-verifier/tests/speed.rs`; the budgets use 1.95 ms). *History, before D-233 and Story 1.25: 6,920 B a transaction (D-33), 5.9 ms to verify (171/s per core, `spike-tari.md` S-3, on the Poseidon2 proof), 120-second blocks; its 1B row read 46,296 tx per block, 320 MB a block, 21 Mbit/s, ~2.3 cores, 10.5 TB/yr, and its earlier bases were ~8,392 B, ~8,352 B and ~15,008 B.*

`[DERIVED]` per row: tx/s = wallets ÷ (30 × 86,400 s) at one payment a wallet a month; tx per block = tx/s × 60; block size = tx per block × 778 B; into each node = tx/s × 778 B × 8 bit; verify cores = tx/s × 1.95 ms; state = wallets × 12 × 708 B (the pruned figure, below).

| wallets | tx/s | tx per block (60 s) | block size | into each node | verify cores | state growth (proofs pruned, **708 B a payment `[MEASURED]`**: the engine's bytes in process; the live figure is 1,111 B, below; 874 B was `[MEASURED]` on the 6,920 B layout, history) |
|---|---|---|---|---|---|---|
| 1M | 0.39 | 23 | 18 KB | 0.002 Mbit/s | ~0 | 8.5 GB/yr |
| 10M | 3.9 | 231 | 0.18 MB | 0.024 Mbit/s | 0.01 | 85 GB/yr |
| 100M | 39 | 2,315 | 1.8 MB | 0.24 Mbit/s | 0.08 | 0.85 TB/yr |
| **1B** | **386** | **23,148** | **18 MB** | **2.4 Mbit/s** | **~0.75** | **8.5 TB/yr** |

📐 **Dated note, 2026-12-09 (Story 24.7b; `[DERIVED]` from the layouts, NOT measured on a chain; the measured figures are owed: `testnet/results/story-24-7b/`).** The table above is on the retired
778 B basis. On the pair-key format a payment is **751 B (a repeat to a person, one input; 793 B with two inputs)** or **1,551 B (a first payment, one input; 1,593 B with two), which carries the 800 B handshake**
(the node prints them, `WIRE_ONE_INPUT` and `WIRE_ONE_INPUT_FIRST`). With the same formulas (tx/s = wallets ÷ (30 × 86,400 s); a block of 60 s; into each node = tx/s × bytes × 8):

| wallets | tx/s | tx per block | block, all repeats (751 B) | into each node | block, all FIRST payments (1,551 B) | into each node |
|---|---|---|---|---|---|---|
| 1M | 0.39 | 23 | 17 KB | 0.002 Mbit/s | 36 KB | 0.005 Mbit/s |
| 10M | 3.9 | 231 | 174 KB | 0.023 Mbit/s | 359 KB | 0.048 Mbit/s |
| 100M | 39 | 2,315 | 1.7 MB | 0.23 Mbit/s | 3.6 MB | 0.48 Mbit/s |
| **1B** | **386** | **23,148** | **17.4 MB** | **2.3 Mbit/s** | **35.9 MB** | **4.8 Mbit/s** |

**Jean's merchant case (every payment a first payment) is the right-hand columns, stated as it is:** it is **2.07 times** a repeat's bytes (1,551 / 751), and **at a billion wallets paying once a month a block of
all first payments is 35.9 MB, MORE than today's 2²⁵ B (33.5 MB) ceiling**; a block of all repeats is 52% of it (the ceiling carries about 1.93 billion repeats a month, or 0.93 billion first payments). In real use the
mix is what the wallet's file makes it: the first payment to a person is a first payment, and every later one a repeat (until a restore or a second device, which start over). The state column (708 B, a pruned
payment) and the verification time (1.95 ms) are NOT re-measured on the pair-key payment (its proof and its two verification keys are new): they are owed, and the rows above them keep their old basis until then. The scan cost
of the trailers (the wallet's per-handshake trial, and the scan with 0, 100 and 10,000 pairs) is measured by the story's bench, and **no ruling says what is too much** (D-901 item 6, G5).

The state column keeps **708.1 B a payment** once proofs are pruned `[MEASURED 2026-11-14, DW-803 closed; `fees.md` §9]` on the 778 B layout (the kept file is 298 B: `H(proof)` 32 + 266 B statement; 342 B for two inputs, below). The 874 B below was measured on the retired 6,920 B layout (424 B kept files + 450 B engine tables); `fees.md` §9 priced permanent state at 748 B (298 + 450) before the 708.1 B measurement, so a figure there at 748 B is not an upper bound of the live figure: the live 1,111 B below is above it. ⚠️ The paragraph that follows is the dated record of the 874 B measurement. It kept **874 B a payment** once proofs are pruned `[MEASURED 2026-10-26, Story 6.4, D-224]`: **424 B in the node's kept files** (the payment's 392 B statement and

⭐ **Live on two machines (Story 4.8 L1, 2026-11-20, DW-635 closed) `[MEASURED]`, `[CANDIDATE]`:** ten real `agc_node` (main and server, HOME shaper), 1,000 payment blocks of at least 10 real PLONK payments (10,060 payments), measured against a control run of empty blocks, per payment per node, LMDB pages in use plus kept block files: **a pruned node keeps about 1,111 B** (297.8 B kept file, equal to the 298 B above, + 813 B in LMDB pages) and **an archive node about 5,528 B** (777.6 B block file + 3,893 B of the note undo journal, a local policy no rule requires below the rewind floor). **The 708.1 B above and the live 1,111 B are both true and count different things:** 708.1 B is the engine's bytes, the live figure adds the 4 KiB-page overhead of random-key tables (nullifiers, tags) on a young chain (22,728 notes); the figure for sizing a disk is the live one. `agc_city_journal` is excluded (DW-143: payment-independent). The 708.1 B column above stays as written (the in-process figure); a node's disk planning should read 1,111 B (pruned) until a larger chain is measured. (Story 17.11, 2026-12-09: a disk is sized on the live figure, 1,111 B pruned and 5,528 B archive, both measured on the 778 B layout and not re-measured on the pair-key payment of 751 B / 793 B, DW-1689; the 874 B row is history.) Record: `../testnet/results/story-4-8/L1-kept-bytes-20261120.md`.
its 32 B `H(proof)` (Story 13.9: the id is `H(domain ‖ H(statement) ‖ H(proof))`, so statement + `H(proof)` rebuild it with no proof; D-87 §5) **plus 450 B in the engine's tables** (the note tree's cells
176, the scanner's three per-leaf tag tables 18 + 80 + 136, the nullifier row 40). `[DERIVED]` §9 had said **356 B**: a nullifier (32), two output records (2 × 152 `[MEASURED]`), the
12-byte accounting record and the fee (8), and before that 288 B `[ASSUMED]` with no itemisation. **What the 356 B left out, and why the measured figure is 2.5× larger:** (1) the
**note tree's interior cells**: two leaves a payment cost 176 B of cells, not the leaf commitments alone (a cell is a 12 B key and a 32 B hash, and a binary tree holds about two per leaf);
(2) the **three per-leaf tag tables** (234 B for two leaves) that make a wallet's view-tag scan (Story 3.2, D-17) one byte per output and are stored beside the tree; (3) the **nullifier row**
is 40 B, not 32 (the nullifier and the 8 B height it was first spent at); (4) the **commitments and the tag fields are stored twice**: once in the 392 B statement the kept files hold (the 152 B output records of the 356 B are inside it) and once in the tree's cells and the tag tables (64 B + 64 B a payment);
(5) the **32 B id**, which D-87 §5 had already counted (424 B) and §9's table had not taken in.
**How it was measured** (`cargo test --release -p tari_core --lib prune_measure -- --nocapture`, `chain_storage/agc_state/tests/story_6_4_pruning.rs`): a state over the test double `ModelCheck`
(it checks no proof, the stored bytes do not depend on one) with payments shaped like real ones (the real 6,528 B proof length, the real ciphertext lengths), 10 payments a block, **every key and value
of every engine table summed, and the size of the kept-block directory**, taken at two points 5,000 payments apart and **differenced against the same number of empty blocks** (so the per-block rows and
the epoch boundaries cancel); one machine (8 cores, 15.6 GB, other work running), 10 minutes a chain. **Two windows, never averaged.** *The first 10,000 payments* (1,000 blocks, payment 5,000 → 10,000):
**10,324 B a payment with pruning off** (engine 3,404 + files 6,920: the note tree's undo journal alone is 2,922 B a payment, the "about 2.9 KB that nothing ever deletes"), **5,051 B with it on** (engine 1,756 +
files 3,295): not a steady state, because the 720-block rewind window was still filling (the floor is 280 at block 1,000, so no journal is evicted before block 820). *A full window* (every block 10 payments,
blocks 1,300 → 1,800, floor 580 → 1,080): **874.1 B a payment** (engine 450.1 + files 424.0), the three journal tables adding 0.1 B a payment. **What a pruned node also holds, which is not per payment:** (figures of the day the window was 720 blocks; it is 1,440 since Story 1.25) the 720
blocks above the floor whole (10 payments a block is 69 KB a block, 50 MB; at 46,296 payments a block, 320 MB a block, 230 GB), and the undo journals above the floor (2,922 B a payment over the same 720
blocks). Blocks written whole and then pruned: **100,000 payments (10,000 blocks of 10) are 696.7 MB whole (6,966.5 B a payment, the block's header, coinbase and lists included) and 47.1 MB pruned (471.3 B a payment)**
(`prune_measure_100k_payments_of_kept_files`, 268 s). ⚠️ A loopback / in-memory measurement of BYTES, not bandwidth; LocalNet, not a mainnet guarantee; the engine's logical bytes (key + value), not the
LMDB file's size, which adds page overhead. **Not measured here:** the ten-node network at 1,000 blocks of 10 real proofs (see `private-testnet.md` §5.9 for what was run live).
**`fees.md` still quotes 356 B in the places it priced permanent state from it; it has not been re-derived** (the correction is 2.45×, an input to a decision that is not this story's).
⭐ **Story 14.8a (the two-input payment, the sixth list):** a pruned two-input payment keeps **342 B** in the kept files (`H(proof)` 32 + its 310 B statement; the
pruned record's version 4, `PRUNED_TWO_INPUT_BYTES`), against 298 B for a one-input payment of the 778 B layout (`H(proof)` 32 + 266), and it appends two leaves and
two nullifier rows to the engine's tables, as two one-input payments' worth of nullifiers but one payment's worth of leaves. Every block's encoding grows by 4 B (the
sixth list's count). `[DERIVED]` from the layouts, not measured on a chain.
⭐ **Story 15.2 (the stripped header, DW-107):** the pruned record is now **version 5**: its header is the **155 B** stripped header (no `pow_data`, `H(pow_data)` in its place), so a pruned block no longer carries the coinbase prefix whatever its length. `[MEASURED]` on a real directory, 1,000 empty-bodied blocks, `story_15_2_measure_disk_saved_per_pruned_block` (synthetic: the prefix bytes are sized, 44 B an extra output over the real fixture's 250 B `pow_data`, not parsed; a Linux ext4-class temp directory): the record is 255 B whatever the prefix; a pruned block saves `pow_data` less 36 B, which is **214 B** on the live regtest fixture, **2,106 B** at P2Pool main's median (43 outputs), **18,166 B** at nano's (408) and **31,146 B** at mini's (703), i.e. 0.55, 4.77 and 8.19 GB a year at a 120 s target and 1.11, 9.55 and 16.37 GB a year at 60 s (arithmetic, 365 days; the target is not frozen into the code yet, D-805). See the accepted-exception sentence in §2.6 and the I-10 row: a node with no setting keeps every block (the home-node preset prunes, Story 16.27) until 15.4 decides the built-in default.
`../bench/note_encryption/throughput.py` reproduces the table as it stood
(8,352 B, 288 B), the 8,392 B table, and the 356 B state column that preceded the measurement above ("DECIDED (D-33)"). The 1B block is 59.7% of D-25's 2²⁹ B ceiling (72.4% on the 8,392 B basis).

**State that does not grow with usage: the cities** `[DERIVED 2026-10-06, Story 5.1a]` Every row of this table is written at genesis or is a counter per city of the frozen roster, so none of it can be inflated by a miner, a spammer or a founder (**I-10, D-26**):

| table | per city | across 28,414 cities | source |
|---|---|---|---|
| roster (`city_uid`, `admission_epoch`, `zone`) | 13 B | 0.37 MB | §5.1, written once at genesis (D-16) |
| counters (`demurrage_in`, outflow, the WIPF pair, the cap's three fields) | 104 B | 2.96 MB | §5.2, §5.2a |
| **`city_key[city]`: one Ed25519 public key `[CANDIDATE]`, 32 B, written at genesis and NEVER rewritten; a re-point (`Proposed_ultimate_solution.md` C9) is a city RE-KEY signed by two keys (D-812, Story 16.24: ruled, who may do it is no longer open) whose per-city record OVERLAYS it: a 49-byte record a re-keyed city (89 B while one re-key is in force and a newer pending), plus a 37-byte reserved-key row for every key any re-key ever named, in the Foundation table; 0 B for a city never re-keyed** | **32 B** (+ 86 B per city re-keyed once) | **0.91 MB** (909,248 B), + at most 2.4 MB if every city is re-keyed once | §6.1a, D-45 item 4, D-812 |

`[BUILT 2026-10-06, Story 5.5]` The node's counters row is **101 B** (six `u128` and a 5-byte `cap_epoch`), **2.87 MB** across 28,414 cities; the WIPF pair is the 0.91 MB → 1.82 MB step and the cap's fields are the rest. Fixed by the roster, so I-10 holds. Each epoch boundary rewrites every city's row (2.87 MB) and journals each before-image for rollback (105 B a city, 2.98 MB), about 5.9 MB in that one block's batch; on a node that prunes (`prune_proofs`, Story 6.4: on in the home-node preset, off in the miner preset and with no setting) that journal is dropped once its block is below the rewind floor, in the batch of the block that moves the floor past it, so a pruning node holds at most the boundary journals of the 1,440 blocks above the floor, never the whole history; an archive node keeps them all.

The key table is the trust root of Mechanism 3 (§6.1a, §6.5a): an award and a cancellation each carry one signature, checked against the key stored for that city. It is a public key only; the 28,414 must be **distinct** (one shared key means one theft takes every treasury), a rule the genesis enforces rather than assumes. ⚠️ **Ed25519 is Story 5.1a's choice, not a recorded decision** (the spec names no scheme; it sits behind `phase1_math::SignatureScheme`, and the committed key set is a placeholder): it is fixed only when the launch key set and its hash are frozen at genesis.

**What a wallet pays to find its own notes** `[DERIVED 2026-09-27, Story 1.6, D-32]` from the `[MEASURED]` cost of scanning one output (126.7 µs at best, 185.0 µs sustained, one thread, one x86-64
laptop, `../bench/note_encryption/`). The table extrapolates it to every block at each scale: **two outputs a transaction (a payment and its change), and the coinbase and city-payout outputs of a block are not
counted.** With the view tag a wallet fetches 33 bytes an output (the 32-byte ephemeral key, needed to derive the tag, and the tag byte); without it, 88 (key and ciphertext). Neither counts the 32-byte commitment
a wallet needs for its own Merkle paths.

| wallets | outputs a block | CPU a day, with the tag (without) | download a day, with the tag (without) |
|---|---|---|---|
| 1M | 92 | 0.1–0.2 core-minutes (same) | 2.2 MB (5.8 MB) |
| 10M | 926 | 1.4–2.1 core-minutes (same) | 22 MB (59 MB) |
| 100M | 9,260 | 14–21 core-minutes (same) | 222 MB (587 MB) |
| **1B** | **92,592** | **2.3–3.4 core-hours (2.3–3.5)** | **2.21 GB (5.87 GB)** |

⚠️ D-17 derived ~2 minutes and ~96 MB a day at 1B wallets with the tag (~3.7 hours and ~7.6 GB without). The view tag does not deliver that: it is a hash of the ECDH secret, so it saves **~1% of the CPU** of a scan;
what it saves is **download, 2.6×**. Up to ~100M wallets scanning is ordinary **for an always-online desktop wallet**; it is not shown for a phone (222 MB a day is ~6.6 GB a month of mobile data), or for a wallet catching up
(a year of blocks at 100M wallets is 86–125 core-hours and 81 GB). **At 1B a wallet that scans every block is not ordinary, and tag lookup in the reserved field is what would change that** `[CANDIDATE]`. A party filling
blocks could impose 3.2–4.7 core-hours a day on every wallet at D-25's ceiling: Q-C28 puts that to the founder against D-26.

📐 **Dated note, 2026-11-28 (Story 22.6, D-836) `[CANDIDATE]`:** **the download columns "with the tag", *"download, 2.6×"* and the "about 115 MB a
day" of the next paragraph no longer describe the wallet.** They assume a wallet that fetches a ciphertext only for the
outputs whose tag matches. Since Story 16.9 it fetches every ciphertext of every scanned block that has one
(`wallet/src/grpc.rs`, `fetch_whole_block`), so that its pass-2 requests do not show which outputs may be its own. The
tag still lets it skip work on its own device for most outputs; it saves it no download. The measured wire figures are in
"What a wallet asks a node" below: about three times the download of before. The table and the figures stay as the record
of what was derived; no new table is derived here. The CPU columns are not touched by this note.

⭐ **On the 778 B layout (D-815 §8, 2026-11-14)** `[DERIVED]`: a payment's two outputs share ONE 32-byte ephemeral key and carry two 1-byte view tags, so a wallet fetches about 34 B and does ONE key agreement a payment, about half the table above: about 115 MB a day for a wallet at 100M wallets, still not a phone figure. The 31 reserved tag bytes that Story 14.8 removed (DW-40) were never wide enough for a real detection scheme: fuzzy message detection (Beck, Len, Miers, Green, CCS 2021) needs a clue of several dozen bytes an output, and oblivious message retrieval (Liu, Tromer, CRYPTO 2022) needs a server-side structure, not a field. Any real fix to the scan is a new list by D-222, after genesis. ⛔ **Nothing was lost, and the reserved bytes are not to be restored.** ⭐ **Measured on a phone 2026-11-15 (Story 3.6, Galaxy A36):** 166 us an output on the fast cores, 787 us on the slow ones, which is about 19 and 88 minutes of one thread a day at 100M wallets with the scanner as it stands; against the scan budget of `docs/research/phone-proving.md` (2 minutes a day, from D-17) that is a pass up to about 10M wallets and a miss at 100M. `[DERIVED]` from the measured per-output cost.

⭐ **What a wallet asks a node, and what it costs (Story 16.9, DW-361 and DW-522, 2026-11-15)** `[MEASURED]` as `encoded_len` of every request and response through the node's real handlers (`story_16_9_the_cost_in_bytes_of_asking_for_a_whole_block_is_measured_through_the_real_handlers`, `agc_encrypted_outputs.rs`). Pass 2 used to ask the node for the ciphertexts of the tag survivors (about 1 in 256 outputs plus the wallet's own), which told the serving node which outputs were probably the wallet's; it now asks for EVERY encrypted output of every scanned block that has one, in chunks of at most 1,024 positions, so the bytes sent are a function of the block. Per scanned block (pass 1 is unchanged and shown for scale):

| encrypted outputs in the block | pass 1 (request + response) | pass 2 before (survivors) | pass 2 after (whole block) | extra | extra per output |
|---|---|---|---|---|---|
| 2 | 172 B | 203 B (1 request) | 203 B (1) | 0 B | 0 |
| 100 | 4,191 B | 203 B (1) | 8,141 B (1) | 7,938 B | 79.4 B |
| 2,000 | 83,965 B | 770 B (1) | 165,830 B (2) | 165,060 B | 82.5 B |

About **80 B of wire per output** on top of pass 1's 42 B, so a scan downloads about 3 times what it did (122 B an output, not 42 B). The alternative this story did NOT choose, fetching a block's ciphertexts only when some tag matched, would send the node one bit a block (whether this wallet had a survivor): a block of 100 outputs has a survivor by chance 32% of the time and a block of 2,000, 99.96%, so for a block that size it saves almost nothing and for a block the wallet is paid in it saves nothing; it is the founder's to weigh against the hobbyist's download, not a ruling. A whole counter read is 29 pages of 1,000 cities: 490,283 B at the genesis state (biggest page 17,343 B), and at most 216,051 B a page, about 6.3 MB for the whole read, if every counter were `u128::MAX`. What a node still sees: which blocks the wallet scans (all of them) and when it asks. How often a published `(owed, age)` pins an amount: `../bench/owed_age_pinning/` (the model: at every age from 1 an `owed` is consistent with an interval of at most 200 base units, 0.0000002 AGC, so it pins the amount in every case but age 0; on the 43 pairs recorded by the private ten-node legs, 43 of 43; no claim about mainnet usage; K-2 stands as accepted).

📐 **Dated note, 2026-12-11 (Story 22.30, D-837 item 5, D-923) `[CANDIDATE]`:** **the three-times download since Story 16.9 is KEPT** (the room, on the founder's delegation; the founder keeps retroactive review). The wallet asks for every encrypted output of every scanned block, so the node it asks cannot tell which are its own, and that is worth more than the bytes at today's volumes. The line above, "it is the founder's to weigh ... not a ruling", is the record of 2026-11-15 and is not edited; it is now ruled. **Trigger to revisit: a month of scanning for one wallet above 1 GB.** The trigger is the bytes; payments are a convenience. **Its payments-a-month equivalent, recomputed on today's layout** `[DERIVED]` (read in `node/applications/minotari_app_grpc/proto/base_node.proto`, `wallet/src/grpc.rs::fetch_whole_block`, `node/applications/agc_node/src/grpc/agc_encrypted_outputs.rs` and `wallet/src/pair.rs`; not run, not measured on a wire): pass 1 is about 11 B an output (the entry's 2 B, the offset's key and 1 to 2 B, the 4-byte tag's key and up to 5 B; the wallet's bound is 14 B) and 34 B a nullifier, so about 56 B for a repeat payment of one input (two outputs, one nullifier) and about 90 B for two inputs; pass 2 is about 81 B an output (the offset, the 32 B commitment and the 40 B ciphertext with their framing) and 1 to 2 B of position in the request, so about 166 B a payment (the table above measured 79.4 to 82.5 B an output, and the ciphertext has not changed). A repeat payment of one input is therefore scanned for about 56 + 166 = 222 B, one of two inputs for about 90 + 166 = 256 B, and a first payment adds its 800 B handshake trailer to pass 1 (about 804 B with framing), about 1,026 B for one input and about 1,060 B for two. At 10^9 B a month, counting every payment on the chain (a wallet scans them all, not only its own), that is about 4.5 million repeat payments of one input, about 3.9 million of two inputs, about 0.97 million first payments of one input and about 0.94 million of two; the share of first payments is not known, so the equivalent lies between about 0.9 and 4.5 million a month. Not counted: each block's fixed bytes (headers, the public-note window, framing), the cover read of up to 15 blocks a scan, and 1 GB taken as 2^30 B (add 7 per cent). **Correction of D-837 item 5, marked:** it wrote "about nine million payments a month [INFERRED: about 114 B a payment's two outputs]"; 10^9 over 114 B is 8.8 million, and neither the table above (two outputs of 122 B is 244 B, which is 4.1 million; the extra alone is about 160 B, 6.3 million) nor today's layout gives it. D-837 stays as it was. The factor "about three times" is, on today's layout, about 4 for a repeat payment of one input (222 B against pass 1's 56 B) and about 3 for two inputs (256 B against 90 B), and about 1.2 for a first payment (about 1,026 B against pass 1's about 860 B; 1,060 against 894); pass 1's 42 B an output in the table is the 778 B layout's.

📐 **Dated note, 2026-11-28 (Story 22.6, D-836) `[CANDIDATE]`:** *"What a node still sees: which blocks the wallet scans (all of them) and when it
asks"* is not the whole list. It is true of what pass 2 asks for. A node the wallet uses also sees: the height a scan
starts from, which is the wallet's own last scanned height plus one (`wallet/src/scan.rs`; finding L12, Story 22.9), or,
after `rescan --from H`, a height the user chose, which shows which block interests them; the
city a payment is about to name, and the default city on `city show --node`, because the wallet asks the node about that
one city (`wallet/src/main.rs`, `check_term`; finding L13, Story 21.5); and, on `status`, the bytes and nullifier of
each payment in the outbox, which a second node is also sent when the first says it is decided, or says it holds it
pending (`wallet/src/submit.rs`, `settle_two`, removed by Story 22.11: see the dated note below; finding L14, Stories 21.9 and 22.11). What request timing shows is said in the dated note
of Story 22.10 below (finding L15; ~~has not been measured~~ stated 2026-12-09, still not measured on a wire). This list is not complete either: the node a payment is submitted to receives the payment
itself from the wallet's network address, and the report lists marks that join payments to one another (L8). Finding
numbers L1 to L23 are those of an internal security record (not published).

📐 **Dated note, 2026-12-09 (Story 22.9, D-836) `[CANDIDATE]`:** the height a scan starts from, named in the note above, is now stated to a node only to within a bucket: every window the wallet
asks for starts at a multiple of its span counted from block 1, and a scan that resumes inside a bucket reads the blocks of that bucket below its resume height again and discards them, so two wallets
that stopped in one bucket send the same bytes. The bucket is 16 blocks (about sixteen minutes at the 60 s block) by default; `--scan-bucket BLOCKS` widens it at a download of up to a bucket a scan. A
first scan, a restore, `rescan --from H` (to within a bucket) and a look-back or reorganisation re-read still show where they start. Stated, not accepted.

📐 **Dated note, 2026-12-09 (Story 22.10, D-836, finding L15) `[CANDIDATE]`:** a scan's requests are now sent as a burst and then processed: the ciphertexts of every block of a 16-block pass-1 window (cut before the block that would pass 262,144
encrypted outputs) are asked for back to back, in the order a scan always asked for them, and the blocks are processed after, so inside a burst no request waits on what the wallet found. **The residual: the gap between bursts holds the work of the whole
run, which grows with the matches in it**; a match costs microseconds to milliseconds (`[INFERRED]`); the probe now shows at burst granularity instead of block granularity, nobody has measured the signal before or after, and it is not zero. No delay is added. Two more things in the same story: a block's leaves are held to its header's
`note_root` before any output of it is tried (worth what it is worth against a node whose header the wallet would accept; a node that invents its header too passes it, since no work is checked, D-803), and the encrypted outputs a block may list are bounded by the byte
cap (89,358), not by the flat 300,000 that still bounds the total leaves. DW-867's second key agreement does not exist since Story 24.7a: one agreement a handshake trailer, none per output or match. The wall-clock gaps are measured by Story 22.21's leg, not here. Stated, not accepted.

📐 **Dated note, 2026-12-09 (Story 22.11, D-836) `[CANDIDATE]`:** the note of 2026-11-28 above that says a second node is sent a payment on `status` is out of date. `status` settles each payment of the outbox from the wallet's own scan
first, with no node asked; of the payments the scan cannot decide it sends the first node **one**, drawn at random, a run, and **no payment goes to a second node** (`wallet/src/status.rs::check_outbox_with`; `settle_two` is
removed). A node that sees several runs from one address still learns the undecided payments one by one, and until Story 21.23 `status --second-node` makes no cross-check. Stated, not accepted.

📐 **Dated note, 2026-12-05 (Story 22.29a) `[CANDIDATE]`:** in the note above, the part about the city is out of date: since Story 21.5 the term question
names no city (L13 closed). What each party learns today is in §7, "The privacy statement".

⭐ **Checking a block's proofs: the memory, the parallel pass and the worst case (Story 14.12, D-815 §4)** `[DERIVED]` from the constants and the verify time of 1.95 ms a proof that the budgets use (the measured medians are 1.86 to 1.90 ms, four runs of `plonk-verifier/tests/speed.rs`, `plonk-verifier/README.md`, so the figure is on the safe side; story 1.25 has added no constant). A node keeps a bounded memory of proofs that PASSED (`PROOF_MEMORY_ENTRIES` = 65,536, at most ~6.5 MB; keyed on the verification key's fingerprint, the shape, every proof byte and every public word, domain `agc-verified-proof-v1`, process memory only), shared by its pool and its chain state, so a payment admitted to the pool is verified once and hit at the template and at the block. Proofs not in the memory are checked in parallel, and the verdict is by list position, exactly the one-at-a-time path's. **The worst case is every lookup missing** (a miner can mine payments it never relayed), and it is the figure to size by: at the surge cap `M` = `SURGE_FACTOR` x `MEDIAN_FLOOR_BYTES` = 272,300 B, a block of `M` bytes is ~350 payments, ~0.68 s on one core and ~0.17 s on 4; the legal maximum `max_block_bytes(M)` is ~700, ~1.37 s and ~0.34 s (it pays the width penalty). *(2026-12-11, Story 17.28: since Story 17.28 the factor is 3 and the cap 81,690 B, 163,380 B a block (D-919 item 1, `docs/fees.md` §4.4): about 108 and 217 payments of 751 B, so the figures in this sentence, at 10, are about 3.3 times the worst case now.)* At `BLOCK_CEILING_BYTES` = 2^26: 86,258 payments, ~168 s on one core and ~42 s on 4; at 2^25 (story 1.25): 43,129, ~84 s and ~21 s. ⚠️ **The one-core figure at 2^26 exceeds `CHAIN_MODEL_STALL` (120 s)**; the ceiling is far above the effective median, and the gap is DW-859 (owned by Story 4.8's measurement). *(2027-01-01: every proof checked for a block is now a heartbeat, on the worker threads too, so a long check no longer reaches the limit while proofs finish; a worker that hangs still does. The times above are how long such a block holds the chain-model thread.)* Measured on the main machine (8 cores, 64 real proofs, `story_14_12_measure_parallel_speedup`): 3.09 ms a proof on one worker (a loaded machine; the pinned median is the one to cite) and a 3.0x speedup on 4 workers, so the "on 4" figures above divide by an ideal 4 and the measured 3.0x gives about 0.23 s and 0.46 s at the surge cap and about 56 s (2^26) and 28 s (2^25). ⛔ **Combining many proofs into one batch check is NOT built** (DW-857).

⛔ **Transport: plain TCP is the only supported one, and it gives no IP privacy (Story 22.18, D-853)** `[CANDIDATE]`, node policy only. A peer, and anyone watching the link, sees a node's network address; the payment proof says nothing about an address and nothing else hides it. Tor is not in `agc_node`'s default build (`libtor` is an opt-in, unsupported cargo feature), and a build without it refuses a Tor transport or a Tor setting at start. The setting `tcp.tor_socks_address`, which nothing reads, is refused in every build. What a Tor node would need is in [`tor-research-note.md`](research/tor-research-note.md).

⭐ **A block too large for one message is synced in pieces (Story 16.25, D-815 §3, DW-553)** `[CANDIDATE]`. A valid block can be larger than one RPC frame (`RPC_MAX_FRAME_SIZE`, 6 MiB; the block ceiling `BLOCK_CEILING_BYTES` is several frames), and `t/agcsync/1` sent a block whole, so a syncing node stayed behind a block it could never fetch. **Live now:** a second peer protocol, `t/agcsync/2`, is served beside the first, with one method that streams a block as a START (its height and the exact length of its canonical bytes) and then CHUNKs of at most `BLOCK_PIECE_BYTES` (1 MiB), in order; a syncing node takes a block through it when `t/agcsync/1` refuses that block by name (`too large for one message <height>`, recognised only in its exact form), opens the second session only then, and falls back cleanly when the peer does not offer it (the block is reported as unservable by that peer, never as its fault, and the next poll asks another). ⛔ **Unchanged:** the frame (`RPC_MAX_FRAME_SIZE`, `MAX_FRAME_LENGTH`), `t/agcsync/1` (its name, methods 1 to 8 and every block that fits, answered byte for byte as before), the canonical block bytes and every consensus rule: the pieces are slices of `AgcBlock::to_bytes`, never of the protobuf form, and no block is valid or invalid by its message size. **What a peer can make a node hold (I-10):** the declared total is checked against the ceiling, and against this chain's own cap for the block at tip + 1, before anything is reserved; what peers have declared is reserved per peer (one block, at most the ceiling) and node-wide (`MAX_REASSEMBLIES` = 2 blocks at the ceiling), refused with "try later" past the budget; memory is allocated only as pieces arrive; a block times out when idle for 30 s or after 10 min in all, and every exit frees the reservation. The comms decode budget is stateless per payload and plays no part in the node-wide bound. A piece that does not belong (out of order, past the total, before a start, a second block from one peer, the wrong height, a zero or over-ceiling total) is the peer's fault and earns the short ban (`FaultClass::BadPieces`; a node-local policy that Vikram may change); a stream that ends early or a timeout is the transport's. **Not live, and not claimed:** a real block above 6 MiB has crossed no network (none exists before an effective median of about 2.8 MiB, Story 16.16's tripwire, which still runs); the ten-node leg (`testnet/scripts/sync_pieces_e2e.sh`, LocalNet only, `localnet-small-sync-message`) is written and owed to the orchestrator (DW-898); a block PUSH (method 8) is still not chunked (DW-879, the sender no longer attempts one that cannot fit a frame); a block taken in pieces is held about four times over while it is checked (DW-899). Nothing clears I-9.

⭐ **Only authenticated work keeps credit at the sync gate, and a failed sync's exit judges the claim (Story 20.4, D-834)** `[CANDIDATE]`, node policy only (no wire format and no validity rule moves). On the live node a piece counts only when it is full or completes its block, and its credit is provisional until the block matches its announced header and `body_root`; a block's piece stream must also keep one full piece for each per-block budget of the sync ceiling after the sync slack, and one found under that rate when a piece arrives is cut and handled as a dripping sync (the long box, never a ban). A sync that ends in a transport error, an unnamed peer fault or at its ceiling is held to the peer's claim: with no verified work, the peer is boxed for the short period (after an unnamed fault always; otherwise only if the claim is unmet), never banned. Headers are asked for in batches of 64 (`HEADER_ASK_BATCH`), each checked for proof of work before the next is asked for. A block taken whole through `t/agcsync/1` is still credited on its header alone, and the exits that are nobody's fault are not judged. Nothing clears I-9.

⭐ **"Proven" means a block that was applied (Story 20.5, D-834)** `[CANDIDATE]`, node policy only (no wire format and no validity rule moves). A peer enters the proven ledger only when at least one block it delivered in a sync was applied by this node, however that sync then ended (an apply still running when a sync is cut is not counted); a peer banned or cut for dripping in it does not. Headers and pieces earn no standing (a copied header, or one already in the verified cache, included); they still count as progress at the sync gate. A block that arrives by push earns none. Standing expires two hours (`PROVEN_STANDING_PERIOD`, the long ban period) after it was last earned. At the peer-RPC server, at most 4 (`PROVEN_PEERS_PER_ADDRESS_RANGE`) proven inbound identities of one IPv4 /16 or IPv6 /32 hold the exemption from the address limits at once, counted over those with a live session or an accepted handshake; a further one is held to the limits like a stranger, and dialled peers, loopback and exempt sources are not counted. The range is read from the address the connection comes from, so **the cap does not reach a peer that arrives through a local Tor daemon** (only a node built with the opt-in, unsupported `libtor` feature, or put behind a Tor daemon by hand, has such peers; D-853): on the Tor transport's default listener Tor forwards them over loopback, any number of proven ones hold the exemption, and the one onion range applies to no inbound socket (through a forwarder on another host, they would all share its range unless it is an exempt source). The exemption is judged when a session opens, so an open session keeps it after the standing expires, and its holder keeps its place among the 4 while it has a session. The cap does not apply to the sync gate's order. Copying the next block, as well as its header, still earns standing. Nothing clears I-9.

⭐ **A penalty that follows the address range (Story 20.19, D-834, E15)** `[CANDIDATE]`, node policy only (no wire format and no validity rule moves). **Identities are free: a node id is a hash of a key, and a banned attacker returns for the price of a new one. Nothing here changes that.** What this changes is the price of coming back from the same place: each ban by identity also adds to the address range the peer was connected on (the IPv4 /16 or IPv6 /32 that `pool_address_group` reads, the same range as Stories 18.9, 20.3, 20.10 and 20.15b; a long ban adds 4 units, a short one 1), the score loses one unit every 6 hours (`UNIT_DECAY`; a single long ban keeps a range at or over the threshold of 2 for 18 hours, and no range holds more than 16 units, so at most 90 hours after its last ban), and a range at or over the threshold has every inbound identity that is not yet proven (new ones, and ones still waiting) read by the sync gate as a stranger of the lowest class, behind every other stranger. So an identity costs an address range, not a key. The range is the one the ban's connection had (or, if the peer had already hung up, the range the poll last saw it on, never an address the peer claims; a peer that faults and closes inside one poll interval, about 2 s, before it was ever seen, is not read; and the map of what the poll saw holds 2,048 peers, so many inbound identities from clean ranges can flush it, and a fault-and-hangup is then unattributed). **What it does not do:** it never refuses a connection, a poll or a sync (an honest peer behind a shared address is served after the others, and its first applied block makes it proven); it is never read for a peer this node dialled, a pinned (Story 20.16) or `force_sync_peers` peer, or a proven one (a pinned peer is read as dialled whichever way its connection came); it is not applied to loopback, an exempt source, an onion service or a proxied name (one onion address costs nothing, so a range of "all onion" would let one ban penalise every Tor user). **What it does NOT change:** identities still cost nothing, so an attacker with many address ranges (a botnet, a rented block of ranges) is untouched; a shared address (a campus, a carrier's NAT) is a limit, since honest neighbours of a banned attacker are lowered with it for those hours, and **an attacker can use that on purpose**: one long ban earned from a range lowers every not-yet-proven honest newcomer of that range for 18 hours (a long ban every few hours holds it for up to 90), and the attacker's own identities on clean ranges outrank them (the range is a /16 or an IPv6 /32, coarser than the /24 and /48 the story named, because it reuses the one range function, so the lever is wider; a /32 is an ISP's allocation), while two honest stalls inside 6 hours also penalise a range; a lowered peer waits behind every ordinary stranger and is not served while a flood of strangers on clean ranges keeps the gate busy, and its way out is its first applied block (proven); a ban over Tor or a VPN exit falls on the exit's range, and onion bans are not read at all, so an attacker over Tor is untouched; and the table (at most 1,024 ranges) is bounded, so an attacker who earned a ban from every one of 1,024 ranges could keep it full, at the price of 1,024 ranges each earning a ban: a full table is replaced only by a strictly lower score, so many small penalties never push out a real one (a long ban from a range of its own can replace a range at 2 or 3 units). The table is kept across a restart in `agc_standing.dat` (version 2; a version 1 file still loads). Nothing clears I-9.

⭐ **What an archive will serve a fresh node: one node-wide budget (Story 15.3, DW-633, I-10)** `[CANDIDATE]`, local serving policy, never consensus, `[ESTIMATE]` constants (`base_node/sync/agc_sync/push_slots.rs`, `ServingBudget`). Storage passes I-10 (every stored byte was paid for) and serving did not: the per-peer stream session and the per-peer header window are keyed by node id, and a node id costs nothing, so one party could make an archive read as much as it liked (measured on the unmodified service: 64 ids each reading every path, 64 x 261,233 B = 16,689,365 B read against a 9,380 B test budget). Now every header, block, compact-block and payment-fetch read draws on ONE bucket, whoever asks: `SERVING_WINDOW_BYTES` = 1 GiB a `SERVING_WINDOW` of 60 s (also the burst), charged by disk bytes read and by `DECODE_WEIGHT` = 2 times them for the paths that decode every payment (the compact stream, and a `fetch_agc_payments` cache miss; the weight is a placeholder, chosen by argument, not measured), and at most `MAX_CONCURRENT_STREAMS` = 16 streams open node-wide. The bucket is charged after a read (the driver cannot price a block before reading it), so the bytes read in a window are at most the allowance plus 16 blocks. A spent budget is `retry later` (`general`, filed by a requester as `Transport`: no score, no ban, no credit), a stream that crosses the budget ends after the block that crossed it, and a ban, a session refusal or a `pruned below F` answer costs the budget nothing. `[MEASURED]` (`story_15_3.rs`, in process, 2,000 near-empty blocks of 469 B): an honest fresh node syncs from genesis in one run under the default budget (1,876,000 B read, 20 streams, no `retry later`). ⚠️ **A sync round fetches all of its headers (up to `MAX_BRANCH_LEN` = 1,440; it was 720 when this was written, and the round figures here are for 720) and then all of its blocks before it applies anything, and a `retry later` in the middle throws that round away (DW-946)**, so the allowance must cover one whole round, about 2 x 720 x the mean block: 39 MB at the median floor of 27,230 B, 392 MB at the surge cap, but 96.6 GB at a block of `BLOCK_CEILING_BYTES`, which no one window of 1 GiB can serve (the per-peer header window of Story 12.22 has the same shape). `[DERIVED]` time for one year of blocks (262,800 at today's 120 s, 525,600 at the ruled 60 s), a fresh node reading each block twice (header, then block): at the median floor 54,460 B a block, 19,716 blocks a window, so 13.3 min at 120 s (26.7 min at 60 s); at a full 64 MiB block, 8 blocks a window, so 22.8 days (45.6 days). The budget is not the bottleneck at the median floor; it is at the ceiling, which is 15.4's number to rule on. Evidence: `testnet/results/story-15-3/README.md`. ⭐ **Amended by Story 20.12b** `[CANDIDATE]`: a quarter of the stream places (4 of 16) and of the window's bytes is kept for peers the node chose (dialled and answered, proven, or operator-named), header reads may spend at most `HEADER_SERVING_BYTES` = 512 MiB a window, and a stream taken below 8 KiB/s of waiting time gives up its place (`StreamPace`); the figures are `[ESTIMATE]`, unit level only (`testnet/results/story-16-36/inventory.md`).

📐 **Compute is never the limit for a verifying node** (a wallet's scan cost is the exception, Q-C28). A billion wallets need ~2.3 cores per node to verify
everything; a 4-core laptop measured **453–485 proofs/s** against the 381–386/s required. Each payment is verified more than once by a node (twice, and a third time on a miner's template; since Story 14.12 a node whose pool and chain state share one memory of passed proofs checks a payment it admitted once, the repeats being hits, and the all-miss worst case is the paragraph above), so these core figures count one verification per payment and the true cost is two or three times that (D-217): ~4.6 cores at 2 verifications (admission and block apply), ~6.9 on a miner's template (3) (Story 13.5's recount; node policy, nothing on the wire). Mempool admission's own junk budget does not grow with this: a verified, admitted payment is refunded its token, so only failed proofs spend it. **The limit is
bytes, and it is steady, not bursty.** `[READ]` Tari announces a block as its header, its coinbase and
**one 32-byte id per transaction** (`node/base_layer/node_components/src/blocks/block.rs:250`). Peers
rebuild the block from their mempool and fetch only what they lack. So a 320 MB block is ~1.5 MB of
announcement plus bytes that already arrived through the mempool. AGC must re-key that id (it is
Mimblewimble's) for this to hold: Stories 2.6 and 4.5, D-22 item 6.
`[DECIDED 2026-09-27, D-31]` **A lean node** (nullifiers, the last 100 roots *(note of 2026-11-28, Story 22.6: the window is 200 since Story 1.25, `ROOT_WINDOW_LEN`)*, the tree frontier, city counters and its own notes) is the recommended hobbyist setup: `[CANDIDATE]` ~32–64 B/payment kept instead of 356 (D-31 counted against 288, before Story 1.6's measurement), so the state column is ~5.6–11× smaller for a hobbyist.
**Up to ~100M wallets (at one payment a month each, Q-C30) this is ordinary infrastructure for a node.** At 1B it is 21 Mbit/s of steady inbound
traffic per node, plus storage. ⛔ **Recursive aggregation and folding are ruled out** (D-22 item 5).
`[OPEN — G-2: measured by Story 4.5]`

**What a payment costs AGC's miners, at 1B wallets:** ~100 nodes at an assumed ~$300/month
comes to ~$360k a year, ~$0.00003 per payment (`archive/experiments/money-flow/cost_1B.py` assumes less: ~$0.0000063). **The fee that covers it is paid in AGC**: 112 atomic units a byte, **0.000940 AGC for an 8,392 B payment** (history: 0.000775 AGC at D-33's 6,920 B; the current basis is 778 B, about 0.0007 AGC, `fees.md` §9; `fees.md` §§1-8 stay at 8,392 B as a dated record), which covers that
node cost once AGC is worth more than ~$0.0067 to ~$0.032 (at 1B wallets; fees are 7.3% of the tail reward there and under 1% at 100M wallets or fewer, `fees.md` §3).
`[ASSUMED node cost; DERIVED]`

⭐ **Compact relay on the live path (Story 4.7, DW-517, DW-711, DW-518, DW-854; D-815 §2, 2026-11-15)** `[CANDIDATE]`, relay only: no validity rule, no header or `body_root` byte, no genesis file and no `mechanisms.md` §2 constant moved. **What is live:** a node answers fetches (method 6) from the named block alone and never from its pool (Story 22.17, D-836; until then it also answered from its pool), and a peer's payment refused as held, spent or conflicting gets one reason (`NotTaken`). ⚠️ **A peer can still probe a pool** through a compact announcement (method 9) and through other answers to a submit (method 7): DW-1400, DW-1401. A rebuild reads the receiver's own pool through the host thread (ONE host command for a whole batch of ids, answered with clones, so no pool lock and no host command is held across a fetch round trip); a block it applies (of a sync, only the one it ends or is cut on) is pushed to each peer as an ANNOUNCEMENT (method 9, `push_agc_compact_block`: the header, a nonce, an 8-byte salted short id a payment, Mechanism 3's items) and the receiver rebuilds it from its own pool, or names the payments it lacks and takes exactly those in a second call (method 8, the full block, stays the fallback for a peer without method 9 or one that cannot rebuild); the poll takes a gap of at most `COMPACT_POLL_MAX_BLOCKS` = 4 blocks as announcements (a longer catch-up stays on method 4: the pool holds none of those payments). **The relay id is the transaction id** (the id `body_root` chains, covering the proof bytes), taken from each list's own function (the one-input list's, and the two-input list's own label); on the wire it is the first 8 bytes of `H("agc_relay_short_id", network ‖ header hash ‖ nonce ‖ transaction id)`, salted per announcement (BIP 152's construction; 8 B, not 6: about 86,000 ids meet a full pool). **What a proof variant costs now:** one payment's wire bytes (778 B, or 822 B in the two-input list) for each payment the receiver does not hold byte for byte, in the FIRST round, no second round, and never a score or a ban (`story_4_7_a_held_variant_is_fetched_alone_in_round_one` asserts it, and asserts the old nullifier keying's cost beside it: every held payment re-fetched). **What it costs a receiver:** one keyed hash per pooled payment per announcement, measured 449 ns each on this machine (`story_4_7_the_per_announcement_hashing_cost_is_one_keyed_hash_per_pooled_payment`, release build, 20,000 ids): about 39 ms for a full 86,000-payment pool. **Checks before work:** the announcement's counts, then the header's proof of work and its link to the tip (before any item is decoded or any id fetched: DW-345's open half), then the items, then ONE pool snapshot; a junk header costs none of the decode, the pool read or the fetch. **Bounds (I-10), computed from the constants:** a fetch REPLY fits both the messaging frame (8 MiB) and the RPC frame (6 MiB), so a request names at most `max_ids_per_fetch()` ids and a cold peer's ceiling block is fetched in several requests; bytes fetched for one announced block are at most the ids announced times each list's wire size, never above the chain's `max_block_bytes`; one round; one rebuild in flight per peer (the push slots). **Nothing here is a propagation measurement:** loopback proves agreement, not propagation (Story 4.8 measures). `docs/operations/private-testnet.md` §5.11 records the ten-node leg.

⭐ **Measured across two machines (Story 4.8, 2026-11-16 and 2026-11-20; `relay-measurements.md`) `[MEASURED]`, `[CANDIDATE]`:** the 60-block series (L3, six epochs, ten nodes on main and server, HOME shaper both ways, the width preset so transport and verify are exercised and the width rule is not): block propagation to every receiver **p50 0.80 s, p95 4.33 s, max 9.06 s**; **2 stale blocks of 62 (3.2 %, Wilson 95 % interval 0.9 % to 11.0 %)** at difficulty 1; 11,600 payments offered and 11,972 in canonical blocks (199.5 a block on average). The link shaper is within +0.19 s at p50 and +0.69 s at the maximum of Docker `tc netem` on HOME blocks (L0, optimistic), so read these propagation figures as a floor. Unmeasured and still `[PREDICTED]`: the THIN and FAR profiles, one block of 2,315 payments synced in real-size pieces by a lagging peer (L6), the 23,148-payment block and every 100M- and 1B-wallet row.

⭐ **The weekly chain-health record (Story 16.26, D-817)** `[CANDIDATE]`: an operator tool, no validity rule, no header or `body_root` byte, no genesis file and no `mechanisms.md` constant moved. `agc_digest run` reads whole blocks from the operator's own node (two read routes, `GetAgcBlockRange` and `GetAgcChainHealth`, off unless named in `grpc_server_allow_methods`, or a block directory) and from a second node of the operator's choosing (D-803), folds them with Story 16.4's `PoolFold`, and appends one row per closed UTC day to `<out>/digest-history.csv`; `agc_digest week` prints the last seven. A row holds the bytes added and whether the payments paid the fee floor, the day's largest short-over-long median, the most blocks above the effective median among the last `SHORT_WINDOW_BLOCKS`, the width penalty burned, the projected year of disk (full and pruned), the pool total with the aged-spend tripwire of `docs/security/soundness-break-playbook.md` section 7, and the node's counters. It says one thing, once, in a message and a file, when the short median passes twice the long one or more than half a short window is above the effective median. **Read-only and keyless** (it writes only into `--out`, and a test greps its source for each key, wallet, submit and process name). **It measures cost, not intent**: its text never says why anyone sent a payment. **The projection is a projection from the median, not a measurement of a node's disk** (Story 4.8 measures that, DW-803). **A figure it cannot compute is named, never guessed**: a node that prunes keeps no whole block below its floor, so the pool, the tripwire and the window columns of a day it never read say `not computable: no whole block below H`; a counter is a sample, so a day the tool did not run says `not sampled`; and a day read from one node is `NOT CROSS-CHECKED`. **A node that prunes keeps no history it did not record, so run the tool at least as often as that node's whole-block window** (once a day). The runbook line that links it is Story 6.5's.

### 9a. Fuzzing the decoders `[CANDIDATE]` (Story 16.13)

Every decoder that takes bytes from a stranger has a coverage-guided harness (`fuzz/`; cargo-fuzz and libFuzzer on a pinned nightly, `FUZZ_NIGHTLY` in `toolchain/pins.env`). One check per decoder (`fuzz/src/checks.rs`) asserts, for every input: **no panic** (overflow is a panic: `overflow-checks = true`), **no single allocation sized by an attacker's length field** (a counting global allocator: at most 8 x the input plus 1 MiB), and **decode-then-encode is the identity** wherever an encoder exists (conversion idempotence for the proto and gRPC messages, which are not canonical encodings; N/A for the pruned record, the key parser, the verifying key and the wallet's readers, which have no encoder).
**Fuzzed:** the 778 B and two-input 822 B payment wires and both statement forms, the block codec (`from_bytes` and the header-then-body two-step), the five item lists and each of the five items, the pruned record, the two relay messages (the announcement and the fetch request), the proto and gRPC conversions of payment, coinbase, header and block, the proof codec, the public inputs, the verifying key, the checkpoint, the key-file parser, and the wallet's readers of node replies (status, term, public notes, encrypted outputs, ciphertexts, `decode_epk`).
**NOT fuzzed:** the async drivers (`handle_new_block_bytes_from` and the sync loop), the p2p framing below the decoders (comms, DHT, RPC), the `agc_prover` child process and the wallet's reader of its reply, the roster file reader, the node's database. The 2^26 B block ceiling is not fuzzed by length: a deterministic table of lying length and count fields proves a length cannot size an allocation (`fuzz/tests/lying_lengths.rs`).
**Run it:** `the fuzz-replay job of .github/workflows/ci.yml` replays every committed seed, corpus input and crash regression on the pinned stable (a default job, selected by any change to the decoders); `FUZZ_SECONDS=300 the fuzz job of .github/workflows/ci.yml` (manual, never in the default selection) runs every target for that long each. `fuzz/README.md` has the commands and the rule for adding a decoder. The CPU-hours spent are in `testnet/results/story-16-13/fuzz-runs.md`.
**A clean run is evidence about the inputs tried, not a proof of robustness, and nothing here clears I-9.**

⛔ **What RandomX key churn costs, accepted against I-10 (D-905, 2026-12-07; Story 19.4's measurement)** `[CANDIDATE]`. The RandomX key is the miner's choice and no rule bounds how often it changes. A new key in each block makes a syncing node build one 256 MiB cache per block: `[MEASURED]` 256 blocks on 256 keys, 256 builds, 89.4 s of a 99.1 s sync, 0.349 s a build on the build server with JIT (`../testnet/results/story-19-4/RESULTS.md`); at Monero's own rotation, 3 builds for 4,608 blocks. `[DERIVED]`, not run: about **51 hours of building per year of such history** (525,600 blocks), against about 45 s at Monero's rotation, paid again by every node that syncs it; at most one build per block. Whoever mines the blocks imposes it with no real use. The build budget does not stop it. **Not measured:** a miner with only a share of the blocks; slow or no-JIT hardware over a long chain; peak memory. A bound on distinct keys was rejected because it would let a minority miner lock honest merge miners out. 📐 **The two conditions, Story 19.4c (2026-12-07, `../testnet/results/story-19-4c/RESULTS.md`).** (1) **The delay to a reorg (DW-1314).** Before it, a heavier branch with fresh keys forking below the tip was not adopted in one sync; by the budget's arithmetic against a growing tip, never from a stranger, and from a dialled peer 4.7 h at 100 blocks deep and never at 400. Node policy now gives the credit back for a build whose header then proved its work, at or below the tip too, on a branch the node could switch to (no deeper than 1,440, not below the rewind floor). **The bound:** from a dialled peer at most one 90 s refill wait before the first build and none after (assuming no other dialled peer takes that refill; every case the bound does not cover is listed in that results file under "What is not bounded"); a stranger the same after its first build, with **no bound on that first one** while others keep the strangers' bucket empty. The time is then a build and a hash per fresh key and the fetch: `[DERIVED]`, not run, for 1,440 keys about 8.4 min of building and 19 s of hashing with JIT, about 13 min and 7 min without. No 1,440-key branch, no real network, no node without JIT and no run through the node's own sync time limits stands behind that bound. (2) **A cycle of keys (DW-1315), measured and not changed** `[MEASURED]` in builds: 6 or more keys cost **one build per block**; 5 keys cost one per block in a sync on a node whose pinned key is outside the cycle, and none after the first turn when applied block by block with nothing else pinned. ⚠️ **What the refund adds, by reading, not run:** a branch may lower its own difficulty inside the rewind window and each cheap sibling is then a refunded build; and more such siblings than the 4,096-entry verified set holds can be offered in turn for builds with **no new work**, for as long as their fork stays within 1,440. Neither is the free-identity attack of D-216; neither is bounded; both are filed for the room (Story 19.4c).

---

## 10. The invariants

`[INHERITED — archive/eras/monero/AGC-core-requirements.md §2]`

| | invariant | under this design |
|---|---|---|
| **I-1** | a wall between aggora.org and the chain | ✅ only the CODE and attestations cross, carried by the wallet |
| **I-2** | no identity layer, ever | ✅ the city is declared; nothing is verified about a person |
| **I-3** | the social layer never learns a recipient's destination | ⚠️ weakened: the social layer can correlate a payout (blindness deferred, C-4) |
| **I-4** | no wallet has a persistent identifier | 🔴 **CORRECTED 2026-10-05 (D-54; found by Ege, confirmed independently by Jean's leak (iii)) — this row read ✅ and was wrong.** Ordinary payments: ✅ fresh notes; ⚠️ a habitual city choice is a hint (§7). **But D-45/C7 binds the payee at the first sync and every later release pays that wallet only** — a persistent, chain-side, machine-readable wallet identifier for the life of an award, joined to a public procurement winner. I-3's row was honestly downgraded for the social-layer half; **the chain-side half was never caught.** ⛔ The keystone's own test (`../archive/eras/monero/AGC-core-requirements.md:83`) answers it before pricing: *does this need a persistent wallet identifier? Then it has already lost.* **Closed by D-54's C-1/C-2** (payee as a commitment, a fresh one-time output per tranche), **not by anything in Q-C15 or Q-C33.** ⚠️ **Story 5.6's `closes:` lists only those two, so this leak would have been marked handled by a ruling that never looked at it.** |
| **I-4** (cont.) | 📐 **NARROWED 2026-10-08 (D-71, closing D-68 §5's owed row): I-4 governs USER WALLETS, not INSTITUTIONAL ACCOUNTS.** ⛔ **The Foundation's account IS a persistent public identifier, by design** (§6a) — an institution being identifiable is the point, and its publicity is the control that makes a single key survivable. ⚠️ **Left unnarrowed, I-4's text forbids what the design mandates, which D-53 §10 calls an escalation rather than a nuance** — the same shape as I-7 and I-10 before D-54. ⛔ **The narrowing covers institutions only: no user wallet gains a persistent identifier, and the keystone's test still binds for every one of them.** |
| **I-5** | one city's value never becomes another's | ✅ demurrage goes to the chosen city; nothing moves between treasuries |
| **I-6** | the treasury is keyless | ✅ counters in consensus state; **the city's signing key authorises, never custodies** (D-45) |
| **I-7** | 📐 **AMENDED 2026-10-05 (D-54, Jean on the founder's delegation):** a payout's **output** must not be locatable — the accounts themselves are public | ✅ **the counters are public and advance per event, by design, and that publicity is *required*:** consensus validates every release against the **true** cumulative counters (R-14), and the counters are the only alarm on a stolen city key (T.5), which §5.2a's cap slows but cannot stop. ⛔ Gating them is **impossible, not undesirable** — a lagged figure is fiction while the true value sits in consensus state, and validating against the lagged one permits overdraft (`../archive/eras/monero/city-treasury.md` §4.2.1). 🔴 **What is still owed is on the output side:** ⛔ **REWRITTEN by D-203/D-205 (the founder accepted option A, 2026-10-21):** the chain **cannot** make a release leaf indistinguishable — every input of its commitment is public block data (`node/base_layer/core/src/blocks/agc_block/notes.rs:169-200`), and hiding it would need a new circuit and verification key (I-9). So the guarantee is **onward unlinkability**, carried by three **wallet obligations** the chain cannot enforce (I-2 instruments): **(W-1)** the payee binds a **fresh one-time `pk` per award**, derived by the wallet from its seed and `C`, never the pk in its address; **(W-2)** the wallet **sweeps the release note alone, at age 0, to an ordinary output**, with a randomly chosen demurrage city, never merging it with another note; **(W-3)** it never reuses that `pk`. **A counter RPC must return every city's counters, never only the one asked for (DW-522).** ✅ **Story 16.9 (2026-11): a wallet's counter read now does** — `GetAgcCityCounters` serves every roster city in pages of 1,000 under one tip, the wallet reads every page in order whichever city it wants and picks its city locally, and the named one-city route `GetAgcCityCounter` stays served for operators and the ten-node legs and is NOT called by the wallet or `agc_pay`. **Accepted in writing:** the release leaf is permanently locatable from public data; a late sweep identifies one spend by its `(owed, age)`; a wallet that breaks W-1..W-3 is fully linkable. The sentence "no RPC may associate a release with the output it created" is **withdrawn** (`GetAgcPublicNotes` serves the public leaf by design, P-9). Wallet work: Story 9.13. ⚠️ **The anonymity set is the block's ordinary payment traffic, so the guarantee is weakest at launch and strengthens with use.** **Owner: Heiko** for the construction (D-54 C-1..C-3). ✅ **Q-C15 and Q-C33 are closed by D-54.** ⛔ **The original text is retained verbatim at `../archive/eras/monero/AGC-core-requirements.md:107` as the dated record and is NOT edited there.** 📐 **Dated annotation, 2026-11-28 (Story 22.6, D-836): L2: the sweep delays the link by one payment; Story 22.13.** 📐 **REWRITTEN 2026-12-11 (Story 22.30, D-837 item 6, D-923) `[CANDIDATE]`:** the room's text on the founder's delegation, marked loudly; the founder may reverse it before Story 1.12. All of the above stands, except the sentence "strengthens with use", withdrawn below. **The release leaf is public** (every input of its commitment is public block data, `notes.rs::release_note_opening`), and **the sweep (W-2) delays the link to the payee's later spending and does not break it.** Measured (model: the profiles are assumptions written by the project; `people`; releases of epoch 1, spread through the epoch; a scripted social layer with the chain alone; the age published): it reached 99.9 % [99.5, 100.0] of the 1064 payees who had ordinary spending at 100 payments an epoch (wrong claims 0.2 % [0.1, 0.7]), 98.4 % [97.5, 99.0] at 1000 (wrong 1.6 % [1.0, 2.5]) and 88.3 % [86.4, 90.1] of 1167 at 10000 (wrong 13.1 % [11.3, 15.1]) [source: testnet/results/story-22-28/REPORT.md:24,28] [source: testnet/results/story-22-28/REPORT.md:60,64] [source: testnet/results/story-22-28/REPORT.md:96,100]. Measured (model; releases at the epoch's end, so none can be swept at age 0, D-837 item 3): at 100, 100.0 % [99.6, 100.0] of the 883 who had ordinary spending, wrong claims 59.7 % [57.6, 61.7], most naming the payee's own sweep [source: testnet/results/story-22-28/REPORT.md:42,46]. **So onward unlinkability is not met in this model for a payee who spends the swept note in a later epoch;** it holds against this lookup only for a payee whose wallet keeps W-1 to W-3 and who spends the swept note in the sweep's own epoch, a case the model does not contain and nobody has measured; such a spend is at age 0, which its `owed` 0 marks for a non-zero amount (the K-2 amendment, section 7). **"Strengthens with use" is not supported and is withdrawn:** the reach among those who spent fell only from 99.9 % to 88.3 % over a hundredfold in volume while wrong claims rose, and under `random` Story 22.24's release follows stayed at about four in five (73 and 0 of 90, 138 and 0 of 165, 123 and 0 of 155) [source: testnet/results/story-22-24/REPORT.md:401,409] [source: testnet/results/story-22-24/REPORT.md:425,433] [source: testnet/results/story-22-24/REPORT.md:449,457]. Below 100 payments an epoch the social layer's reach was not measured, and with the age hidden (today's format) it was not run at all (testnet/results/story-22-28/README.md, "Only the age-published statement was run"). The late-sweep sentence above reads `owed` and the epoch now: the age is private since Story 24.7a.
| **I-8** | the founder multisig can checkpoint and re-point, never spend | ✅ §2.3 |
| **I-9** | research-grade components get an external audit | ⛔ **every circuit here, and gnark's PLONK prover and the Rust verifier are unaudited** (Noir/Barretenberg were pre-release until Story 14.8) |
| **I-10** | ⛔ **LOAD-BEARING (D-26, 2026-09-27, new):** the cost of running a node grows only when real people use AGC | ✅ block width follows the median rule (D-25), so no minority miner can force it; **every infrastructure decision must pass this test**. **Baseline (D-34):** node cost up to the surge cap over the floor (10 × 300,000 B = 3 MB blocks; *since Story 17.28 the factor is 3 and the cap 81,690 B, 163,380 B a block, D-919 item 1, `docs/fees.md` §4.4*) is a fixed cost anyone can impose, a paying non-miner included; growth beyond it needs paid use sustained across half-year windows (the long-term clamp) ✅ **EXCEPTION REMOVED 2026-10-09 by D-86 (the founder; Story 2.6d lands it): DW-112 is CLOSED IN CODE.** The bad-block list could not both charge a refused header's hashrate once and refuse to list an honest block while the proof bytes were outside the header hash. **`body_root` now chains each payment's existing `transaction_id_for_network`, which hashes the compressed proof bytes**, so a proof-variant is a different body, a different header, and a block that needs **fresh proof of work**: a variant under a header the attacker paid for is refused as `BodyRootMismatch` before any payment proof is touched (**0** verifications, against ~46,295), and the rotation attack D-85 marked is dead (`agc_state_rotating_the_bad_proof_changes_the_header_so_each_variant_needs_fresh_proof_of_work`). ⛔ **No new header field.** **The I-10 measurement (Jean, D-86 §5.2), against this row's own test:** *who can make a node more expensive to run, and must they be real usage?* *(History: measured on the retired 6,920 B form at 120 s blocks; at 778 B and 60 s a full 1B-wallet block is 23,148 payments and 18 MB, §9.)* (1) `body_root` of a full 46,296-payment block is one hashing pass over the block's bytes, **~0.6 s here against ~0.04 s before (about 17x the hashing of the old 392-byte form, ~0.2% of the ~270 core-seconds of verification it protects)**: ⚠️ **D-86's "it hashes less than today" was true of the OUTER hash (32 B a payment, not 392) and not of the total, because each id hashes the whole 6,920 B encoding.** (2) A peer holding a proof-variant of a pooled payment computes a different `body_root` and refuses a **valid** block until it re-fetches: bounded by `MAX_RELAY_FETCH_ROUNDS = 2`, by the block's own size, and by the pool keeping the **first** copy it saw (an attacker cannot evict an honest copy). ⭐ **Story 4.7 (2026-11-15): the fetch is now ONE payment, not every held one** (the relay names a payment by its transaction id, so a held variant is a miss in round one: `MAX_RELAY_FETCH_ROUNDS` is 1; see §9, "Compact relay on the live path"). Only a payer with a real payment in the block can make a variant. **Bounded is not zero (D-34's baseline), and it passes I-10 as written.** ⚠️ **Clears no I-9 gate**: a Blake2b outside the circuit touches no witness, constraint or vk (`vk/agc_payment.vk` is unchanged and still `[CANDIDATE]`). `Q-C36` (`docs/decisions/open-questions.md`) is closed; D-86 §11 held the tasks. *Story 15.1 (DW-107): the header hash binds `H(pow_data)`, so a node may later drop the bytes (Story 15.2); it saves no bytes itself and the I-10 bend stands until the default flips.* *Story 15.5: the P2Pool coinbase prefix is a cost a miner, honest or not, can raise without real use, up to the inherited ceiling (DW-107). Story 15.1 (the hash binds `H(pow_data)`) and Story 15.2 (opt-in drop below the rewind floor) build the means, **but the built-in default keeps every block (the home-node preset prunes, Story 16.27; 15.4 decides the built-in default), so a default node still carries the prefix and I-10 is accepted as BENT by the founder (2026-11-06), not met.** Measured cost (Story 15.2's table, §9): 2,106 / 18,166 / 31,146 B a block on P2Pool main / nano / mini, 0.55 / 4.77 / 8.19 GB a year at 120 s and, as arithmetic, 1.11 / 9.55 / 16.37 GB a year at 60 s.* ⛔ *D-905 (2026-12-07, under D-903): a SECOND bend, accepted: a miner may change the RandomX key in every block, making each syncing node build one 256 MiB cache per block (about 51 h per year of such history on the build server, derived from a 256-block measurement; §9), with no real use. No consensus bound is added, because the one offered would let a minority miner lock out honest merge miners. Bent, not met. Story 19.4c (2026-12-07): the reorg delay is bounded in node policy, except a stranger's first build and the other cases §9 and Story 19.4c's results name; the key cycle is measured (at most the same one build a block) and nothing was changed for it, although D-905 condition (a) words both as "measured, and fixed in node policy": whether that meets the condition is for the room (§9). ⚠️ The fix gives a build back for work done at a branch's own target, so a miner with some real, possibly cheapened, work can impose builds at or below the tip faster than before, and by reading without limit from a stock larger than the verified set; filed for the room, not accepted here.* |
| **I-11** | 📐 **NEW 2026-10-25 (D-222, the founder accepted the room's Q-C39 hook): the note layer does not depend on the proof system** | ✅ true today: a note's public key, commitment, nullifier `H(TAG_NULLIFIER, sk, commitment)`, its tags, the **depth-40** tree (⭐ **amended by D-227, 2026-10-26, before genesis: it was depth 32; the leaf index is a `u64`**) and the BN254 scalar field are functions of a field and a hash, not of the prover (`../circuits/plonk/REGISTRY.md`; the claim held across Story 14.8's move from UltraHonk to PLONK, when the registry was `circuits/payment/README.md`, now removed). ⛔ A later proof system MAY change the prover, the transcript or the circuit, and MUST NOT change these: **one nullifier set for every payment list**, a nullifier function that never changes, and a block's duplicate check that spans every payment list. It arrives only by a hard fork, as a new body list with its own relay kind (Story 13.8). |
| **I-12** | 📐 **NEW 2026-10-25 (D-222): every amount that enters or leaves the note tree is public** | ✅ true today by construction: the coinbase, releases and Foundation payments in, `owed` and the fee out; payment amounts move hidden only inside the tree. So a block's in-tree balance is computable from public numbers, which is what lets a broken proof system be contained behind a turnstile (Zcash ZIP-209). ⛔ **LOUD: it binds every future mechanism**: one mint, release or fee path with a hidden amount breaks it for ever. |

📐 **Dated note, 2026-12-08 (Story 24.7c, D-909) `[CANDIDATE]`:** **I-11.** The row's nullifier `H(TAG_NULLIFIER, sk, commitment)` is the **running** one. The circuits written
beside the running ones compute `H(TAG_NULLIFIER, sk, commitment, r)`, `r` being the wire that opens the commitment (D-900 item 2: the one change of the
function, before genesis). The running statement is unchanged until Story 24.7a, which cuts over and amends the text; the row is not edited here.

📐 **Dated note, 2026-12-08 (Story 24.7a, P2; D-900, D-904, D-909) `[CANDIDATE]`:** **I-11, amended in step.** The circuits in `circuits/plonk/payment/` and `payment2/` are now the ones that compute `H(TAG_NULLIFIER, sk, commitment, r)`, with the age and `k` private; the committed verification keys, the pins, the node's verifier and the wallet's prover are still the old statement's and move in the later phases of this same story. **When they do, the row reads:** *a note's public key, commitment, nullifier `H(TAG_NULLIFIER, sk, commitment, r)`, its tags, the depth-40 tree and the BN254 scalar field are functions of a field and a hash, not of the prover.* The invariant itself does not change: one nullifier set for every payment list, a nullifier function that never changes after genesis, and a nullifier that is **positionally independent** (a function of `sk`, the commitment and `r`, never of the leaf index), so duplicate commitments still collapse (`circuits/plonk/REGISTRY.md` §3, D-53 §2 as amended by the entry in `docs/decisions/decision-record.md`). Until the cutover completes, "true today" in the row is the running node's.

---

## 11. What is open

**All of it, with recommendations: [`open-questions.md`](decisions/open-questions.md).** The ones that
block genesis: ~~**Q-C10**~~ ⛔ **does not arise (D-45: there are no judges)**; ~~**Q-C29**~~ (does D-25's fixed fee let the median width ever widen; `fees.md` F-1) ✅ **closed 2026-09-27 by D-34** (corrected by D-123). The only open entry under *Blocks genesis* is **Q-C31**, a research track; ~~**Q-C13**~~ is answered by D-132 (option B); the award format stays `[CANDIDATE]` until Story 1.12 freezes it. Q-C1, Q-C2 and Q-C4 are closed (D-25…D-31); Q-C1 and Q-C2 are written up in [`launch-security.md`](security/launch-security.md) (D-40), whose per-pool limit, remedy and no-pool readiness gate are decided by D-42.
~~Q-C23~~ closed by D-16 (a zone never changes); ~~Q-C8~~ closed by D-13; ~~Q-C0~~ closed by D-6 (the `k` table is frozen).
