# AggoraCoin (AGC)

### A currency whose idle value funds the cities its holders choose

Technical white paper. Draft of 14 November 2026.

> **Status.** Everything described here is research-grade, and the project's own records mark it `[CANDIDATE]`. None of it has had external cryptographic review, which the project requires before any mainnet launch (invariant I-9). Read this paper as a description of a design and of measurements made on it, not as a claim that the system is secure, audited or ready for use.

## Abstract

AggoraCoin (AGC) is a private payment currency on its own proof-of-work chain, merge-mined with Monero. Its coins lose value while they are held, 995/1000 per monthly epoch, and the value a coin loses goes to one city that its holder picks from a frozen roster of 28,414 cities. Every city on the roster also accrues an annual deposit, fixed at genesis by the population of its region, and a city spends what it has received by paying people for local work in stages, each award approved by a key that belongs to that city alone. A fourth mechanism, the Foundation, is the coordinating institution between the cities: it receives 3,000,000 AGC a year for the spread of AGC, for financial help and for crisis management, and its balance decays to the cities like everyone else's coins. Payers prove their own payments with PLONK over BN254; a payment is 778 bytes, and every node verifies every proof. Every cost of using AGC is paid in AGC. This paper sets out the design as of November 2026, the numbers measured on it, what is not built yet, and the limits we have accepted on the record.

---

## How to read this paper

Every figure is quoted from a named source in the repository, cited in square brackets, or derived in the text with its arithmetic. A bracket names a file and section, or a decision such as [D-805] in `docs/decisions/decision-record.md`; the reference list at the end gives the key. The four mechanisms have one normative specification, `docs/mechanisms.md`, and its section 2 is the only place a mechanism constant is defined. Every such constant below is quoted from there [mech §2].

One AGC is 10^9 base units. An epoch is a fixed number of blocks lasting about a month, and a year is twelve epochs.

One thing is in motion. The founder has ruled that AGC's block target is 60 seconds [D-805], while the code and the constants table still run Monero's 120 seconds; a single story will move every per-block figure at once before the specification is frozen (section 3.3). Until then we give per-block figures as the code has them and say what 60 seconds changes.

---

## 1. The problem and the idea

A coin that keeps its full value in a drawer asks nothing of its holder and does nothing for the place where the holder lives. AGC strikes a different bargain: holding a coin costs a little, and the holder decides which place receives what holding costs.

An AGC coin loses 0.5 % of its value for each month it is held. The rule is integer arithmetic, 995/1000 per epoch with a floor at every step (section 5.2). The lost value does not vanish, and it does not go to miners. When the coin next moves, the payment carries a small public record that credits the amount to one city, chosen by the holder from a frozen roster of 28,414 cities [mech §2]. The choice is a wallet setting, free and revisable, and nothing about where anyone lives is proved or checked [mech §4].

Here is what that looks like for one person. Ana receives a note worth 100 AGC and leaves it alone for twelve epochs. Her wallet always shows what she actually owns, and after the year that is 94.162280691 AGC. When she then pays a friend 50 AGC, her payment publishes that 5.837719309 AGC is owed to her chosen city and pays a network fee of 0.000695532 AGC at today's floor price. Her change note holds 44.161585159 AGC and starts ageing again from zero. (From the rule in section 5.2: `owed` on 100 AGC after 12 epochs is 5,837,719,309 base units, and 100 − 50 − 5.837719309 − 0.000695532 = 44.161585159.) Ana did nothing during the year. There is no monthly transaction and no background sweep, and a holder who never transacts costs the chain nothing [design §4.2].

Cities receive value a second way. Every city on the roster accrues a fixed annual deposit, set once at genesis by the population of its region, adjusted for each country's population, land and GDP, with a ceiling so that no country receives more than 9 % of the total [mech §2]. A city never holds coins. It has public counters, on one side what it is entitled to and what holders have routed to it, on the other what it has paid out, and coins are created only when it pays a person for work [mech §3, §5]. Because a city holds counters rather than coins, its funds never decay: a holder's loss becomes the city's gain, and a city that has organised nothing yet loses nothing while it waits [design §5.2a].

A fourth mechanism, the Foundation, is the institution that works between the cities, as the United Nations works between countries. It receives 3,000,000 AGC a year of new issuance and has three purposes: the propagation of AGC, financial help, and crisis management. It is meant to be the work of many people. At launch its one key is held by the founder, and section 5.4 says what that means and what bounds it.

Which work a city pays for is not the chain's business. A separate social layer, aggora.org, decides who is paid and why; the chain holds the money and checks the arithmetic and the signatures (section 7).

---

## 2. Design principles

**Every cost is paid in AGC, and to nobody outside AGC.** This is the founder's first priority, and keeping that cost low is the second [design, header]. It is why AGC runs its own chain. For a billion wallets each paying once a month, 386 payments a second, we measured the alternatives: on Aleo directly the load came to 7.7 times that chain's whole capacity; on Aztec, fees would leave in another token at roughly $300M a year at that day's prices; an AGC-run layer on Aleo would need cloud provers that see every payment [design §2.1; archive/experiments/aleo-upkeep/RESULTS.md].

**Small first, then fast.** When a choice touches bytes, we judge it first by how small it keeps a transaction, so that a hobbyist can afford to run a node, and second by how quickly a payment confirms [AGENTS.md; D-805 §2]. The proof system chosen in November 2026 cut a payment from 6,920 B to 778 B (section 4); the 60-second block target serves the second priority.

**The cost of running a node grows only when real people use AGC.** This is invariant I-10, and it binds every infrastructure decision [D-26; design §10]. Any proposal touching block size, relay, state, proof size, sync or fees must answer in writing: who can make a node more expensive to run, and must they be real usage to do it? If a miner, a spammer, a founder or any single party can raise node cost without real use, the proposal fails. The decision record gives the reason in one line: "Success may price hobbyists out; an attacker never may." The rule governs who may raise the cost, not how high it may go.

**Say what is trusted.** AGC is not trustless, and we do not describe it that way. Early on, a founder key can sign checkpoints, each city's payouts are authorised by one key, the Foundation has one signer, and the proofs rest on a public setup ceremony having had one honest participant. As the founder's statement of the payout design puts it, a trust root is declared, never proved [Proposed_ultimate_solution T.6].

---

## 3. The chain

### 3.1 Why a chain of its own

AGC was first designed on Monero, then on Aleo, and settled in September 2026 on a chain of its own [D-1, D-5, D-8]. Leaving Monero did not teach "never run your own chain". It taught something narrower: on Monero, proving that a coin belonged to a city lived inside every proof and grew with the roster, to 937 KB and 75 ms per output [design §2.1]. In AGC the holder simply declares a city, so a proof is the same size whatever the roster, and the counters, the demurrage table and the Foundation's balance live in consensus code outside any proof.

### 3.2 Proof of work, merge-mined with Monero

Monero miners can mine AGC alongside Monero, with hash power they already run, by committing to an AGC block in their Monero coinbase; they earn AGC's block reward and fees on top. AGC's node is a fork of Tari's base layer (v6.0.0), which already had a peer-to-peer stack, block storage and a Monero merge-mining proxy; we kept only RandomX proof of work and replaced Tari's transactions with AGC's notes and proofs [design §2.4]. On a test bench an unmodified Tari node and an AGC node accepted the same Monero block carrying both chains [merge-mining-beside-tari]. AGC retargets its difficulty from its own headers, and in tests its block rate did not follow Monero's across an 87-fold change in Monero's pace (Monero at 6 s and at 530 s a block, AGC between 121 and 138 s at its current 120 s target) [design §2.5].

Merge-mining was the cheapest of the security models we compared, and cheapness cuts both ways: what a chain costs to run is roughly what it costs to capture. The design records the consequences [design §8]. A large Monero pool could attack AGC at almost no cost (M-1). If fees do not cover running an AGC node, pools may not join, which makes that attack cheaper still, above all at launch (M-2). And AGC's security follows Monero's roadmap (M-3). We took the cheapest option knowing all three.

The answers are partly technical and partly a launch plan [launch-security §0, §B]. Founder checkpoints cover the early years (section 3.6). The first pool is P2Pool, which pays thousands of small miners who each run a node. The software and genesis time are published weeks ahead, no pool gets a private deal, and the founders mine openly from a published address. No pool should hold more than 25 % of blocks, a public watch line and never a consensus rule, since a pool can split its identity. No genesis time is announced until at least five operators who are not founders or named supporters have each produced at least 1 % of a 3,600-block window's blocks on the public testnet. The genesis block will embed the hash of a recent Monero block, so nobody can mine on it before that block exists; a launch-day head start of about 16 blocks is accepted. None of this has met real hash power: P2Pool has never been run with AGC, and the private test network's miner does no hashing.

### 3.3 Time: blocks, epochs and the 60-second ruling

The design target is one block every 60 seconds, ruled in November 2026 so that a typical first confirmation falls from about 83 s to about 42 s [D-805 §2]. Thirty seconds bought almost nothing more: against a 30 % attacker and an assumed (never measured) 10-second stale window, the wait for a 0.1 % chance of reversal is 61 minutes at 120 s, 41 at 60 s and 40 at 30 s.

The code and the constants table in `docs/mechanisms.md` §2 said 120 s and 21,600 blocks an epoch until Story 1.25 moved every per-block figure together (they now say 60 s and 43,200 blocks), under one principle: every quantity stated per year or per month keeps its wall-clock value, and every per-block figure is re-derived [D-805 §3]. An epoch stays about a month (twice as many blocks), yearly emission does not change, the 600 AGC tail reward per block becomes 300 AGC [D-815 §1], and the rewind cap stays one day, 1,440 blocks [D-810].

An epoch is a block count, never a clock reading; there is no calendar anywhere in the four mechanisms [mech §1.2]. Block intervals are random (at today's target the measured median was 80 to 89 s and the 95th percentile 339 to 381 s), so no rule may assume a block every target interval [design §2.5].

### 3.4 What a block holds

A block is a header, one coinbase output, the one-input payments and six further lists: city awards, stage actions (a sync or a release), cancellations, Foundation payments, the Foundation's term-decision items, and two-input payments [design §2.6]. The header commits to a root of the note tree and a root of the body. The body root absorbs each payment's transaction id, `H(domain ‖ H(statement) ‖ H(proof))`, so a miner cannot swap one valid proof of a payment for another under a header it has already worked for, and a node that has dropped old proofs can still rebuild every id [design §2.6; D-86]. Effects apply in a fixed order, the epoch boundary first, then payments, awards, stage actions, cancellations, Foundation payments and term items, and every table in consensus state is written in one atomic batch per block, so applying or undoing a block changes all of them or none [design §5.2z].

### 3.5 Fees and block width

Fees are paid in AGC, per byte, out of the note being spent; the proof makes the fee public and miners collect it [design §3.2]. AGC has no exchange rate on its first day, so a per-byte price fixed against a guessed rate could be wrong by orders of magnitude for years. We tied the price instead to the permanent tail emission: a full day of blocks at the ceiling width pays miners 10 % of a day's tail issuance [fees §2.2, §9].

`fee per byte = round(0.1 × 600 AGC × 10^9 ÷ 2^26) = 894 base units` (the 120 s basis; at the 60 s block it is `round(0.1 × 300 AGC × 10^9 ÷ 2^25)`, the same 894 [fees §9])

At 60 seconds the tail per block and the ceiling both halve and the price stays 894 [D-815 §1]. A one-input payment at the floor price costs 894 × 778 = 695,532 base units, about 0.0007 AGC, and a two-input payment 894 × 822 = 734,868 [fees §9]. That fee equals one month's demurrage on 0.139 AGC, so anyone holding more than that loses more to holding each month than a payment costs. The 10 % is a judgement rather than a derivation; no threat model turns "expensive" into a number, and the founder chose it.

Block width follows Monero's median rule under a hard ceiling [fees §1, §9]. A block's weight here is its fee weight: its size without its header [mech §2]. The working width `M` is the larger of a floor and the median of recent block weights, over a short window of 200 blocks (100 at 120 s) and a long window of a year, and may rise to at most three times the long-term median (ten until Story 17.28 [D-919]): with the long-term median at the floor, a working width of 81,690 B and blocks of up to 163,380 B. A block may weigh up to `2M`, the whole block with its header never passes the ceiling, and a block of weight `W` wider than `M` pays `P = C1 × (W − M)² ÷ M` out of its fees; the block reward is never touched [D-34]. Because the median moves only when most blocks are wide, a miner with less than half the hash power cannot widen blocks.

| constant | in the code today (120 s) | after the 60 s story, as ruled [D-815 §1] |
|---|---|---|
| price per byte | 894 base units | 894 base units |
| penalty-free floor | 27,230 B (35 payments) | 27,230 B, kept as a named exception |
| ceiling | 2^26 = 67,108,864 B | 2^25 B |
| short / long window | 100 / 262,800 blocks | 200 / 525,600 blocks |
| surge factor | 3 since Story 17.28 [D-919] (10 before) | 3, ruled by D-919, not by D-815 |

Sources: [fees §9; reference/phase1-math/src/lib.rs]. The floor is the one per-block figure deliberately not halved, because the byte budget for city items must fit inside it.

### 3.6 Reorganisations and founder checkpoints

A node follows the chain with the most accumulated work, but will not rewind more than a day of blocks (720 at 120 s, 1,440 at 60 s), and it checks a whole replacement branch before deleting anything [design §3.4; D-810]. A node caught on the wrong side of a split deeper than a day refuses the other branch, says so, and needs a person to resync it. We accept that, because causing it means out-mining the network for a day.

In the early years a founder key can sign checkpoints, "block N is canonical" [design §2.3]. A checkpoint vouches for history and cannot move money (invariant I-8). It only forbids a node from reorganising away from a chain it already follows, and it is honoured only if that branch carries at least 50 % of the work of the heaviest branch the node knows since the fork. A stolen key therefore cannot pick a cheap branch and undo a payment; at worst it can pin nodes that already follow a branch with at least half the heaviest work, which could split them. It cannot re-point a node [design §2.3].

There is one founder checkpoint key, signing 1 of 1 [D-801]. A checkpoint is about 8 kB, submitted by an operator to their own node; no gossip, DNS record or block carries one, so it costs other nodes nothing. Checkpoints bind until the median of AGC's own per-epoch difficulty over 24 epochs reaches half of Monero's difficulty at genesis, or until 90 % of the main emission curve is minted, about 14.6 years in, whichever comes first; after that they are advisory forever [launch-security §0]. While they bind, the chain is not trustless.

---

## 4. Private payments

### 4.1 Notes, the tree and nullifiers

A coin in AGC is a note: a commitment `cm = Poseidon2(TAG_NOTE, pk, amount, r, stamp)` to an owner's key, an amount, a random blinding value and the epoch it was created in [REGISTRY §2]. Commitments are the leaves of a Merkle tree of depth 40, room for about 5.5 × 10^11 payments [design §3.1; D-227]. To spend a note its owner publishes a nullifier, `Poseidon2(TAG_NULLIFIER, sk, cm)`, which only the holder of the spend key `sk` can compute. Every node keeps one nullifier set for every kind of payment, and a nullifier seen twice is a double spend (invariant I-11). Each hash role has its own domain tag.

The nullifier depends on nothing positional, so two identical commitments share one nullifier and copying a note into the tree destroys value rather than creating it. The node therefore keeps no global index of commitments, which would cost every node storage to stop an attack that gains nothing [design §3.4]. A proof may be made against any root in a recent window, so payments made at the same moment can both land.

### 4.2 What the proof shows, and what the node checks

The payer's wallet proves that the payer owns the input note and that the note is in the tree; that the nullifier is that note's; that the note's age is `epoch − stamp`; that `owed` is the minimum the demurrage rule allows; that value is conserved, `amount = v + change + owed + fee`, every term a 64-bit integer; that both outputs are well formed and stamped with the current epoch; that the city's id is below 65,536; and that each output's 73 bytes of key, ciphertext and tag are bound by a hash [plonk README]. The node checks the rest: the root is in its window, the demurrage factor `k` is the frozen table's entry for the stated age, the fee meets the floor, the nullifier is unspent, the bound hashes match, and the city is on the live roster. No operator re-proves a payment or sees one [design §3.1].

### 4.3 The proof system

Payments are proved with PLONK as the gnark library implements it (v0.16.4), over BN254 with KZG commitments, on the points of Aztec's Ignition ceremony [D-233; plonk README]. Ignition was a universal setup with 176 participants, sound if at least one destroyed their secret [design §3.3a]. If all colluded, the secret's holder could forge proofs that verify and, under private amounts, mint coins nobody could see. We accept that assumption on the record. The repository checks that the points AGC loads are consecutive powers of one secret and equal to the published Ignition transcript; it cannot check that the ceremony was honest [crypto §4].

The one-input circuit has 46,036 constraints and a 512-byte proof. Its verification key is committed, pinned by its SHA-256 hash and compiled into the node, and no configuration, flag or signed message can supply another [design §3.3]. The node verifies in process with its own verifier written in Rust. On a 6-core desktop processor (Intel i7-8700):

| | one-input payment | two-input payment |
|---|---|---|
| constraints | 46,036 (2^16 domain) | 82,349 (2^17 domain) |
| prove, 1 thread / 4 threads, keys in memory | 4.1 s / 1.2 s | 8.0 s / 2.4 s |
| verify | 1.86 to 1.90 ms median, Rust verifier, one thread | 1.2 to 1.6 ms, gnark's verifier |

Sources: [plonk README; plonk-verifier README, "Speed"]. No phone has been measured on the real circuit (Story 3.6, not done). The nearest figure is a November 2026 spike on a Samsung Galaxy A36, run from the command line on a circuit within 5 % of the real one: about 1.9 s on its fast cores, and an estimated 11.6 s held to its slower cores as a stand-in for a budget phone [design §3.3a]. The founder accepted about 12 seconds on the cheapest phones, reasoning that new phones keep arriving [D-233 §1].

Why PLONK? Groth16 measured smaller, about 362 B, and faster to prove, but it needs a fresh trusted ceremony for every circuit and every audit fix, a leaked secret mints undetectably, and anyone can rewrite a Groth16 proof into a different valid one; the founder kept the rule against per-circuit setups, which closed it. The UltraHonk stack the code ran until November 2026 needed no new ceremony but made a 6,920 B payment. PLONK on the existing setup gives 778 B with no new ceremony, at the price of slower proving, a consensus verifier we had to write ourselves, and every review redone [design §3.3a; D-233].

### 4.4 The 778-byte payment

| field | bytes |
|---|---|
| tree root | 32 |
| nullifier | 32 |
| recipient's and change note commitments | 32 + 32 |
| epoch | 4 |
| age of the spent note | 2 |
| chosen city | 2 |
| fee | 8 |
| `owed` (demurrage) | 8 |
| ephemeral public key, shared by both outputs | 32 |
| recipient's ciphertext and view tag | 40 + 1 |
| change ciphertext and view tag | 40 + 1 |
| proof | 512 |
| **total** | **778** |

Source: [D-234 §2]. The 266 bytes before the proof are the statement; twelve of them, the city, `owed` and age, are the demurrage accounting. *Update, Story 24.7a, 2026-12-09: since the cutover the age is private and not on the wire, so the accounting is ten bytes (city and `owed`) and a repeat payment is 751 bytes (793 with two inputs); this table is the layout before it, and the paper is not otherwise re-derived.*

When no single note can pay, the wallet spends two notes of one key through a separate circuit with its own key: 822 bytes, with two nullifiers and two `(city, owed, age)` records (`(city, owed)` since Story 24.7a, 2026-12-09), each credited to its own city [design §2.6; D-234 §3]. Joining two notes in one transaction costs privacy (section 4.6), so the wallet uses this form only when it must.

### 4.5 Finding your own notes

Each payment carries one ephemeral key on the Grumpkin curve. For each output the wallet derives a key from the Diffie-Hellman shared secret, the ephemeral key, the output's index and its commitment, and encrypts 40 bytes, the amount and the note's random seed, by XOR with a BLAKE2b keystream [note-encryption, "The D-234 format"]. A one-byte view tag lets a recipient discard most outputs that are not theirs after one key agreement per payment.

There is no authentication tag. The recipient recomputes the commitment from the decrypted plaintext and compares it with the one on the chain; a mismatch drops the note. The circuit binds a hash of the encrypted bytes rather than proving the encryption, so a sender can encrypt a wrong amount under a right commitment, but the recipient sees at once that the note is malformed. The worst case is funds the sender burned, never funds misdirected or created: griefing, never theft [note-encryption, "What binding-by-hash actually costs"]. That is about money. For privacy, the same unproved bytes let a sender who chooses to do so hand a third party, on chain, what it needs to recognise the recipient's note (added 2026-11-28; read from the code, not built or tested) [note-encryption, "The other direction: deliberate disclosure"]. The format allows a scanning wallet one key agreement per payment; today's scanner does one per output, so two. We once put its download at about 34 bytes a payment, about 115 MB a day at 100 million wallets. That no longer holds (correction of 2026-11-28), for two reasons. The old count left out much of what is sent on the wire: the first pass alone was measured at 42 bytes for each output. And so that its later requests do not show which notes may be its own, the wallet now fetches every encrypted note, about 122 bytes for each output in all, so about 244 for a payment's two outputs. By arithmetic, not measurement, that is about 830 MB a day at 100 million wallets. Even the smaller figure was not a phone figure [D-815 §8; design §9; phone-proving].

### 4.6 What is public by design

| per payment | why it is public |
|---|---|
| the chosen city | consensus credits it |
| `owed` | consensus adds it to the city's counter |
| ~~the spent note's age~~ | public before Story 24.7a (2026-12-09), when consensus checked the demurrage factor against it; since then the age is a private input to the proof |
| the fee | miners collect it |

A payment hides the payer, the recipient and the amounts inside the commitments, except where the public city and `owed`, the epoch, a public key or the other party to the payment gives them away. I do not claim that it hides the link between notes. A note held across an epoch boundary can be joined to its later spend by what the spend publishes, and that join is weaker since the age left the public tuple (Story 24.7a), not gone. A payer can always recognise the recipient's later spend and its city, and a recipient can follow the change. A coinbase note and a Foundation note can be followed into their spend. What each party learns, with the figures measured so far (of a model, not of traffic), is in the privacy statement of [design §7]. But the table carries a cost accepted on the record when the design was settled, finding K-2 [D-8]. A spent note's amount can be recovered, `a ≈ owed × 2^64 ÷ (2^64 − k(age))`, and the age is the true holding time (*update, Story 24.7a, 2026-12-09: since the cutover the age is private, so the amount is recoverable only to a wider width from `owed` alone and the holding time is not published; the paragraph is the cost as it was accepted*). "Held fourteen months, owed this much, to this city" is a behavioural fingerprint, and a holder who always picks the same city can be followed by that choice. Rotating cities protects the holder and starves the city they care about; we record the tension rather than claim to solve it. A two-input payment adds a link between two notes spent together [D-234 §4] (their ages are private since Story 24.7a), and, when the stock wallet built it, shows that no single note it could use covered the payment. One escape follows from the rule: a note spent in the epoch it was created owes nothing, so that spend reveals no amount; what it sends on can still be followed later if its amount can be worked out.

We accepted K-2 because it makes the accounting exact, cheap and auditable by anyone: every `(city, owed)` pair is on the chain, so any observer can re-add them and check every city's counter to the base unit [design §4.7].

What cities and the Foundation do is public by construction (sections 5.3 and 5.4). A release from a city's payout can be linked to the note it creates, so the worker's protection is onward: the wallet binds a fresh one-time key per award, sweeps each release note alone at age zero, and never reuses that key [design §10, I-7]. Those are wallet obligations the chain cannot enforce, and at best they delay the link rather than break it: the release's amount is public, so the amount of the swept note can be worked out, and if that note is next spent in a later epoch, its public figures point back to the release (correction of 2026-11-28; read from the code, and measured in a model by Stories 22.24 and 22.28, with the figures written on 2026-12-11 into `docs/design.md` section 10, row I-7, Story 22.30). A miner or a Foundation payee who gave out the key of their address is also exposed: that key is published with each block they mined and each Foundation payment they received, so whoever has the address can list them (added 2026-11-28).

### 4.7 Replacing the proof system later

A proof system can break, and a better one may come. A replacement arrives only by a hard fork, as a new list in the block body with its own root label, relay kind, transaction-id label and compiled-in key; payments are fixed-size records, so the list is the version [D-222; design §3.3]. First-byte values `0x31` to `0xFF` can never begin today's payment and are refused before any proof is touched. Two invariants make a swap possible: one nullifier set across every payment list (I-11), and every amount entering or leaving the note tree public (I-12). The two-input payment was the first use of this route and showed it is not free: each appended list adds 4 bytes to every block, forever [soundness-break-playbook §9].

---

## 5. The four mechanisms

### 5.1 Mechanism 1: the annual city deposit

Every city on the genesis roster accrues a yearly amount set at genesis by its zone and the adjustment of its country [mech §2]. The zone comes from the population of the city's region, its own area plus a 30 km band, read once at genesis and never again: no population oracle, no re-tiering as cities grow or shrink, and no correction of a wrong classification later [design §5.1; D-16].

| zone | region population at genesis | AGC a year, before the country adjustment | cities |
|---|---|---|---|
| Z1 | 3,000,000 or more | 60,000 | 167 |
| Z2 | 1,000,000 to under 3,000,000 | 40,000 | 899 |
| Z3 | 300,000 to under 1,000,000 | 20,000 | 5,349 |
| Z4 | 100,000 to under 300,000 | 8,000 | 9,219 |
| Z5 | under 100,000 | 4,000 | 12,780 |

Sources: floors and amounts [mech §2]; counts [design §5.1]. The counts add to 28,414.

A country's cities are then scaled by one factor that follows its population, land and GDP per person (World Bank figures; a cut never reaches a country's first 2,000,000 AGC), and no country receives more than its ceiling, at most 9 % of the yearly total; the excess is not minted. On the genesis roster only China (6.40 %), India (5.08 %) and the United States (9.00 %) are held to it [mech §2; D-843, which replaced D-809's flat 9 % cap on 2026-11-28]. Each amount is then rounded down to a whole AGC and frozen as that city's own `agc_per_year`, which the chain reads and never recomputes. Amounts run from 90,000 AGC a year for a Z1 city of a country at the full 1.5 down to 1,055 for a Z5 city in India [mech §2]. The sum is 236,732,605 AGC a year, which is also `CITY_ACCRUAL_CEILING`, the most all cities together may accrue in any year.

Accrual needs no transaction; a city's entitlement is a pure function of the epoch [mech §3]:

`deposit_in(city) = floor((epoch_now − admission_epoch) × agc_per_year[city] × COIN ÷ 12)`

The product is formed in base units before one floor, because a rounded monthly rate would lose value for good. An Indian Z3 city at 5,276 AGC a year is entitled after one epoch to `floor(5,276 × 10^9 ÷ 12)` = 439,666,666,666 base units [mech §11, T31]. An entitlement is not coins: consensus mints only when a city pays someone, and only the part that the demurrage routed to that city does not cover [design §5.5; D-13].

Mechanism 1 has no end date [D-208]. Every 25 years (300 epochs) comes a term boundary at which the Foundation may set a different yearly amount for any city for the next term, within the ceiling: it can redistribute, never raise the total. A decision must be sealed at least 12 epochs ahead, can be replaced until then, and lasts one term; with no decision the genesis schedule returns, so an absent Foundation cannot hold a custom schedule beyond 25 years [mech §3].

A decision may also remove a city, at the Foundation's discretion, with a reason published on chain [mech §3 item 8]. The chain checks only that the removal is sealed in the last two years of a term, that the city has no unpaid work outstanding (so no worker is stranded), and that a reason is present; it does not check that the reason is true, and publicity is the control. Nobody's coins are burned, since a city holds none; what is abandoned is entitlement not yet minted. This deliberately amends the earlier rule that a dormant city is never confiscated, and it gives the Foundation's director discretion over any city's future income at each term's end. The machinery has crossed a first term boundary on ten processes of the private network; no real signer has signed a decision [private-testnet §5.10].

### 5.2 Mechanism 2: demurrage routed to a chosen city

The rule is integer arithmetic only [design §4.1]:

```
n     = epoch_now − note.stamp                  (the note's age; public before Story 24.7a, private since)
k(n)  = 2^64 multiplied by 995/1000, n times, flooring at every step
rule:   owed × 2^64 ≥ a × (2^64 − k(n)), and owed is the minimum such integer
```

Over a year `(995/1000)^12 = 0.9416228…`, a loss of 5.8377 % [mech §2]; the decimal is exposition only.

Three choices in that rule look fussy and are not. `owed` must be the minimum, or a wallet could use an overpayment as a covert channel. The floor at every step does not commute with any faster method: computing `995^n` directly is 7 base units off at 12 epochs and 69 at 240, nothing economically and a fork in consensus [design §4.1]. So `k(n)` comes from a frozen table computed once by the stepwise rule: 7,910 entries, 126,560 bytes, SHA-256 `dd653c0e9a1dfe213070ed16276689193de7ef042650f9520188f61779249561`, ending where `k` reaches zero after about 659 years [design §4.3]. The node checks `k` against the table, so the loop never enters the circuit.

And the rate is flat at every age. A rate that rises with age pays a holder to reset the age by sending coins to themselves, a self-send cannot be told apart from a payment, and so it cannot be forbidden; under an earlier surcharge a self-send saved 8.2 % a year [design §4.2]. A flat rate is memoryless, a refresh saves nothing, and a test in the reference model fails if a rising rate is ever restored. We gave up the extra push on long-held coins, a monthly rhythm to city income, and demurrage on coins whose keys are lost, which never move.

Decay is settled when a note moves, never by a sweep [mech §4]. When sending, the wallet shows "you own X; this routes Y to city C", the integer the chain will charge [design §4.6]. The city is a wallet default the holder can override on any payment, and it must be on the live roster [D-49]. The accounting is cheap: 12 of a payment's 778 bytes, and one addition into a table of 28,414 counters, which at a billion wallets is 386 additions a second [design §4.7].

### 5.3 Mechanism 3: staged payouts from a city

A city pays a person for work, in stages, with no judges, no quorum and no oracle [mech §5]. The founder's statement of the design starts from one idea: the key is the entitlement [Proposed_ultimate_solution §2.2]. The social layer decides who has earned what and expresses each decision by releasing a key; whoever holds the key is paid, through any wallet.

The path [mech §5]:

1. A worker proposes a task or wins a bid on the social layer, and the city's single key signs an award fixing a code, the city, the total, a schedule of stages in basis points (for example 3333, 6666, 10000), an expiry, and a commitment `C = H(TAG_AWARD_COMMIT, code, K1_hi, K1_lo, expiry_epoch, city)`, where `K1` is the public half of the first key in a hash chain generated in advance.
2. When the award is registered on chain its total is set aside in a Work-In-Progress Fund, so the city cannot spend money out from under work already begun.
3. The worker's wallet makes a first sync carrying `K1`, the payee, and a signature by the first chain key; the secret never travels, and the payee is now bound.
4. At each checkpoint the social layer releases the next link `k_i`. The chain checks one hash, `k_(i−1) = H(TAG_PROGRESS_LINK, code, ctx, G_hi, G_lo, k_i)` (the context names the award's expiry and city, and `G` is the chain's genesis hash, so a link made for one award or network is no link of another), and pays `due = total × bps ÷ 10000 − released`. The stage counter only rises, so a replayed link pays nothing.
5. An award has at most 16 stages and expires within 6 epochs. The city's key may cancel it, returning the unpaid remainder and paying nobody. Paid stages stay paid; there is no clawback, because a power to reverse payments would be a power to seize them.

In any epoch a city may commit at most 10 % of its available funds to new awards, `cap = available × 10 ÷ 100`, with no floor [mech §2; D-209], and it never pays more than it holds. The first release waits until the first sync is a day deep, because that release reveals the key that signed the sync and a reorganisation that orphaned both would let anyone sign a sync for themselves [mech §5 item 8a]. Each award, stage action and cancellation pays the per-byte fee from the city's treasury; the worker pays nothing to be paid.

A worked example under today's rules. An uncapped Z3 city accrues 20,000 AGC a year. After 36 epochs it is entitled to `floor(36 × 20,000 ÷ 12)` = 60,000 AGC, holders have routed 12,000 AGC of demurrage to it, and it has paid out 45,000, so 27,000 AGC is available and this epoch's cap is 2,700. A worker wins a 2,400 AGC task paid in thirds. When the award is registered, 2,400 AGC moves into the fund and the city's available balance drops to 24,600, once. Each stage is computed from the total:

| stage | basis points | cumulative due | already paid | released |
|---|---|---|---|---|
| 1 | 3333 | 799.92 | 0 | 799.92 |
| 2 | 6666 | 1,599.84 | 799.92 | 799.92 |
| 3 | 10000 | 2,400.00 | 1,599.84 | 800.16 |

Three equal thirds would strand dust forever; computing from the total pays exactly 2,400.000000000 AGC. The founder's original example used a 6,000 AGC task in the same city [Proposed_ultimate_solution §2.8], which the plain 10 % cap ruled later puts over the limit. The cap is a maximum task size, and the design accepts that: a city that has received 27,000 AGC in its whole life should not commit 6,000 to one job [design §5.2a].

The cap is also the main defence against theft. Whoever holds a city's key can pay itself from that treasury, which is why every city has its own key [mech §5 item 8]. A thief who is never noticed takes at most a tenth of what is available each epoch, a geometric decay that never empties the treasury at once [authority-keys §2.5]. The theft shows on the public counters, but nothing raises an alarm by itself until the social layer's watcher, which compares awards on chain with awards issued, is built. A city's key can be replaced by a re-key that the Foundation key and the founder checkpoint key sign together, effective three epochs after its seal and freezing the city from the seal [D-812]; that is ruled and not yet built. The specification also accepts two consequences: a key holder can route its own demurrage to its own city and award it back about ten months later, so key holders are in effect exempt from demurrage; and while aggora.org operates every city key, it directs up to the whole Mechanism 1 stream [mech §5 item 8].

On the private test network, with published test keys, awards, syncs, staged releases paid to the unit, a refused replay, the cap enforced to the base unit and a cancellation have run end to end on ten nodes [mvp-acceptance §2]. No public network carries a city payout yet.

### 5.4 Mechanism 4: the Foundation

The Foundation is to the cities of Fvndamentvm what the United Nations is to countries. Each city decides for itself and spends its own treasury. The Foundation works between them, on what no single city can do alone. It has three purposes:

- **Propagation of AGC.** Explaining the currency where nobody has heard of it, translating the guides, and helping people in a new city to organise and to use a wallet.
- **Financial help.** Paying for work that serves every city: the software, the upkeep of the network, and the people who help cities manage what they have.
- **Crisis management.** Paying the people who respond when a city that uses AGC is in trouble, and taking part in restoring a city's control of its funds when its key is lost or stolen.

This is work for many people. The founder starts it and is its director at launch, and the intention is that others join to direct the work with the founder, from different places and with different skills. That is a plan and a commitment of the project; the chain cannot enforce it, and until others have joined the founder decides alone. The comparison with the United Nations describes the role. It does not yet describe the control: the United Nations answers to its member states, and the Foundation at launch answers to nobody but the public that can read its account.

On the chain, the Foundation is not a city and not a treasury: it holds coins, in a named account with a plaintext balance, and has no zone, no deposit and no seat in its own walk. It pays people. It cannot pay into a city's balance or spend a city's funds. Its authority is a signer set written once at genesis, 1 of 1 at launch. The format can hold up to eight signers, with a threshold of at most two signatures [mech §2, §6.1]. So a shared key can be set before genesis by configuration; after genesis no block can rewrite the set, and moving from one signer to several needs a hard fork. Many people can direct the work before that, but one key signs the payments.

In every epoch where `epoch % 12 == 0`, from genesis on, 3,000,000 AGC is minted into the account [mech §6.2 to §6.5]. The mint never enters the counter that drives the block reward, so miners' rewards are byte-identical with and without the Foundation. The balance pays demurrage at the same 995/1000 per epoch as every holder, and the decay is split equally across 300 cities a month. They come from a permutation of all 28,414, frozen before genesis and derived by a Fisher-Yates shuffle from a hash of the roster file, so nobody chose the order and no miner can aim it. The walk is circular, positions `(epoch × 300 + i) mod 28,414`, because 28,414 is not a multiple of 300 and a straight walk would end each lap with a short group of 214 cities paid more each; every city is paid once per lap of about 94.71 epochs, 7.89 years. Each boundary writes 301 records, a number fixed forever, and this is the one named exception to "nothing is swept".

Because the balance decays, it cannot pile up without limit. Paying nobody, it would converge to about 51,389,932 AGC, where the whole 3,000,000 a year passes through to the cities [mech §2]. It ramps slowly: the first month spills 15,000 AGC, 50 to each of 300 cities; year one spills about 175,132 AGC; after 17 years the balance is about 30,985,354 AGC; it reaches 99 % of steady state at about 76 years [mech §11, T3 to T5]. At steady state a selected city receives about 856.50 AGC in its month.

A payment to a person lowers the balance and creates a note; nothing is minted [mech §6.6]. Each carries a public purpose of at most 256 bytes that must describe the work and never name a person: "Lagos translation of the wallet guide", not a name. Consensus cannot enforce prose, so this is the director's written obligation; a name written there would sit in consensus state forever. A block carries at most one Foundation payment, of at least 1 AGC, a rate and not a cap on amount: no monthly or yearly limit applies [mech §2].

So, plainly: the Foundation exists for the three purposes above, and while the founder alone holds its key it is also founder-directed issuance, a change from the "no founder reward" position the project held until October 2026 [D-67]. What bounds it is arithmetic and publicity. The mint is fixed at 3,000,000 AGC a year, 0.14 % of year-one block emission [economy §1]. The account decays like everyone's coins and the decay flows to cities, not back to the director, so whatever the director does not pay out drains to the cities over time; a director who pays everything out as it arrives can direct 2,985,000 of each 3,000,000 [AGENTS.md, Policy; D-205]. Every balance, amount, time and purpose is public. A city's single key is made safe by a cap; the Foundation's is made safe by being watched [mech §6].

Being watched is not being safe, and we should say what it does not stop. A director who saves for years can pay the saved balance out at once. A thief with the Foundation key could pay the whole balance in one block, and every later yearly mint, until a hard fork changes the signer set, which no block can do [authority-keys §3.5]; the same key signs term decisions, so it could also set a whole 25-year term within the ceiling. If the key is lost, the account freezes and keeps decaying outward to cities. Single-key custody is accepted on the record for the first version [mech §10].

---

## 6. Issuance and supply

There is no premine. Every AGC network's genesis block creates nothing, and the first coins belong to the first miner [design §2.4; economy §1]. Three streams create coins, and two mechanisms only move them [mech §7]:

| stream | creates coins? | counts toward the block-reward curve? |
|---|---|---|
| the miner's block reward | yes | yes, the only one that does |
| Mechanism 1, when a city pays out | yes | no |
| Mechanism 4, at each year boundary | yes | no |
| Mechanism 2, demurrage | no: it moves value from holders to cities | |
| Mechanism 3, payouts | no: it releases what Mechanism 1 mints | |

The block reward follows Monero's rule, changed only in speed [economy §2, §3]:

`reward = max((MONEY_SUPPLY − already_generated) >> 22, 300 AGC)`, with `MONEY_SUPPLY` = 18,446,744,073 AGC

At the 60 s target the first block pays 4,398 AGC (at the old 120 s target it paid 8,796 AGC with a shift of 21; the yearly emission is unchanged). Half the main curve is minted by year 6 and 90 % by year 15, and year 23 is the first full year of pure tail; the curve totals 17.19 billion AGC. After it the tail pays a fixed 157,680,000 AGC a year (300 AGC × 525,600 blocks) forever, so inflation falls rather than compounds [D-805 §3; D-815 §1].

With every city assumed to pay out its full deposit every year, which makes the city column a ceiling rather than a forecast, cumulative issuance runs [economy §7, §8]:

| year | by the block reward | through city payouts, at most | by the Foundation | total, at most | growth that year |
|---|---|---|---|---|---|
| 1 | 2.17B | 0.24B | 0.003B | 2.41B | |
| 10 | 13.18B | 2.37B | 0.03B | 15.58B | |
| 23 | 17.44B | 5.44B | 0.069B | 22.95B | 1.76 % |
| 100 | 29.58B | 23.67B | 0.30B | 53.55B | 0.75 % |
| 1,000 | 171.49B | 236.73B | 3.00B | 411.2B | 0.10 % |

From year 23 on, at most about 397.41 million AGC are created a year: 157.68 million to miners, up to 236.73 million through cities and 3 million to the Foundation [mech §7]. Growth is linear, never geometric, and total issuance passes `MONEY_SUPPLY` by design, since that constant bounds only the block-reward curve. A peg to a percentage of supply was considered and rejected: it compounds forever and would leave a currency built to fund cities issued mostly to miners [economy §8].

Take year one. Miners create about 2.17 billion AGC whatever happens. The cities' 236.7 million is only a ceiling: a city that pays nobody creates nothing, and a city that pays draws first on the demurrage routed to it, value already taken from holders, before minting against its entitlement. The Foundation creates exactly 3 million at genesis. So year one's issuance is 2.17 billion plus 3 million plus whatever cities pay beyond their demurrage, at most 2.41 billion. The columns say where coins were created, not who holds them; city-minted coins go straight to the people paid.

---

## 7. Two layers: the chain enforces arithmetic, never legitimacy

AGC is two systems with a wall between them [design §1, §6.1]. The social layer, aggora.org today, decides whether money flows, to whom and why, and holds no money. The chain holds the money, decides nothing, and enforces that the arithmetic is exact and that no approval is used twice.

What crosses the wall is a signed award and then the links of a hash chain, carried by the worker's wallet over any transport. The chain contacts aggora.org zero times; there is no oracle and no bridge [mech §5 item 7]. Three tempting shapes were rejected for good [design §6.1a]. A chain that read from the social layer would make block validity depend on a network reply, so nodes that got different replies would build different chains. Sending a private key anywhere proves you had it and ends you having it, so the wallet signs instead. And a key the platform generated for a worker would be a key the platform knows, so the worker's wallet makes it.

The chain never sees whether work was done, whether a bid was fair, or whether a removal reason is true. It can promise that a city never pays more than it holds, never pays twice on one approval, and is never paid out by anyone but the holder of its own key; it cannot promise that the holder acts honestly. That puts real weight on the social layer, and the design writes down one obligation: the social layer must publish a public award's winner and price no later than it releases the first key, so the amount the chain later shows confirms a public procurement rather than disclosing it [design §6.1]. The security of aggora.org itself is outside this project's scope; only the contract between the layers is in [D-802], and that contract is still to be written up.

---

## 8. Security model and accepted limits

### 8.1 What the cryptography rests on

The project keeps a written security target, a list of assumptions and levels and explicitly not an audit [crypto]:

| component | what it rests on | level, as recorded |
|---|---|---|
| payment proofs: PLONK, KZG, BN254 | PLONK's soundness argument; q-SDH for KZG; one honest participant among Ignition's 176 | about 100 bits, the system's soundness ceiling |
| commitments, nullifiers, tree: Poseidon2 | collision and preimage resistance | not established in the repository; needs external cryptanalysis |
| note key exchange: Grumpkin Diffie-Hellman | discrete logarithm on Grumpkin | about 126 to 127 bits classically, a generic bound; broken by a quantum computer |
| authority signatures: Ed25519 (strict) and SLH-DSA-SHA2-128s, both required; the per-award key is Ed25519 alone | discrete logarithm on Curve25519, and SHA-256 as FIPS 205 uses it | about 126 bits classically for Ed25519, a generic bound; NIST category 1 for SLH-DSA |
| view tag and keystream: BLAKE2b | behaviour as a keyed PRF or random oracle | not established beyond output size |
| wallet file: Argon2id, XChaCha20-Poly1305 | the passphrase | as strong as the passphrase |

Source: [crypto §1]. Three points the target marks "not established" bear on the proofs: Poseidon2's margin for this use, which PLONK blinding mode ships with the zero-knowledge argument, and whether "about 100 bits" allows for the loss a q-type assumption has against plain discrete logarithm [crypto §6]. The authority keys protect the chain's authority actions, never users' funds.

### 8.2 Limits accepted on the record

A white paper that hid its limits would be worse than none. The founder has accepted these explicitly, each on a recorded date:

- **Payments reveal part of the amount, not the holding time since Story 24.7a (K-2).** Each payment publishes `(city, owed, age)` (section 4.6; `(city, owed)` since Story 24.7a, 2026-12-09: the age is private and this acceptance is history for the age). Accepted when the design was settled, and amended to cover a two-input payment's two linked records [D-8; D-234 §4]. What it makes public beyond that (a note's link to its later spend at the measured rate in a model, counterparty tracing, the city, nothing about the change label, and one bit of the holding time: for a non-zero amount, `owed` 0 marks a spend at age zero) is in `docs/design.md`, "K-2 AMENDED", 2026-12-11 (Story 22.30, D-923): the room's amendment on the founder's delegation, not an acceptance of his, which he may reverse before Story 1.12.
- **Record now, decrypt later.** Every ciphertext and ephemeral key is public forever. Someone who later breaks the Grumpkin key exchange, with a quantum computer as the known route, and knows a recipient's address can read who received how much and when; a wallet gives one address to every payer, so that is most payments. The break does not give the nullifier, but it does not hide when a note was spent either: the public `(city, owed)` and epoch of a spend can be joined to a note whose amount and creation epoch someone learned by decrypting it (weaker since Story 24.7a for an observer who has not decrypted the note, not weaker for the one who has, since the spend's public epoch and his known creation epoch give the age; [design §7]). No upgrade repairs published history [D-804 (a); crypto §3]. A post-quantum key exchange would have roughly doubled a payment, by an estimate the decision itself marks as unchecked. Genesis freezes the field sizes, not the scheme, so a later scheme can protect later payments.
- **A soundness ceiling of about 100 bits.** BN254 gives about 100 bits. That bounds how hard a counterfeit proof is to forge, not the privacy of history; a later proof system can raise it for the future [D-804 (b)].
- **Four limits if proofs can ever be forged** [D-818]. A counterfeit is not detected in normal operation and is bounded only when old notes cross into a new pool, and the first signal may be none. The cap on that crossing bounds total supply, not any holder's loss, and no rule on record favours the honest over whoever crosses first. A break of Poseidon2 is not repaired by the replacement hook, because the frozen note layer is what broke. And a break that lets someone spend or burn notes they do not own is not contained by the cap, since theft and burning conserve value.

Other costs stand as recorded findings rather than formal acceptances: merge-mining's cheap-capture risk (M-1 to M-3), the checkpoint key, single-key custody of the Foundation, each city key's power over its treasury, the Foundation's discretion at term boundaries, and the timing spread of the Foundation's walk, under which cumulative receipts differ by permutation position, 7.6 times after the first lap and 1.11 times after a century [mech §9].

### 8.3 The day someone can forge a proof

We walked through on paper, with nothing run on any network, what happens if someone can make nodes accept a false payment proof [soundness-break-playbook; D-818]. The chain cannot see the forgery, but it can see every amount entering and leaving the note tree (invariant I-12). The response is a hard fork that freezes the old tree at an activation height `A`, refuses the broken proof's lists, and opens a crossing in which old notes move to a new pool with their amounts public, under one joint budget, `X + Q + D ≤ V` with `V = pool(A) + K_A`: crossings, maturing coinbases and later draws on city claims held at `A` together may not exceed the tree's public value at `A` plus those claims. That bounds supply; it cannot tell an honest note from a forged one. Since a node will not follow a reorganisation deeper than a day, operators have about twenty hours from activation to upgrade (19.98 hours at 120 s, 20.69 at 60 s). The conclusion: genesis needs nothing added for this case, provided the fork uses the joint budget, and the four limits remain.

### 8.4 Spam, node cost and the hobbyist

A full day of blocks at the ceiling costs a spammer 43,197 AGC and buys about 3.2 cores of verification and 46.5 GB of kept state on every node, 930 AGC per gigabyte imposed [fees §9; D-815]. At 60 seconds the ceiling halves while blocks double, so a ceiling day buys the same bytes for the same AGC. Below the ceiling, the fixed cost anyone can impose by paying is blocks at the surge cap, 272,300 B; growth past that needs paid use sustained over half-year windows [design §10, I-10].

Junk proofs cost bandwidth rather than fees, so failed verifications get a CPU budget of about half a core [fees §9]. A payment admitted to the pool is verified once (the node remembers up to 65,536 proofs that passed), and the rest of a block is checked in parallel [design §9]. The worst case is a block in which every lookup misses, since a miner can mine payments it never relayed: at the surge cap about 350 payments and 0.68 s on one core; at the full 2^26 B ceiling about 86,258 payments and 168 s on one core, longer than the node's 120 s stall limit; at the 60 s story's 2^25 B ceiling about 84 s on one core and 21 s on four. The ceiling sits far above any width the median reaches in practice, and the gap is open and assigned to a measurement story.

What a hobbyist pays depends on demand, which is the point. A day of full blocks at the penalty-free floor costs 17.5 AGC and leaves about 18.8 MB of state at today's target, about 35 AGC and 37.6 MB at 60 s [fees §9; D-815 §1]. A pruning node keeps 708.1 bytes per payment in the engine's own count, measured in process on the 778 B layout; live on ten nodes across two machines the same node keeps about 1,111 bytes a payment (an archive node about 5,528), because the database stores them in pages, and the live figure is the one to size a disk on: a floor day at 60 s is then 56.0 MB, not 37.7 MB [fees §9; design §9; the figures were measured before the 751 B payment and not repeated on it]. Home nodes prune by default: the home-node preset turns pruning on (Story 16.27, D-815 §5), while a node with no setting keeps every block. Against someone inflating the chain to drive hobbyists away, the answer is a weekly chain-health digest any operator can run, and explicitly no founder power to delete anyone's transactions [D-817].

### 8.5 Authority keys

Three kinds of key are obeyed by the chain and belong to no ordinary holder [authority-keys §0]:

| key | signs | cannot | worst case if stolen |
|---|---|---|---|
| a city key, one per city | that city's awards and cancellations | pay more than the city holds; commit over 10 % of available funds an epoch; release a first stage within a day of its sync | 10 % of that city's available funds an epoch until it is re-keyed (once re-keying exists) |
| the Foundation signer, 1 of 1 | Foundation payments, term decisions, half of a city re-key | mint over 3,000,000 AGC a year; raise city accrual above the ceiling; re-key a city alone; change its own signer set | the whole balance in one block, and every later mint, until a hard fork |
| the founder checkpoint key, 1 of 1 | checkpoints; the other half of a city re-key | move money; re-point a node | pin nodes already on a branch with at least half the heaviest work |

Source: [authority-keys §2 to §4; D-801; D-812]. The project's written custody policy requires every authority key to sign offline and forbids the Foundation key and the checkpoint key ever being held together [authority-keys §1]. Every signed message is bound to its network's genesis hash, so a signature made for one network verifies on no other [mech §1.2]. The MainNet city key set is still a placeholder whose secrets nobody holds, and the ceremony for real keys is not built [crypto §5].

---

## 9. Scale and measured performance

Compute is never the limit for a verifying node; bytes are. The table uses the sizing assumption of one payment per wallet per month (the design point is four to ten a person a month, so divide the wallet counts accordingly) [design §9; D-36]. Each payment is counted once, at 778 B, with the measured 708.1 B (the engine's own count; live, a pruning node keeps about 1,111 B, so the last column is the lower of the two, see below the table) a pruning node keeps and the 1.95 ms verification time the design sizes with.

| wallets | payments a second | per 120 s block | block bytes | into each node | verify cores | pruned state a year |
|---|---|---|---|---|---|---|
| 1 million | 0.39 | 46 | 36 KB | 0.0024 Mbit/s | under 0.001 | 8.5 GB |
| 10 million | 3.9 | 463 | 0.36 MB | 0.024 Mbit/s | 0.008 | 85 GB |
| 100 million | 39 | 4,630 | 3.6 MB | 0.24 Mbit/s | 0.08 | 850 GB |
| 1 billion | 386 | 46,296 | 36.0 MB | 2.4 Mbit/s | 0.75 | 8.5 TB |

Derived from [design §9] (rates, per-block counts, 1.95 ms), [D-234 §2] and [fees §9]. At a billion wallets: 386 × 778 B × 8 = 2.40 Mbit/s; 386 × 1.95 ms = 0.75 cores; 12 × 10^9 payments a year × 708.1 B = 8.5 TB. At the live 1,111 B a pruned node keeps 12 × 10^9 × 1,111 B = 13.3 TB a year, and 8.5 TB is the engine's own count (fees §9). At 60 seconds the per-block column halves; a billion-wallet block of 23,148 payments is 18.0 MB, 53.7 % of the 2^25 B ceiling [D-815 §1].

Two caveats go with the table. Today's relay sends each payment to a node 6 to 11 times by a reading of the code (never measured), so real bandwidth is a multiple of that column until compact relay runs [design §3.3a; D-815 §2]. And a pruning node also holds the last day of blocks whole. Even so, the change from the previous stack is large: at a billion wallets the 6,920 B payment needed about 21 Mbit/s into every node [design §2.1]. For scale only, Zcash's shielded transactions are 2,756 B (Sapling) and 9,160 B (Orchard, two actions) [transaction-size], though they prove different things.

On a ten-node private network, from a clean genesis, all four mechanisms and their interactions ran twice with no manual step, and every city counter on every node equalled the reference model's to the base unit [mvp-acceptance §0]. That run predates the 778 B payment and the 28,414-city roster and has not been repeated on them, and it ran on one machine at difficulty 1, so it shows agreement and arithmetic, not propagation, proof of work or scale.

---

## 10. Status and the road to genesis

AGC is not launched, and no part of it has had external cryptographic review [AGENTS.md, "State of the code"; road-to-genesis].

Built, research-grade and unaudited: the node, a Tari fork that runs only AGC's note model; the one-input and two-input PLONK circuits and the in-process Rust verifier; payments, demurrage credited to cities, the block reward, fees and the rewind cap on the private network; all of the Foundation's mechanics; city awards and payouts driven with published test keys; term decisions across a first boundary; operator-submitted checkpoints; a reference model of the consensus arithmetic that the node calls rather than re-implements; and fuzzing of every decoder a peer can reach, which is evidence about the inputs tried and nothing more [design §9a].

Not live, and nobody should infer otherwise:

- **Real merge-mining.** The test miner does no hashing, and P2Pool has never been run with AGC.
- **Real-key signing.** No checkpoint or Foundation payment signed by a real MainNet key has met a live block; a tool signs checkpoints, none yet signs Foundation payments, and m-of-n exists only as a unit test.
- **City payouts on a public network.** MainNet city keys are a placeholder, TestNet has none yet, no social layer issues codes, and neither the re-key nor the watcher is built.
- **The 60-second constants**, compact relay on the live path, syncing very large blocks in pieces, and pruning by default.
- **A phone measurement of the real circuit**, in an app.
- **A public testnet, the specification freeze, and the audits.**

The order from here is to settle the remaining format changes one at a time, freeze specification v1, run a public testnet, then the audits, then genesis [road-to-genesis]. The review still needed covers both payment circuits, the Rust verifier and its codec, the zero knowledge of gnark's prover on this circuit, Poseidon2's margin, the hand-built note encryption, the setup loader, and the consensus code. Invariant I-9 stands: nothing reaches mainnet without external cryptographic review, and a circuit changed after its audit begins is audited again. Launching without that review would have to be a recorded decision of the founder, never an implicit one [road-to-genesis, step 29].

---

## References

Files are paths in the AGC repository; "D-n" is entry n of `docs/decisions/decision-record.md`.

- **[mech]** `docs/mechanisms.md`, v1.18 (13 November 2026), the normative specification of the four mechanisms: §1.2 conventions and chain binding; §2 the only definition site of every mechanism constant, with derived figures for exposition; §3 Mechanism 1 and term decisions; §4 Mechanism 2; §5 Mechanism 3; §6 Mechanism 4; §7 supply; §9 invariants; §10 security considerations; §11 test vectors.
- **[design]** `docs/design.md`, the design authority outside the mechanisms: §2.1 base choice; §2.3 checkpoints; §2.4 the node; §2.5 blocks and epochs; §2.6 the block body; §3.1 to §3.4 the transaction and proof system; §3.3a the proof-system measurements of 6 November 2026; §4 demurrage; §5 Mechanism 1 and city state; §5.2a the commitment cap; §5.2z the atomic batch; §6 Mechanism 3; §7 what is public; §8 findings; §9 throughput and the worst-case block check; §9a fuzzing; §10 invariants.
- **[economy]** `docs/economy.md` (final, D-13): §1 overview; §2 to §4 block reward and tail; §7 and §8 supply tables.
- **[fees]** `docs/fees.md`: §1 the median-rule constants; §2.2 the price anchor; §9 the 778 B constants, spam figures and measured kept bytes.
- **[crypto]** `docs/security/crypto-assumptions.md`, the security target: §1 primitives; §2 soundness ceiling; §3 record now, decrypt later; §4 the setup; §5 secrets; §6 what is not claimed.
- **[note-encryption]** `docs/note-encryption.md`: "What binding-by-hash actually costs" (griefing, never theft); "The D-234 format".
- **[launch-security]** `docs/security/launch-security.md`: §0 summary; Part A checkpoint retirement; Part B the year-one plan and launch gate.
- **[authority-keys]** `docs/authority-keys.md`: §0 the keys at a glance; §1 rules; §2 city keys; §3 the Foundation signer; §4 the founder checkpoint key.
- **[phone-proving]** `docs/research/phone-proving.md`: the phone measurements and the scan budget, with its dated note of 28 November 2026 on the download.
- **[soundness-break-playbook]** `docs/security/soundness-break-playbook.md`, a tabletop on paper: "The day in one page"; §4 the activation margin; §9 what the hook cost; §12 the answer.
- **[transaction-size]** `docs/research/transaction-size.md`: Zcash transaction sizes as quoted there, with their external sources.
- **[mvp-acceptance]** `docs/operations/mvp-acceptance.md`: §0 the result; §2 the scenario; §5 what it does not prove.
- **[private-testnet]** `docs/operations/private-testnet.md`: §5.10 the term-boundary run.
- **[merge-mining-beside-tari]** `docs/operations/merge-mining-beside-tari.md`.
- **[Proposed_ultimate_solution]** `docs/decisions/payout-design-statement.md`, the founder's statement of the city payout: §2.2 the key is the entitlement; §2.8 the worked example; T.6 not trustless.
- **[plonk README]** `circuits/plonk/README.md`: what the circuits prove, their sizes, and proving and verification measured on the server.
- **[plonk-verifier README]** `plonk-verifier/README.md`, "Speed".
- **[REGISTRY]** `circuits/plonk/REGISTRY.md`: §2 domain tags and hash preimages.
- **[road-to-genesis]** an internal planning record (not published): the ordered steps to genesis.
- **[AGENTS.md]** `AGENTS.md`: Policy; "State of the code".
- **bench/** `archive/experiments/aleo-upkeep/RESULTS.md`, `bench/plonk_spike/`, `bench/fee_model/`: the measurements behind the cost claims.
- **reference/phase1-math/** the consensus arithmetic as a tested Rust model, with the frozen `k_table.bin` and the city permutation.
- **Decisions cited:** D-1 (AGC leaves Monero); D-5 (the Aleo base, superseded); D-8 (own chain, merge-mined, fees in AGC; K-2 accepted); D-13 (the economy is final; mint at payout); D-16 (zones fixed from genesis); D-26 (node cost grows only with real use; I-10); D-34 (the width penalty in fees); D-36 (sizing by payments); D-49 (the city as a wallet default, overridable per payment); D-67 ("no founder reward" amended); D-86 (proof bytes bound into the header); D-205 (the Foundation's public wording); D-208 (no sunset; term decisions); D-209 (plain 10 % cap); D-222 (the replacement hook; I-11, I-12); D-227 (depth-40 tree); D-233 (PLONK on gnark); D-234 (778 B; the two-input circuit; K-2 amended); D-801 (one founder checkpoint key); D-802 (social-layer security out of scope); D-804 (two accepted limits); D-805 (60 s block target); D-808 and D-809 (the 28,414-city roster; region zones and the country cap); D-810 (the rewind cap keeps a day); D-812 (two-key city re-key); D-815 (byte constants at 60 s; relay; pruning default); D-817 (chain-health digest; no deletion power); D-818 (four soundness-break limits accepted).
