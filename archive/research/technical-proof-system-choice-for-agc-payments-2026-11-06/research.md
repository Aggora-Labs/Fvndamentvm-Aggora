---
title: 'technical research: proof system choice for AGC payments'
type: technical
topic: proof system choice for AGC payments
decision: which proof system AGC freezes at genesis, privacy kept
status: complete, for the founder's ruling
preset: inline, no subagents (the founder: usage is a concern)
validation: normal, with the gaps stated
created: 2026-11-06
---

# Which proof system should AGC freeze?

⚠️ **Superseded in part by the room's attacks of the same day: read `docs/design.md` §3.3a and D-232 first.** Raw key files moved PLONK from 13.9 s to 11.6 s and Groth16 from 6.0 s to 2.0 s on slow cores, and the fee column below holds only at today's C1.

`[CANDIDATE]` A research record for the founder's ruling (P5). It reopens D-22 only if he says so. Nothing here clears I-9. No soundness review was done on any port.

## The answer

**No path wins cleanly. Two questions decide it, and only the founder can answer them.**

1. **Is about 14 s acceptable on the cheapest phones?** The 2.5 s the founder accepted was measured on the A36's fast cores. On its four slow cores, the kind budget phones use, PLONK takes 13.9 s.
2. **Does the rule against a per-circuit trusted setup stand?** Groth16 is smaller and faster than PLONK on every number. That rule is the main thing against it, because Groth16 needs a new ceremony for every circuit fix.

| If the founder answers | The pick |
|---|---|
| 14 s acceptable, rule stands | **PLONK**, 746 B |
| 14 s not acceptable, rule stands | **Stay on `bb` with trims and relay**, about 5,450 B, and use D-222's new-list route later when load demands it |
| Rule lifted | **Groth16**, 362 B, with an honest public ceremony for each circuit |

**The recommendation is PLONK, conditional on the first answer being yes.** It is the largest size cut that keeps the setup rule, which matches the founder's order of size first and speed second. Its cost is a large rework and a verifier AGC must write itself.

**Two things hold on every path:** the relay fix (step 9) saves more bandwidth than any prover, and DW-40's reserved tag bytes should go.

## What was measured

All measurements use the real payment circuit, the same witness and pinned tools. `M-n` are this repo's own measurements under `bench/`. Phone: Galaxy A36 (Snapdragon 6 Gen 3, 4×2.4 GHz + 4×1.8 GHz, 5.5 GB), command line over `adb`, not an app.

| | `bb` today | gnark PLONK | Groth16 (gnark) |
|---|---|---|---|
| Proof on the wire | 6,528 B | 520 B, 512 on a fixed format | 164 B as written, 128 on a fixed format |
| **Transaction** | **6,920 B** | **904 B** | **520 B** |
| With the four trims below | 6,762 B (5,450 with all `bb` trims) | **746 B** | **362 B** |
| **Fast cores (mid-range), 4 threads** | **0.36 s** / 22 MB | **2.5 s** / 150 MB | **1.0 s** / 52 MB (0.29 s prove) |
| **Slow cores (budget), 4 threads** | **1.33 s** / 22 MB | **13.9 s** / 190 MB | **6.0 s** / 67 MB (1.74 s prove) |
| Slow cores, 2 threads | 1.94 s | 26.6 s | 11.6 s (3.35 s prove) |
| Merging (2-in-2-out), fast / slow | 0.46 / 1.72 s | 4.8 / 27.3 s | 1.6 / 9.2 s |
| Verify in process | 3-4 ms (harness, laptop) | 4-6 ms (Go, laptop) | 1.5-3 ms (Go, phone) |
| Constraints | 7,310 | 48,312 | 16,745 |
| Sources | M-1 to M-3 | M-1, M-3 to M-6 | M-3, M-7 |

**Reading the Groth16 row:** most of its wall time is loading keys in gnark's format. A wallet that loads once, or a faster key format, approaches the prove figure. That is untested. PLONK's load is a much smaller share: 2.1 s of its 13.9 s.

**Slow cores are an estimate of a budget phone, not a budget phone.** They are one real chip's small cores with its memory and cache. No real low-end device was tested, nor a real app, nor battery use.

**UltraPlonk:** 2,144 B proof, about 2,536 B a transaction, 7.2-7.5 CPU-s and 150 MB on a laptop (M-8). ⚠️ I earlier told the founder 2,171 B. That was wrong: 1,779 B in that table is the verification key, not a compressed proof.

## What it means for a hobbyist

`[DERIVED]` from `docs/` figures, each payment counted once (M-9).

| | Bytes | Download/month, 100M wallets monthly | Download/month, 50M wallets ×30 | Fee floor (AGC) | Wallets before the 6 MiB block limit | Unpruned storage/year, 50M ×30 |
|---|---|---|---|---|---|---|
| `bb` today | 6,920 | 0.69 TB | 10.4 TB | 0.000775 | 20M | 133 TB |
| `bb`, all trims | 5,450 | 0.54 TB | 8.2 TB | 0.000610 | 25M | 107 TB |
| PLONK, fixed format | 904 | 0.09 TB | 1.4 TB | 0.000101 | 153M | 25 TB |
| PLONK + trims | 746 | 0.07 TB | 1.1 TB | 0.000084 | 186M | 22 TB |
| Groth16 + trims | 362 | 0.04 TB | 0.5 TB | 0.000041 | 382M | 16 TB |

Pruned nodes drop proofs, so pruned storage does not depend on the prover: 874 B a payment today, 588 B after the trims and removing what is stored twice. **The relay sends each payment 6-11 times by reading the code, unmeasured.** Fixing that is worth about as much as the move from `bb` to PLONK, and both multiply.

## The trims, on any prover

| Trim | Saves | Verdict |
|---|---|---|
| Reserved tag bytes (DW-40) | 62 B | Take it. Gives up fork-free tag lookup later |
| One shared `epk` for both outputs | 32 B | Likely. Heiko to check |
| AEAD tag, since the commitment check catches bad notes | 32 B | Likely. Heiko to check |
| `rseed` from 32 to 16 B | 32 B | Heiko's call; hiding margin falls to 128 bits |
| Fee and epoch narrowed | 7 B | Skip |
| Short root reference | 29 B | Skip; breaks across reorgs and collides with D-222's range |

`bb` only: 8 zero words, 256 B (measured, structural). `g(1)` in each sumcheck round, 416 B (measured, 13 of 13 rounds). 20 fixed evaluations, 640 B (2 of 20 confirmed; needs the fixed tables in the node, up to 5 MB, and more verify work).

## Security record

**`bb`.** Pre-release at our pin. A bug "critical for Noir" was disclosed in March 2026 and fixed in `5.0.0-nightly.20260324`, before our pin [1]. GHSA-2hc8-mq24-76v2 (High, CVSS 7.5, October 2026) is unsound for recursive circuits and fixed in 5.2.1 [2]. **Our pin falls in its affected range**, tracked as DW-555. The advisory says circuits that do not verify other proofs are unaffected, but its own PoC circuit verifies no inner proof, so that line needs testing [2]. Jawad's evidence so far is that the trigger cannot be sent over AGC's wire, which is not a clearance (M-10). Aztec also disclosed a critical proof-fabrication bug in Alpha v4 [3], single source. **Staying on `bb` therefore needs a version bump, which changes the vk**, so it must happen before the freeze.

**gnark.** Audited several times: OpenZeppelin on the PLONK prover and verifier (June 2024, with one spec-mismatch finding acknowledged and not fixed) [4]; Least Authority (September and November 2024) [5][6]; zkSecurity on its standard library (May 2024) [7]. Used in production by Linea. It has had real bugs: a PLONK Fiat-Shamir forgery fixed in 0.9.1 [8], and two Groth16 bugs with commitments fixed in 0.11.0 [9][10]. Those two did not touch PLONK, and our circuit uses no commitments, but that is one more thing to pin. Its latest changelog (v0.16.4, 2026-10-07) lists verifier-relevant fixes in 2026: "validate Plonk proof structure according to verifying key", and KZG verification edge cases [11]. **Any port must carry those.**

**Curve.** All three paths sit on BN254, about 100-102 bits rather than 128 [12][13][14]. `docs` already record this assumption. BLS12-381 would raise that, and would grow every point from 32 to 48 B. No path escapes the choice, and it is not measured here.

## Setups

**Aztec's real ceremony works with gnark PLONK.** I loaded the pinned `bn254_g1.dat` and `bn254_g2.dat` into gnark: all points are on the curve, `[τ]G2` is in the subgroup, the pairing check ties the G2 point to the G1 powers, and an honest proof verifies while a tampered `owed` is refused (M-4). This resolves the largest open cost: **PLONK needs no new ceremony.** Ignition had 176 participants and is safe if one was honest [1], and the ark-srs crate shows others reuse it [15]. I found no gnark documentation for this, so it is my own construction and needs review.

**Groth16 needs a circuit-specific ceremony for every circuit.** One honest participant suffices, but a leaked secret lets someone forge proofs, which under private amounts means undetectable minting [16][17]. Zcash Sapling ran about 90 participants [17]. Semaphore had to rerun after a circuit bug fix [18], which is the case that matters here: **audit fixes (Story 7.3) would each need a new ceremony**, and so would a merge circuit. PSE's retrospective calls the time and expertise a big burden on teams [19]. I found no dollar cost for running one.

## Malleability

D-86 binds proof bytes into blocks, and Story 13.9 splits the transaction id, so this matters.

- **Groth16 proofs are publicly rerandomisable:** anyone can derive a fresh valid proof of the same statement without the witness [20][21]. D-86 means a variant is a different block and needs fresh work, and nullifiers still stop double spends, so this looks survivable. It still lets a relay swap a proof's bytes, and Heiko should assess that.
- **PLONK:** I tried to make a second encoding of a real gnark proof. Non-canonical scalars were refused 7 of 7, non-canonical `x` 5 of 5 where applicable, and `-P` parses but fails to verify. Two weaknesses turned up. gnark's reader ignores a trailing byte, so AGC must use a strict fixed-length codec. A hostile length field crashed 0.14.0 with a fatal out-of-memory, and **0.16.4 returns a clean error** (M-5, M-6). That is encoding only. Whether a third party can derive a second valid PLONK proof without the witness was not tested, and I found no source saying so.

## Other candidates

| Candidate | Result | Why |
|---|---|---|
| UltraPlonk | **Cut, fails a gate** | Removed from `bb`, so no maintained upstream (M-8) |
| Noir compiled to gnark | Not found | No confirmed maintained backend in one search; would keep the circuit language. Weak evidence |
| halo2-KZG | Not measured | The only plausible middle path, with custom gates; byte counts conflicting or weak [22] |
| fflonk | Cut on paper | 4 G1 + 15 F, about 608 B by my arithmetic, bigger than PLONK and slower to prove [22] |
| STARK, IPA | Cut | Measured IPA 15,360 B (`docs/research/spike-proof-size.md`); both far above the size priority |
| Aggregation, folding | Already closed | Cost or a folder that sees witnesses (`docs/research/spike-proof-size.md`) |

**Mobile evidence is thin.** I found Groth16 timings on a Samsung S23U through rapidsnark, 0.85 s for Keccak256 [23], from a fork's README. I found no published Noir or `bb` phone figures, nor per-device memory data. So M-3 and M-11 are the best data available.

## The rework

`[MEASURED]` from `git ls-files`, excluding `bench/` and `docs/`: the `bb` API appears in 49 tracked files, the vk and canary in 24, the codec in 20, Poseidon2 in 75, `nargo` and Noir in 55, with overlaps, and many are test records.

**Rust verifier: not solved.** `sp1-verifier` 4.2.1 claims to verify gnark proofs in Rust [24][25]. On this spike it panicked on PLONK keys and returned `InvalidData` on Groth16 proofs, because its parser is tied to an older gnark layout (M-12). Its code is a starting point, but **AGC would own a consensus verifier**, which the audit must cover. Bridging Go into the node would avoid that, at the cost of Go in the consensus build.

**PLONK estimate `[ESTIMATE]`, 35-45 points:** decision and frozen format 1; the circuit and its 739 lines of tests ported 8; Rust verifier and strict codec 5-8; native Poseidon2 replacing the `bb` child in node and wallet 5; wallet prover on desktop and Android 5-8; node wiring, canary, pins 5; ten-node run 3; attacks redone 3-5; documents 2. This replaces Heiko's earlier 25-40. Against 72.5 points open on the board today, that is large. **One thing comes back:** the dead-hasher failure class of Stories 13.1, 13.10 and 13.13 goes away with the `bb` child.

Groth16 is the same, plus operating ceremonies. `bb` with trims is about 8-13 points, plus the version bump and its re-review.

## The matrix

Scores 1-5, weights agreed at the plan gate. **Re-weight it yourself; the top two are within a point.**

| | Weight | `bb` + trims | PLONK + trims | Groth16 + trims | UltraPlonk |
|---|---|---|---|---|---|
| Size | 35 | 1.5 | 4.5 | 5 | 3 |
| Speed | 20 | 5 | 2.5 | 4 | 3 |
| Security record and maturity | 20 | 3 | 4 | 3.5 | 1 |
| Setup trust | 10 | 5 | 5 | 2 | 5 |
| Migration cost | 10 | 4.5 | 2 | 1.5 | 1.5 |
| Lock-in | 5 | 3 | 3 | 2 | 1 |
| **Total of 100** | | **64.5** | **74.5** | **74** | **51** (fails a gate) |

## The strongest arguments against the pick

These are my own attacks in the room's voices. **The room has not sat on this report**, so treat them as a brief for it.

- **Jean: 14 s excludes the people AGC is for.** The city roster is worldwide, and budget phones are common where the mission matters most. Worse, merging takes 27 s and 287 MB there. The 2.5 s figure flatters PLONK.
- **Heiko: the pick swaps a reviewed stack for a verifier you write yourselves,** weeks before a freeze, with no audit funding today (`docs/audit-funding.md`). `bb`'s pre-release status is real, but 13 stories of review have gone into it.
- **Ege: the bytes don't hurt yet.** At 1M wallets, today's 6,920 B is under 0.01 TB a month. I-11 and D-222 already allow a smaller proof later as a new list. Launching on `bb` keeps the option, and a better prover may exist by then. The counter: that is a hard fork on a live chain, and two audits rather than one.
- **Jawad: 14 of 14 parity cases is not soundness,** the port has had no under-constraint review, and gnark's "validate proof structure" fix shows even its own verifier needed hardening in 2026.

**Runner-up, and when it wins:** `bb` with trims and relay, then a later move through D-222, wins if 14 s is unacceptable, or if the rework or a second-audit budget can't be justified now.

**Cheapest hedge:** keep I-11 true on every path. That preserves the later move in either direction.

## What is still unknown

| Question | How to answer | Cost |
|---|---|---|
| Real budget phone and real app | Build an Android app; borrow a phone | Moderate; needs a device |
| Key loading in gnark and Groth16 on slow cores | Test the raw key format | Small |
| Can PLONK get under 2^15 and halve its time? | Hand-tune Poseidon2 gates; about 720 per permutation looks like the floor, so unlikely | Small |
| halo2-KZG on the real circuit | Another spike | Moderate |
| DW-555, is AGC exposed? | Jawad's forger, about a day (M-10) | Small |
| A Rust PLONK verifier's real speed | Write it | Moderate |
| Third-party second proof under PLONK | Heiko's literature check | Small |
| Room review of this report | A sitting | Small |

**Staleness:** this field moves. Re-check gnark and `bb` advisories before acting, and refresh this report if it is more than two quarters old.

## Sources

Accessed 2026-11-06. Evidence level is noted where one source carries a claim.

| # | Source |
|---|---|
| 1 | [Barretenberg, ZK catalog (l2beat/ethbeat)](https://ethbeat.org/zk-catalog/barretenberg) |
| 2 | [GHSA-2hc8-mq24-76v2, Aztec, 2026-10-08](https://github.com/AztecProtocol/aztec-packages/security/advisories/GHSA-2hc8-mq24-76v2) |
| 3 | [Shield security page](https://support.shield.human.tech/security), single source, not read at primary |
| 4 | [OpenZeppelin, Linea prover audit, 2024-06](https://www.openzeppelin.com/news/linea-prover-audit) |
| 5 | [Least Authority, gnark library, 2024-09](https://leastauthority.com/blog/gnark-cryptographic-library/) |
| 6 | [Least Authority, Linea crypto beta, 2024-11](https://leastauthority.com/consensys-software-inc-linea-zkevm-crypto-beta-v1-final-audit-report) |
| 7 | [zkSecurity, gnark std, 2024-05](https://go-mod-viewer.appspot.com/github.com/consensys/gnark@v0.11.0/audits/2024-05%20-%20zksecurity%20-%20gnark%20std.pdf) |
| 8 | [GO-2023-2119, gnark PLONK Fiat-Shamir](https://osv.dev/vulnerability/GO-2023-2119) |
| 9 | [Zellic, gnark Groth16 commitments bug](https://www.zellic.io/blog/gnark-bug-groth16-commitments) |
| 10 | [NVD, CVE-2024-45039](https://nvd.nist.gov/vuln/detail/CVE-2024-45039) |
| 11 | [gnark CHANGELOG](https://raw.githubusercontent.com/Consensys/gnark/master/CHANGELOG.md) |
| 12 | [IETF pairing-friendly curves draft](https://www.ietf.org/archive/id/draft-irtf-cfrg-pairing-friendly-curves-11.html) |
| 13 | [Zellic, BN254 security level](https://reports-old.zellic.io/publications/singularity/sections/bn254-security-level-bn254-security-level) |
| 14 | [BN254 notes, hackmd](https://hackmd.io/@jpw/bn254) |
| 15 | [ark-srs crate](https://docs.rs/crate/ark-srs/latest) |
| 16 | [Semaphore, trusted setup](https://docs.semaphore.pse.dev/trusted-setup) |
| 17 | [Zcash trusted setup, librustzcash docs](https://dannywillems.github.io/librustzcash/trusted-setup) |
| 18 | [Semaphore V4 ceremony, same page as 16](https://docs.semaphore.pse.dev/trusted-setup) |
| 19 | [PSE retrospective on trusted setups](https://pse.dev/blog/retrospective-trusted-setups-and-p0tion-project) |
| 20 | [Sui, on the malleability of Groth16](https://blog.sui.io/malleability-groth16-zkproof/) |
| 21 | [Transaction malleability of Groth16, ethresear.ch](https://ethresear.ch/t/transaction-malleability-attack-of-groth16-proof/15881) |
| 22 | [Fflonk and proof-length table, hackmd](https://hackmd.io/@sin7y/rkSZyZbvY) |
| 23 | [mopro fork README](https://proxy-dev.blitzz.co/proxy/123456/github.com/0x365/mopro), weak, a fork |
| 24 | [Succinct, off-chain verification](https://docs.succinct.xyz/docs/sp1/generating-proofs/off-chain-verification) |
| 25 | [gnark-bn254-verifier](https://lib.rs/crates/gnark-bn254-verifier) |

## Measurements in this repo

| # | What | Where |
|---|---|---|
| M-1 | Real circuit in gnark, parity 14 of 14 on 0.14.0 and 0.16.4 | `bench/plonk_spike/`, `results/parity.txt` |
| M-2 | Laptop, interleaved | `results/interleaved_raw.txt` |
| M-3 | A36, all three provers | `results/phone_a36_raw.txt`, `phone_a36_groth16_raw.txt` |
| M-4 | Aztec setup in gnark | `aztec_srs.go` |
| M-5 | Encoding probe, 0.14.0 | `results/malleability_plonk.txt` |
| M-6 | Encoding probe, 0.16.4 | `results/malleability_plonk_v0.16.4.txt` |
| M-7 | Groth16 port | `groth16.go` |
| M-8 | UltraPlonk | `archive/experiments/noir-proof-size/README.md` section 3 |
| M-9 | Hobbyist model | `results/hobbyist_model.txt` |
| M-10 | DW-555 evidence | an internal security record (not published) section 4 |
| M-11 | Slow-core runs | `results/phone_a36_lowend_cores.txt` |
| M-12 | `sp1-verifier` attempts | This record; scratch build not kept |
| M-13 | `bb` trims | `bench/note_merge_pricing/` |

## Ceremony sources, added 2026-11-06

- [Completion of the Sapling MPC, ECC](https://electriccoin.co/blog/completion-of-the-sapling-mpc); [Announcing the Sapling MPC, ECC](https://electriccoin.co/blog/sapling-mpc)
- [Zcash counterfeiting vulnerability remediated, ECC](https://electriccoin.co/blog/zcash-counterfeiting-vulnerability-successfully-remediated)
- [Penumbra summoning ceremony, phase 2](https://penumbra.zone/blog/summoning-ceremony-phase-2); [deep dive](https://penumbra.zone/blog/summoning-ceremony-deep-dive)
- [Bringing Halo 2 to Zcash, ECC](https://electriccoin.co/blog/announcing-zip-224-bringing-halo-2-to-zcash); [NU5 goes live, CoinDesk](https://coindesk-coindesk-prod.cdn.arcpublishing.com/tech/2022/05/31/zcashs-nu5-upgrade-goes-live-boosting-privacy-and-removing-trusted-setups/); [Decrypt on NU5](https://decrypt.co/101762/zcash-nixes-trusted-setup-enters-new-era-with-major-network-update?amp=1)
- [Tornado Cash ceremony completed, The Block](https://www.theblock.co/linked/65115/ethereum-tornado-cash-trusted-setup-ceremony)
- Ignition dates and count: source 1 above and [AztecProtocol ignition verification](https://awesome.ecosyste.ms/projects/github.com%2Faztecprotocol%2Fignition-verification)
