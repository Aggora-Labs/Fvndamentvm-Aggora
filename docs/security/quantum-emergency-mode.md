# The quantum emergency mode: the rules, written now, built after genesis

> `[CANDIDATE]`. Written 2026-12-07 for Story 24.6 (D-847, D-848, D-849, D-900). **Nothing here is built, run or tested.** It is **not** a rule of the chain, and it is **not** in [`mechanisms.md`](../mechanisms.md). One session wrote it and attacked it once (section 9). One independent read of commit `c47eb4b5` followed (2026-12-07); its corrections are applied and were **not read again**. It is not external review (**I-9**). ⛔ **AGC is not quantum-safe** (D-844), and this mode does not make it so.

> ⛔ **Even as repaired, this mode can lose coins.** Read section 6 and section 7 before relying on any sentence above them.

**How to read it.** **RULED** means a decision record says it; the record is named. **PROPOSED** means this story added it. Neither the room nor the founder has ruled a PROPOSED item. **[DERIVED]** is arithmetic or reasoning done here and checked by nobody else. Constants are quoted; `mechanisms.md` §2 is where a mechanism constant is defined. Why the mode exists, and when it is switched on, are in [`quantum-playbook.md`](quantum-playbook.md).

---

## 1. What it is

A way to move a note with **no proof and no elliptic curve**. The holder shows the note's opening and the spend key in the clear. Every node recomputes the hashes (D-847).

- **Off at genesis.** It is switched on only by a later release, from a height (D-848 item 3). `A` is the last height under the old rules, as in the playbook. From `A + 1` every BN254 payment is refused and the mode is on.
- **Two steps.** A **registration** names, under a seal, where one spend key's coins must go. Much later a **reveal** shows the key and moves a note there.
- **No privacy** for what it moves (D-848 item 4, section 9.8).
- **It rests on Poseidon2.** Poseidon2's margin is not established (`crypto-assumptions.md` §6 item 1).
- **It is per spend key, not per wallet.** D-847 says "per wallet". **[DERIVED]** The id is a hash of `sk`, and a wallet holds more than one `sk`: the address key, and one key for each award (`wallet/src/keys.rs`, `sk_C`). Each needs its own registration.

**Terms.** `sk`: a spend key. `pk = Poseidon2(TAG_PK, sk)`. `cm = Poseidon2(TAG_NOTE, pk, amount, r, stamp)`: a note commitment (`circuits/plonk/REGISTRY.md` §2). `nf = Poseidon2(TAG_NULLIFIER, sk, cm, r)`: its nullifier **after Story 24.7a** (RULED, D-900 item 2, under the name Story 24.7, since split; today's code computes it without `r`).

**New hash roles, PROPOSED.** Node only. No circuit and no verification key. Each gets its own tag, registered in `circuits/plonk/REGISTRY.md` when built.

| name | value |
|---|---|
| migration id `mig` | `Poseidon2(TAG_MIGRATE, sk)` (RULED as a form, D-847) |
| seal | `Poseidon2(TAG_SEAL, sk, destination, city)` (RULED as `H(tag, sk, destination, city)`, D-849 item 1) |
| output blinding | `r_out = Poseidon2(TAG_EMERGENCY_NOTE, cm)` |
| registration work | a hash over every other byte of the registration and the hash of its anchor block |

---

## 2. The registration

**Contents.** Sizes are **[DERIVED]** and PROPOSED. D-847's "about 80 B" is older than the seal.

| field | bytes |
|---|---|
| `mig` | 32 |
| `destination`: a `pk'`, hash-owned (`pk' = Poseidon2(TAG_PK, sk')`) | 32 |
| `city` | 2 |
| `seal` | 32 |
| anchor height (PROPOSED) | 8 |
| work nonce | 8 |
| **total** | **114** |

**A block accepts it only if all hold**, cheap checks first:

1. The height is at least `A + 1`.
2. The anchor is an ancestor block, no older than the anchor window (PROPOSED), and the work meets the target. RULED: a small hash-based proof of work (D-848 item 3). The anchor is PROPOSED.
3. `mig` has no recorded winner yet (section 3.2). PROPOSED.
4. These exact bytes are not already a live registration. PROPOSED.
5. `destination` is a canonical field element and is **not** the `pk` of a key already revealed. PROPOSED.
6. `city` is one a payment may name at this height (the same check a payment gets).
7. The block holds at most `CAP` registrations (RULED that a cap exists, D-848 item 3; the value is open).

**It carries no money and pays no fee** (D-848 item 3). The first reveal of the key pays for it (section 3.4).

**The cap's bound (RULED, D-849 item 1, DW-1687):** `CAP × registration size + 92 ≤ 27,230`. 27,230 B is the median floor and 92 B is the unpaid coinbase and counts at list-set version 0 (`fees.md`, "Block weight", and §9). **[DERIVED]** Each new body list adds a 4 B count. With one list for registrations and one for reveals the figure is **100 B**, not 92. At 114 B a registration that allows at most **237**. PROPOSED value: **100** (11,400 B of registrations, 11,500 B of a floor block with the unpaid bytes; at 1,440 blocks a day, 144,000 keys a day; 100 million keys take about 1.9 years).

**Expiry (RULED that an unrevealed registration expires, D-848 item 3; the length is open).** PROPOSED: **43,200 blocks** (one mainnet epoch, `mechanisms.md` §2) after its height. Section 9.5 says what any finite value costs.

---

## 3. The reveal

**One reveal moves one note.** PROPOSED. D-847 sketched `sk` plus a list of notes. Section 9.1 says why a list is unsafe.

| field | bytes |
|---|---|
| `sk` | 32 |
| `amount` | 8 |
| `r` | 32 |
| `stamp` | 4 |
| leaf index | 8 |
| **total** | **84** |

The reveal names **no destination, no city, no fee, no output**. It has **no byte a miner can choose**.

### 3.1 The delay (RULED, D-849 item 1; DW-1683, DW-1686)

A reveal in the block at height `h` is valid only if **both** hold:

- `h ≥ A + 1,441`; and
- the key has a recorded winner, **or** its winning registration is at height `≤ h − 1,441`.

1,441 is one more than `MAX_REWIND_DEPTH` (1,440 blocks, `mechanisms.md` §2). It replaces D-848's 10 blocks. It is a minimum.

**What it defends.** By the time a reveal can be mined, neither `A` nor the winning registration can be removed by a reorg a node will follow.

### 3.2 The winner (RULED, D-849 item 1; DW-1680)

The **winner** for `sk` is the **earliest live registration** with `mig = Poseidon2(TAG_MIGRATE, sk)` whose seal **opens**: `seal = Poseidon2(TAG_SEAL, sk, its destination, its city)`. Earliest means lowest block height, then lowest place in the block. A registration whose destination equals `pk` never opens (PROPOSED).

- The first accepted reveal of `sk` **records** the winner: its destination and city.
- Every later reveal of the same `sk` uses that record. Nobody can change it.
- **A recorded winner never expires** (RULED: a revealed registration never expires). Notes that reach this key later (a coinbase, a release, a Foundation payment) still go only to that destination.

**What it defends.** Someone who copies a pending registration and puts in his own destination cannot make a seal that opens, because he has no `sk`. Someone who learns `sk` from the owner's reveal can only register **later**. His own reveal then pays the **owner's** destination.

**Cost to a node.** It checks the seals of the registrations that share `mig`, oldest first, until one opens. It MUST do this after the cheap checks. It MUST remember, for each `sk` (keyed by `mig`), **how far it has searched and the result, including "none opened"**, and continue from there; a rewind discards what it undoes (section 9.6).

**The first record can be refused (PROPOSED, section 9.4).** If the winner's destination is the `pk` of a key that already has a recorded winner, the reveal that would first record this winner is **refused**. The node never skips to a later registration.

### 3.3 Which notes

All of these hold:

- `sk`, `r` are canonical field elements.
- The leaf at that index is `cm`, computed from `pk`, `amount`, `r`, `stamp`.
- `nf` is not in the nullifier set. The same one set that payments use (I-11).
- `stamp` is not later than the block's epoch.

The node reads the leaf from its own copy of the tree. No path travels with the reveal. A note that an earlier reveal created may move again, after its own key's registration and delay.

### 3.4 What the node derives (RULED, D-849 item 1; DW-1685)

| value | rule |
|---|---|
| `age` | the block's epoch − `stamp` |
| `owed` | the minimum for `amount` and `age` from the frozen `k` table (`design.md` §4.1) |
| `city` | the winner's. If that city may not be named at this height, the next city id upward that may, wrapping at the end (PROPOSED, section 9.1) |
| `fee` | **exactly** `FEE_PRICE_PER_BYTE` × the reveal's bytes (894 a byte, `fees.md` §9). The **first** accepted reveal of a key also pays for the winning registration's bytes (RULED: the reveal pays for both steps, D-848 item 3) |
| output amount | `amount − owed − fee`. It MUST be greater than zero, or the reveal is refused |
| output note | `cm' = Poseidon2(TAG_NOTE, destination, output amount, r_out, block's epoch)`, tag field all zero |

**[DERIVED]** A reveal's fee is 75,096 base units (about 0.000075 AGC). The first reveal of a key pays 177,012 (about 0.00018 AGC).

**Effects, all or none:** add `nf` to the set; charge the cap (section 4); credit `owed` to the city's inflow counter; pay `fee` to the miner as a payment's fee is paid; append `cm'` (to the new pool's tree, if the fork keeps two); record the winner if it is the first.

**What it defends.** A miner cannot raise the fee, pick the city, change the amount or make an output the owner cannot spend. He can include the reveal or leave it out, and he picks its place in the block and, by delaying it, the epoch it is judged in.

---

## 4. The joint cap (RULED, D-849 item 1; DW-1682)

Notes forged before `A` have openings their forger knows. **They pass every check in section 3.** So the activating fork MUST enforce the joint budget of [`soundness-break-playbook.md`](soundness-break-playbook.md) §2 step 9:

```
X + Q + D <= V          V = pool(A) + K_A
```

- `X`: the **gross** `amount` of every reveal of a leaf that existed at the end of block `A`.
- `Q`: the coinbases of blocks at or below `A` that mature after `A`.
- `D`: what cities draw after `A` from claims they held at `A`.
- A reveal of a leaf appended after `A` is **not** charged to `X`. Its value is already counted, or it is new.
- A reveal that would break the budget is refused whole. There is no part payment.

**This rule is not complete on its own.** The playbook leaves three rules to the fork: which part of a city's claim is drawn first, how a draw falls through to the mint when the budget is full, and how in-flight coinbases are repaired (its §12). The release that builds this mode MUST decide all three. `V` must be the same on every node (its §8).

**The order inside a block is fixed (RULED for crossings, `soundness-break-playbook.md` §2 step 9):** the matured coinbase, then credits and draws, then reveals. Otherwise what fits under the budget would depend on where a block builder put it.

⛔ **The cap holds only while every later hidden-amount list refuses leaves below the leaf count at `A`** (a new tree, or an in-circuit index check) **and excludes revealed keys.** Otherwise a forged old note is spent privately and is never charged.

**What it defends.** The total supply, on the condition above. **Not** any holder (section 6). D-848 item 4's claim that what was minted is detectable is **withdrawn** (D-849 item 1).

---

## 5. State a node keeps, and what the block carries

| state | size | how long |
|---|---|---|
| live registrations, indexed by `mig` | at most `CAP` a block | until expiry. **[DERIVED]** at `CAP` 100 and 43,200 blocks: at most 4.32 million rows, about 490 MB before indexes |
| recorded winners: `mig` → destination, city, `pk` | about 100 B a key | for ever. Each one cost a fee |
| `A`, the leaf count at `A`, `V`, `X`, `Q`, `D`, each city's pre-`A` claim left | fixed, plus one number a city | for ever |
| nullifiers | the existing set | for ever |

All of it is undone by a rewind, like every other table.

**On the wire.** Two new body lists, appended last, through the list-set table (`design.md` §2.6; Story 17.20), each with its own `body_root` label, relay kind and id label, as `design.md` "Replacing the proof system" asks of a new list. The pruned record's layout for the new version must be written. No list carries a proof or a key.

**I-10: who can make a node dearer?** Anyone who fills the registration list, a miner included. He pays no fee, only the work. **[DERIVED]** At `CAP` 100 that is up to about 6 GB of block bytes a year. The cap and the expiry bound it. They do not remove it. This bends I-10 for as long as the mode runs.

**The wallet's duties (not consensus; the mode is unsafe without them).**

1. Stop sending at the warning, not at `A`.
2. Derive each destination key from the seed under its own label. **Never from `sk`** or anything a reveal shows. Use a fresh destination for each source key, and derive it so a restored wallet gets the same one.
3. Register. Wait until the registration is 1,440 blocks below the tip and `A` is too. **Never send a reveal before that.** Consensus cannot take a key back once it has been broadcast.
4. ⛔ **Confirm the registration, its depth and `A` on independently run nodes (your own full node) before revealing.** One node's word is not enough (section 9.1).
5. Check that the winner the chain would pick is its own registration, and that its destination is not a key already revealed.
6. Before broadcasting, check that the note's nullifier is unspent, that the note is larger than its `owed` plus fee, and that the cap has room for it. A refused reveal still shows `sk`.
7. Reveal soon after that, never near the expiry.
8. Register on **every** chain that shares the seed before revealing on any (section 9.1).
9. Do not reveal a destination key until the source key's recorded winner is more than 1,440 blocks deep (section 9.4).

---

## 6. What cannot be repaired

- **A nullifier burned before `A`.** A forged proof can publish the nullifier it copies from your pending payment. The note is dead (D-849 item 1; DW-1686).
- **Who loses under the cap.** The forger registers at `A + 1` too. He needs one reveal for a very large note. Honest holders need millions. They may lose most or all of what he can reach (`soundness-break-playbook.md` §12 limit 2).
- **A miner's censorship** (D-849 item 1). Censorship of a registration delays it. Censorship of a broadcast reveal until the registration expires **takes the coins** (section 9.5). The fee is exact, so the owner cannot outbid.
- **No miner is paid to include a registration** (D-849 item 1; DW-1687). A registration lane can sit empty.
- **A key someone else already holds.** The thief who registers first wins.
- **A key shown by a reveal that was refused** is exposed once its registration expires (section 9.5).
- **Coins that cannot move before the mode is built** (D-900 item 1). They stay their owner's. A nullifier burned before activation cannot be recovered.
- **Demurrage runs while coins wait**, and on a destination note that cannot yet be spent. It is settled when the note next moves.
- **Payments to others.** A reveal sends one key's notes to one destination. There is no change. A destination note can move again only whole, through a new registration of its key and another delay. Until a private proof that rests on no curve exists, there may be no ordinary way to pay.
- **A note smaller than its `owed` plus fee** cannot move.
- **Privacy already given away** (section 9.8).

---

## 7. D-849 item 1: which repairs work, and which do not

| repair | verdict **[DERIVED]**, on paper |
|---|---|
| The seal, earliest opening wins (DW-1680) | **Works** against a copier, while the owner's registration is live. A node must search the registrations that share `mig` |
| The node derives fee, `owed`, amount, output (DW-1685) | **Works only with one note a reveal.** With a list of notes, a miner still chooses which notes go and can split them, charging more fees. The ruling's words do not cover that |
| Delay of at least 1,441, none before `A + 1,441` (DW-1683, DW-1686) | **Works against a reorg**, for a node that holds the rewind cap, and for a wallet that waits |
| A revealed registration never expires (DW-1683) | ⛔ **Does NOT close censorship.** A censored reveal is not on the chain. So its registration is still unrevealed, and it expires. The thief, who read `sk` from the broadcast and registered at once, is then the earliest. **No ruled rule stops this** |
| The joint cap (DW-1682) | **Bounds supply only.** Needs three more rules (section 4) |
| `CAP × size + 92 ≤ 27,230` (DW-1687) | **Keeps the fee invariant**, with 100 B in place of 92 for two new lists. It does **not** pay a miner to include a registration |
| The reveal under D-900's nullifier (DW-1681) | **Narrows** the privacy loss. It does not remove it. It needs Story 24.7a built before genesis |

---

## 8. What genesis must keep, and what is built after

### Genesis keeps: no new byte, list, constant or activation height (D-849 item 1, D-900 item 1)

These already exist or are owed by another story. The mode depends on each.

1. **The nullifier `Poseidon2(TAG_NULLIFIER, sk, commitment, r)`** in both circuits, the node, the wallet and the model, and **one** nullifier set (D-900 item 2; I-11 as amended by Story 24.7a). ⛔ **It cannot be added after genesis.** Story 24.7a owns it. It is not built today.
2. The note commitment, the `pk` hash, the depth-40 tree and the `u64` leaf index (I-11; D-227).
3. Every inflow and outflow public (I-12), or `V` cannot be computed.
4. The header version and the list-set table (Story 17.20). A later constants entry keeps the genesis id; the test that guards the constants must be changed on purpose (`soundness-break-playbook.md` §11).
5. ⛔ **None of this mode's parameters may be a genesis manifest input** (DW-1253), **and none may become a `mechanisms.md` §2 row**: changing such an input changes the genesis id.
6. **Not a byte, but owed:** a validating node must keep every leaf by index. As read, today's node does (`chain_storage/notes.rs`, `commitment`). A node that kept only the tree's frontier (`fees.md`, "The lean node") could not check a reveal (DW-1693). Whether a pruned node keeps everything `V` needs is read, not run (`soundness-break-playbook.md` §8; DW-860).
7. **Wallet, before any MainNet address exists:** keys that differ between networks, MainNet included, and a wallet file bound to its network (D-902, DW-1690; built in the wallet by Story 24.7, `84e28944`, `[CANDIDATE]`), and the key separation of D-900 item 3. D-902 does not separate forks that share history.

### Built after genesis (D-900 item 1)

None of it is part of Story 1.12's freeze.

- The model in `reference/phase1-math`: winner choice, derivation, cap, expiry, rewind.
- The node: two body lists, their list-set row and constants entry, the new tables and store version, the `V` fold, the three cap rules of section 4, mempool lanes, relay, templates, pruned records.
- The wallet's route, with the duties of section 5.
- Tests, including: a copied `mig`; a reveal with several readings; a reorg at 1,440; censorship to expiry; a forged note against the cap; a second move; two keys that name each other; a lying node; a mutant that frees `r`.
- A rehearsal on a test network **with keys that hold nothing elsewhere**. External review (I-9).

No story exists for this work yet.

---

## 9. The attack on this document

One pass by the writing session, then one independent read, both on paper. **Closed** means a rule above stops it, as written, never tested.

### 9.1 Redirect

| attack | result |
|---|---|
| Copy `mig`, name my destination, be mined first | closed: the seal does not open |
| Learn `sk` from a reveal, register, reveal first | closed while the owner's registration is live: my reveal pays the owner |
| Rebuild a broadcast reveal with another fee, city or output | closed: the reveal carries none of them |
| Drop some notes of a listed reveal, or split it | closed only by one note a reveal (PROPOSED) |
| The winner's city is removed at a term end, so every reveal is refused for ever | found here. Repaired by the next-city rule (PROPOSED). Without it the coins are stuck |
| **The same seed on two chains.** Before D-902, `sk`, `ivk` and `sk_C` did not depend on the network (`wallet/src/keys.rs`, `secrets`, `award_secret`), so a reveal on TestNet, or on a fork that shares history, showed the MainNet key | closed between networks by D-902, built in Story 24.7 (`84e28944`, `[CANDIDATE]`): every network, MainNet included, has its own labels, and the `agc-wallet` commands that derive or spend hold a wallet file to its network. ⛔ **A fork that shares history, and a leaked seed phrase, stay open** |
| A key stolen before the warning | open: first registration wins |
| ⛔ **CRITICAL: a hostile node.** It keeps the registration off the network, reports it mined and reports it and `A` as 1,440 deep, receives the reveal, then registers its own destination with `sk`. A wallet trusts its node and checks no proof of work (D-803) | closed only by the wallet's duty 4: confirm on independently run nodes, ideally the holder's own full node. **No consensus rule can close it.** Found by the independent read |

### 9.2 Burn

A reorg below `A` after a reveal: closed by `h ≥ A + 1,441`. A copied nullifier from a pending payment before `A`: **open** (section 6). After `A` no BN254 list is accepted, so until another proof list exists a nullifier enters only by a reveal, which pays the winner. With D-900's nullifier, a forger cannot compute a nullifier from public note data alone: he needs `sk`.

### 9.3 Front-running

Of a registration: closed (above). Of a reveal: a copy is byte for byte the same, so it changes nothing. But once `sk` is public, anyone holding another note's opening can force that note to move (to the recorded or winning destination, at the owner's cost in fee and timing). Of the cap: **open**; the forger races everyone, and exact fees give no way to order the queue.

### 9.4 Moving a moved coin

Found here: two keys that name each other as destination would let anyone who read both keys push the coins back and forth, one fee each time, until nothing is left.

**The rule (PROPOSED, section 3.2):** the reveal that would first record a winner is refused if that winner's destination already has a recorded winner of its own. **[DERIVED]** So every recorded destination was unrevealed when it was recorded, the records point only forward in time, and no loop can form. A moved coin can still move again.

The first draft forbade any second move. This rule is the smaller repair, as the independent read proposed: one check when a winner is first recorded, no table of reveal-made leaves, and the mode keeps a second move. A leaf made after `A` is not charged to `X` again (section 4).

**Its cost.** The refused key's notes do not move while that registration is live, and its `sk` has been broadcast (section 9.5, the refused reveal). A node never skips to a later registration: after `sk` is public, a later one may be a thief's. With a wallet's own fresh destinations only the owner can reveal the destination first, so duty 9 avoids it. If the destination is another person's key, that person can cause it.

### 9.5 Reorg and censorship

- Reorg of up to 1,440 blocks after a reveal: the winner stands; the reveal is mined again. `owed` may differ if the epoch changed.
- **A node that syncs from nothing, or resyncs, has no earlier chain to hold to.** A heavier branch from below the registration, with a thief's registration, would be followed. **Open.** It is likeliest if hash power has left (`quantum-playbook.md` §6).
- **Censorship until expiry: open**, for any finite expiry. **[DERIVED]** At 43,200 blocks, a wallet that reveals as soon as it may has about 41,759 blocks left, about 29 days at 60 s. A majority must keep the reveal out for all of them. A wallet can add a second registration just before revealing, so the censorship must last longer. It does not end the attack. One accepted reveal of any note records the winner, and ends it once that reveal is more than 1,440 blocks deep.
- ⛔ **A refused reveal records nothing, and no censor is needed.** If every reveal of a key is refused (the cap is full, the note was burned, the note is too small, the destination was already revealed), `sk` has been broadcast and no winner is on the chain. When the registration expires, whoever read `sk` can register his own destination and take whatever of that key can still move, such as a coinbase or release that arrives later. **Open** (found here; DW-1683).
- Removing the expiry closes this. Then any miner can grow every node's state for ever: **[DERIVED]** about 6 GB a year at `CAP` 100. That fails I-10. **The room must choose between these.** This document does not.

### 9.6 Junk flood

- Registrations: bounded by `CAP`, the work and the expiry. A miner's own junk costs him no fee, only the work. A flood can crowd out honest registrations: **open**.
- The anchor stops work done long in advance (PROPOSED).
- Junk that shares a victim's `mig`, placed before the real one: each makes the node hash one more seal. **[DERIVED]** At most `CAP` × the blocks the real one was kept out. With seals that never open, under the attacker's own `sk`, it is up to 4.32 million seal checks (`CAP` 100 × 43,200) that no fee pays for, again on every try unless the node remembers "none opened". So it MUST (section 3.2).
- Invalid reveals: look up the winner or `mig`, the delay, the leaf and the nullifier before any search. Valid ones need a real unspent note and pay its fee. A pool keeps one reveal a nullifier.

### 9.7 Inflation

- Forged notes from before `A`: bounded only by the cap (section 4).
- Moving one note twice: the one nullifier set refuses it.
- An output larger than the input: impossible, the node derives it.
- A `stamp` in the future: refused. A very old stamp raises `owed`, never lowers it.
- A non-canonical `sk` or `r`: refused. An amount outside 64 bits cannot be written.
- Value entering with no reveal (coinbase, release, Foundation): unchanged. Releases and Foundation payments rest on authority signatures (Epic 23).
- ⛔ **Later.** A private proof added after this mode would let anyone who holds a revealed `sk` and a note's opening spend that note, around the winner. A payer holds such openings. A coinbase's are public. And a later list that accepts leaves below the leaf count at `A` spends forged notes outside the cap. **The cap holds only while every later hidden-amount list refuses leaves below the leaf count at `A` (new tree or in-circuit index check) and excludes revealed keys. Open** (DW-1691).
- A break of Poseidon2 breaks every rule here.

### 9.8 Privacy

- A reveal publishes the key, the amount, the age, the blinding and the leaf. The leaf points at the payment that made the note. `pk` is in the address, so **every payer can name the wallet** (DW-1681).
- A registration publishes the destination and the city before any reveal. The same destination for two keys links them at once.
- With D-900's nullifier an outsider cannot find the key's other spent notes unless he knows their `r`. Still visible: to a note's payer, when it was spent; coinbase, release and Foundation notes; the wallet's `pk` to anyone who paid it (D-900 item 2).
- The destination note's amount is public. It stays marked until a private proof moves it; a second reveal shows the next key too. Its amount links onward.

---

## 10. Open parameters, all PROPOSED

The room rules these when the mode is specified for building (DW-1692). The activating release carries the values.

| parameter | proposal | bound that is ruled |
|---|---|---|
| delay and margin after `A` | 1,441 blocks | at least 1,441 (D-849) |
| `CAP`, registrations a block | 100 | `CAP × size + unpaid ≤ 27,230` (D-849) |
| expiry of an unrevealed registration | 43,200 blocks, **or none** | one exists (D-848 item 3); section 9.5 |
| work target and anchor window | not proposed | a small work exists (D-848 item 3) |
| one note a reveal | yes | none |
| refuse a first record whose destination is already revealed; never skip | yes | none |
| destination rules (section 2 item 5, section 3.2) | yes | none |
| removed city | next payable id | none |
| field sizes, tags, order of the new leaves in a block (after releases) | as above | none |

---

## 11. Questions for the founder, needed only when the mode is built (after genesis)

Nothing here needs an answer now. Nothing here blocks genesis.

- **(a) Expiry or growth?** With a 29-day expiry, a majority of miners who censor your reveal for about 29 days can take your coins. With no expiry that attack ends, but anyone can make every node keep up to about 6 GB more each year while the mode runs. Which do you accept? (Section 9.5; **[DERIVED]** at the proposed values.)
- **(b) No ordinary payments?** Do you accept that during the emergency AGC may have no ordinary way to pay, until a new private proof exists?
- **(c) A second node?** May the wallet refuse to reveal unless a second, independently run node agrees? Today a wallet trusts its own node and a second one is only the user's choice, so this amends D-803.
