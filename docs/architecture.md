# Architecture

This page explains how AGC's parts fit together. It is an introduction, not the specification: [`mechanisms.md`](mechanisms.md) and [`design.md`](design.md) decide.

## The idea

People hold and spend AGC privately. Coins that sit still lose 0.5% a month, and that value goes to a city chosen by the holder. Cities spend it by paying people for work. Two layers keep this honest:

- The **social layer** (aggora.org, outside this repository) decides who is paid for what.
- The **chain** (this repository) holds the money and enforces arithmetic. It never judges whether a decision was fair.

Only signed messages cross between them, carried by users' wallets. There is no bridge and no oracle.

## Components

```mermaid
flowchart LR
  subgraph User
    W[agc-wallet<br/>wallet/] --> P[agc_prover<br/>circuits/plonk/]
  end
  subgraph Node[agc_node: node/]
    M[Mempool] --> V[Validation]
    V --> S[(State: note tree,<br/>nullifiers, city counters)]
    V --> PV[plonk-verifier/]
    V --> R[reference/phase1-math<br/>and constants/]
  end
  W -- payment, 751 B --> M
  W -- scan blocks --> S
  Mi[Miner] -- block template --> M
  Mi --> X[Monero, merge-mined]
  Node <-- blocks and payments --> Peers[Other nodes]
```

| Part | Role |
|---|---|
| `node/` | Forked from Tari v6.0.0. Networking, sync and storage are largely Tari's; blocks, validation and state are AGC's |
| `wallet/` | Keeps keys and notes, scans blocks, builds payments. It trusts the node you point it at for some answers, and says which ([`wallet/README.md`](../wallet/README.md)) |
| `circuits/plonk/` | Two circuits, for one or two input notes, and the prover the wallet runs |
| `plonk-verifier/` | A strict decoder and verifier, compiled into the node with the verification keys |
| `reference/phase1-math/` | The consensus arithmetic. The node calls it, so a failing test there means the specification is wrong |

## A payment, step by step

1. The wallet picks a **note** it owns. Notes are commitments in a tree of depth 40, and only the owner can recognise theirs.
2. It works out how much the note has decayed (`owed`) from the frozen table.
3. The prover makes a zero-knowledge proof that the note exists, that the wallet may spend it, and that the amounts balance after decay and fee.
4. The wallet sends the payment: the proof, a **nullifier** that marks the note as spent, two new commitments, their encrypted contents, and the public values `city`, `owed` and `fee`.
5. Every node verifies the proof (about 2 ms), checks that the nullifier is new and the fee is high enough, and relays the payment.
6. When it is mined, `owed` is added to the city's public counter and the new notes join the tree.
7. The recipient's wallet scans the block and recognises its note.

**Hidden:** sender, recipient, amount and how long the note was held. **Public:** the city, `owed`, the fee, and which block it was in. What an observer can infer from those is stated in [`design.md`](design.md) §7.

## The four mechanisms

| | Mechanism | In one line |
|---|---|---|
| 1 | City deposits | Every roster city accrues a yearly amount fixed at genesis |
| 2 | Demurrage routing | Decay from each spent note goes to the holder's chosen city |
| 3 | Staged payout | A city's key awards a job; the worker releases payment in stages |
| 4 | The Foundation | A public account mints a fixed amount a year, and what it does not pay out decays to cities |

A city holds **no coins**. It has two counters, credited and paid, and coins are minted when it pays. That is why a city's balance never decays and cannot be stolen as a coin could.

## The chain

- One block a minute; an **epoch** is 43,200 blocks, about a month. Decay is counted in epochs.
- Proof of work is RandomX, merge-mined with Monero, so AGC does not need its own miners from the first day.
- Miners earn a block reward and fees.
- Early on, the founder can sign checkpoints that vouch for history. A checkpoint cannot move money ([`security/launch-security.md`](security/launch-security.md)).

## Networks

| Network | State |
|---|---|
| **LocalNet** | Runs on your own machine at difficulty 1 with published, worthless keys. Use this one |
| **TestNet** | Configured but not running; its city keys are placeholders |
| **MainNet** | Not launched |

## Where consensus lives

[`toolchain/consensus_paths.txt`](../toolchain/consensus_paths.txt) lists every file whose change can split the chain, and [`consensus-register.md`](consensus-register.md) lists the rules with their tests. Changes there need an [improvement proposal](../proposals/README.md).
