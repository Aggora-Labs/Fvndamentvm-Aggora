# A short history of AGC

This file tells a newcomer how AggoraCoin (AGC) reached its present design, era by era, with dates and decision numbers. It is a factual record up to 2026-12-12: the project had not reached genesis, and nothing in it had been externally audited.

AGC's purpose has not changed throughout. Coins lose value while they are held, and the lost value goes to a city that the holder chooses. What changed is the base underneath: first a fork of Monero, then a program on Aleo, then a chain of its own. Entries such as D-8 are decisions in `docs/decisions/decision-record.md`. Reviews mentioned below were internal AI-assisted reviews unless stated otherwise.

## Timeline

| Date | Event | Decision |
|---|---|---|
| to 2026-09-12 | AGC is designed as a fork of Monero | D-1 ends it |
| 2026-09-17 | Scope reset; Aleo becomes the base | D-2, D-3, D-5 |
| 2026-09-18 | AGC becomes its own chain, merge-mined with Monero | D-8 |
| 2026-09-23 | Tari v6.0.0 chosen as the code to fork | D-20 |
| 2026-10-04 | City payouts redesigned without judges | D-45 |
| 2026-10-08 | The Foundation is added; one normative specification | D-66, D-67, D-78 |
| 2026-10-18 | The node runs only AGC's own note model | D-110, D-123 |
| 2026-11-06 | PLONK on gnark replaces UltraHonk | D-233, D-234 |
| 2026-11-13 | 60-second blocks; final list of 28,414 cities | D-805, D-808 |
| 2026-11-28 | City amounts follow population, land and GDP | D-843 |
| 2026-12-05 | Authority keys become hybrid post-quantum keys | D-844 |
| 2026-12-09 | Private-note cutover | D-848, D-900, D-904 |

## The Monero-fork era (to 2026-09-12)

The first design was a modified Monero. It minted the same amount to every city, and used four mechanisms named Air, Water, Earth and Fire, several of which moved value to or from miners. The dated records in `archive/eras/monero/` run from August 2026.

It failed on size. A payment had to prove membership of the city list inside its own proof, and that cost grew with the number of cities: 937 KB an output and 75 ms to verify at 15,000 cities. Every wallet also had to refresh its coins monthly. The estimated capacity was about 0.8 to 1.1 transactions a second (`archive/eras/monero/L2-layer-considerations.md`). On 2026-09-12 the founder decided to leave Monero (D-1).

## The Aleo era (2026-09-17 to 2026-09-18)

The move to Aleo came with a reset. Phase 1 was cut to three mechanisms: deposits to cities, decay of held coins, and payouts from a city to a person for work (D-2). The system was split in two: a social layer decides, and the chain holds money and enforces arithmetic (D-3). A holder now declares a city instead of proving one, which removed the cost that had ended the Monero design. The element-named mechanisms were set aside (`archive/eras/aleo/reset-2026-09-17.md`).

Two results outlived this short era. The decay factors became a frozen table (D-6). The rate became a flat 0.5% a month with no upkeep transactions (D-7), replacing a rate that rose with age.

Measurement then retired the base. Every fee would have been paid in Aleo's currency. At a billion wallets the network would have been 7.7 times over capacity. A second layer would have cost about 10 million US dollars a year in cloud proving, with an operator who saw every payment (D-5, `archive/experiments/aleo-l2-cost/`).

## AGC's own chain (from 2026-09-18)

D-8 made AGC a separate proof-of-work chain, merge-mined with Monero, with all fees paid in AGC. Users prove their own payments and every node checks every proof. In the same days the economy was settled. Cities were placed in five population zones (D-9), miners received a block reward again (D-10, D-11), and the economy was declared final (D-13). There is no premine.

The node began as a fork of Tari v6.0.0 (D-20). By 2026-10-18 AGC's own note model was the only one on every network, and Tari's Mimblewimble transaction model had been retired from the live path (D-110, D-123).

Three design changes from this period still shape the system:

- **City payouts (D-45, 2026-10-04).** Panels of judges were removed. Each city has one signing key, later steps of a job are linked by a hash chain, and a city may commit at most 10% of its available balance a month. City balances never decay.
- **The Foundation (D-66 to D-74, 2026-10-08).** A public account mints 3,000,000 AGC a year for people who spread the use of AGC. The founder directs it. This amended the earlier promise of "no founder reward", and the project says so openly. Its balance decays to 300 cities a month.
- **Terms (D-208, D-211, 2026-10-22).** City deposits were first given an end date, at year 100 and then at year 25. That was replaced by 25-year terms with no end date. The Foundation may adjust city rates at each term boundary, within a ceiling.

Since D-78, `docs/mechanisms.md` has been the only place where the constants of the four mechanisms are defined.

## From Noir to PLONK (2026-11-06 to 2026-11-14)

The first working payment used a Noir circuit with the UltraHonk proof system. A payment was first measured with a 14,656 B proof, which a change of hash function cut to 8,000 B (D-22). Compressing curve points brought the whole payment to 6,920 B (D-33).

On 2026-11-06 the founder chose PLONK, as implemented by the gnark library, on an existing public setup (D-233). Groth16 was smaller, but it needs a new setup ceremony for every circuit change. The payment fell to 778 B, with a separate circuit for spending two notes at once (D-234). The node and wallet switched in Story 14.8, confirmed on 2026-11-14 (D-146). A proof takes about 1.9 ms to verify (measured).

## Block time (2026-11-13)

The chain inherited Monero's 120-second target, and an early measurement confirmed that AGC could set its own pace (D-21). On 2026-11-13 the founder chose 60 seconds, frozen once (D-805). Story 1.25 then recalculated every figure expressed in blocks. An epoch became 43,200 blocks and the permanent tail reward 300 AGC a block, while yearly amounts stayed the same (D-815, D-816).

## The city list and its amounts

| Date | Cities | Deposits a year | Decision |
|---|---|---|---|
| 2026-09-18 | 34,100 | about 307.9 million AGC | D-9 |
| 2026-11-13 | 28,536 | 289.1 million AGC | D-806 |
| 2026-11-13 | 28,414 | 229,836,200 AGC | D-808, D-809 |
| 2026-11-28 | 28,414 | 236,732,605 AGC | D-843 |

The second list replaced a general place-name database with one built first from United Nations data, and the third resolved duplicates country by country. D-809 set zones by the population of a city's region and capped any country at 9% of the total. D-843 replaced that flat cap. A country's amount now also depends on its land and its GDP a person, and a tighter ceiling applies to countries with little land for each resident. Whatever a ceiling removes is not minted. The city list and each city's yearly amount are frozen until the first term boundary, 25 years after genesis.

## Quantum readiness and the private-note cutover (2026-12-05 to 2026-12-09)

On 2026-12-05 every authority key, meaning the city, Foundation and founder checkpoint keys, became hybrid. Each signature now needs both an Ed25519 half and a hash-based SLH-DSA half (D-844). The project also wrote a response plan for a quantum break, measured two hash-based proofs, both far too large for everyday use, and specified an emergency spending mode to be built after genesis (D-845, D-849, D-900).

The note encryption changed as well. An earlier decision had accepted that a future quantum computer could read old payments (D-804). It was reversed for all payments after genesis (D-848). A payer and payee now perform one hybrid handshake, with ML-KEM-512, and derive later keys from it.

That change was combined with two privacy changes in a single cutover, Story 24.7a, merged on 2026-12-09 (D-904, D-909). A payment no longer publishes how long its note was held, and no longer marks which output is the change. A repeat payment is 751 B with one input or 793 B with two. A first payment to someone carries an extra 800 B. The city, the decay owed and the fee remain public, and `docs/design.md` states what they can reveal (D-923).

**AGC is not quantum-safe.** The payment proof still rests on an elliptic curve that a large quantum computer would break.

## What is left before genesis

The position on 2026-12-12, from the project's story board and D-919:

1. **Consensus work.** Make every consensus rule an input to the genesis identity (Story 1.27), and finish the ten-node runs of the difficulty rule. The surge factor was lowered from 10 to 3 on 2026-12-11.
2. **Key ceremonies.** The real hybrid authority keys (Story 23.8) and the 28,414 city keys (Story 23.9) do not exist yet. Mainnet and testnet hold placeholders.
3. **An outside reader** for the consensus changes (Story 17.29), then the specification freeze (Story 1.12).
4. **Network evidence.** Most tests ran on ten nodes on one machine, which shows agreement but not real-world propagation. In one private run, on 2026-12-11, an unmodified P2Pool release mined blocks that AGC and a Monero test chain each accepted. No public pool has been involved, and tests over real links between hosts remain.
5. **A public test network** (Epic 6): independent operators, sustained load and open attack.
6. **External audits** of the circuits and of the consensus code, with fixes, then a reproducible genesis (Epic 7). Invariant I-9 forbids a mainnet launch without external review, and no internal review replaces it.

Ideas that remain possible after that are listed in [ideas/future-ideas.md](ideas/future-ideas.md).

## Sources

`docs/decisions/decision-record.md`, `docs/design.md`, `docs/mechanisms.md`, `docs/economy.md`, `docs/security/quantum-playbook.md`, `docs/security/quantum-emergency-mode.md`, `archive/eras/monero/README.md`, `archive/eras/monero/L2-layer-considerations.md`, `archive/eras/aleo/README.md`, `archive/eras/aleo/reset-2026-09-17.md`, `archive/eras/aleo/base-comparison.md`, `testnet/results/story-19-16/README.md`, an internal planning record (not published), `docs/decisions/ledger.md`.
