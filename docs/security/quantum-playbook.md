# The quantum-break playbook: what AGC does when a quantum computer is announced

> `[CANDIDATE]`. Written 2026-12-06 for Story 24.1 (D-845). **A plan on paper.** No quantum computer able to break a key exists in public, genesis has not happened, and nothing in AGC is exposed today (an internal planning record (not published) §0). **Most of the machinery below is not built.** Nothing here has been run, no step has a measured duration, and nothing clears **I-9** (external review). It is not an audit and not a ruling. One session wrote it. Jean then read it independently (2026-12-06, of commit `daee20cc`) and his corrections are applied; they were not read again. Ege and Heiko have not read it. ⛔ **AGC is not quantum-safe** (D-844).

> ⛔ **The emergency mode as approved does not protect coins. Story 24.6 goes back to the room before it is specified** (DW-1680 to DW-1687, section 4). **DW-1681 is settled before Story 24.7 freezes the circuit.**
>
> **Since then (2026-12-07, D-849, D-900):** the repaired rules are written in [`quantum-emergency-mode.md`](quantum-emergency-mode.md) and are **built after genesis**. Where this page and that one differ about the mode (the 10-block delay, the sizes, one reveal for many notes, Story 24.6 building it before genesis), that one is later. **Not every hole is closed** (its sections 6, 7 and 9).

**How to read it.** A statement cites its record. **[DERIVED]** marks reasoning or arithmetic done here, not checked by anyone else. **Not established** means no record settles it. Constants are quoted; `docs/mechanisms.md` §2 is the one place a mechanism constant is defined. This page is the quantum case of [`soundness-break-playbook.md`](soundness-break-playbook.md) (Story 16.3), which holds the longer argument about forged coins.

---

## The day in one page

1. **Act on a public warning, never on a detected theft** (Jean, D-845). A forged BN254 proof mints value nobody can see.
2. **Ship one release that, from a height, refuses every BN254 payment.** It is a hard fork.
3. **The same release turns on the migration route:** the dormant emergency spend mode (D-847, D-848), if Story 24.6 has built it. It has not yet.
4. **Holders keep their seed, stop sending at the warning, update the wallet and move their coins** once `A` is past the rewind cap. The move is public, in two steps.
5. **What cannot be repaired:** coins forged before the switch, and privacy already given away. **If coins were forged, honest holders may lose most or all.**
6. **Payments to others may stop** until a new private proof exists.
7. **Seven gaps in the emergency mode as the record now writes it** (section 4). Some let a miner take or destroy the coins being moved.

## What is built, and what is not (2026-12-07)

| Piece | State | Record |
|---|---|---|
| Hybrid authority signature: definition, model, node verifier | built | Stories 23.1, 23.2 |
| Hybrid **city** keys (awards, cancellations, the key slots of a term addition and a re-key) | built. The MainNet and TestNet city tables are placeholders | Story 23.3 |
| Hybrid Foundation signer; founder checkpoint key and both co-signatures of a re-key | built. On MainNet and TestNet their SLH-DSA halves are placeholders nobody can sign with, so no Foundation or founder signature is accepted there | Stories 23.4, 23.5 |
| A sealed form and tools for a hybrid key (`agc_sign keygen`) | built; no real key made with it | Story 23.6 |
| A ten-process run; the founder's keys | **not built** | Stories 23.7, 23.8 |
| The proof replacement hook (a new body list; a list can be retired by header version) | built; used once for real (the two-input list) and once in a LocalNet test | D-222; Stories 13.8, 14.8a, 17.20, 17.21 |
| A hash-based migration proof | **measured only**, `[RESEARCH-GRADE]` | Story 24.2; `bench/pq-migration-proof/RESULTS.md` |
| A test of what the limits do with an item of that size | built: **the hook does not carry it as the code stands** (section 7a). Opaque bytes, not a proof; nothing activates a list | Story 24.3; DW-1404, DW-2120 to DW-2124 |
| The dormant emergency spend mode | **approved by the founder, not built; rules written, build after genesis** | D-847, D-848, D-900; Story 24.6 (documents); [`quantum-emergency-mode.md`](quantum-emergency-mode.md) |
| The hybrid handshake per payer-payee pair | **approved by the founder, not built** | D-847, D-848; Story 24.7 (10 points `[ESTIMATE]`) |
| Any release that switches anything; any rehearsal | **none** | |

---

## 1. The exposures

| Part | What a quantum break gives an attacker | Answer, and its state | Record |
|---|---|---|---|
| **The payment proof** (PLONK and KZG on BN254) | He mints coins that look like any other, and states any `owed`, fee and city. Amounts are hidden, so a careful forger is not seen. **[DERIVED]** One discrete logarithm is enough: it recovers the setup secret from Ignition's public points, and every later forgery is ordinary computing. **He cannot take your coins, but he can burn any whose nullifier he sees** (section 4, item 6): ownership is a hash (`pk = Poseidon2(TAG_PK, sk)`), yet a forged proof can state any nullifier | refuse BN254, then migrate (section 3). Not built | `crypto-assumptions.md` §1, §4; `circuits/plonk/REGISTRY.md` §2; D-845 |
| **The note key exchange** (Grumpkin) | With a recipient's address (`pk_d`, not on the chain), he reads what that address received: how much and when. Not when it was spent | D-804 accepted this. **D-848 reverses it for payments after genesis, but only once Story 24.7 is built before genesis.** Until then D-804 stands | `crypto-assumptions.md` §3; D-804, D-848 |
| **A city's key** | Awards from that city's treasury, bounded by the 10 % monthly commitment cap | hybrid, **built** (23.3): the SLH-DSA half must be forged too | D-844; `authority-keys.md` §2 |
| **The Foundation signer** (hybrid) | Foundation payments up to the whole balance; term decisions | hybrid, **built** (23.4): the SLH-DSA half must be forged too. MainNet's and TestNet's half is a placeholder until 23.8, so no signature of this role is accepted there | D-844; `authority-keys.md` §3 |
| **The founder checkpoint key** (hybrid) | Checkpoints that can pin nodes and split them. It cannot re-point a node or move money | hybrid, **built** (23.5): the SLH-DSA half must be forged too. MainNet's and TestNet's half is a placeholder until 23.8, so no checkpoint can be made there | D-231 §4; D-844; `design.md` §2.3 |
| **Both of those two together** | **A re-key of any city to the attacker's own key**, three epochs ahead and in public. **[DERIVED]** Both co-signatures are hybrid since 23.4 and 23.5, so this route needs both SLH-DSA halves forged too. Until 23.8 puts the real halves in, no re-key can be signed on MainNet or TestNet at all | as above | D-812; `design.md` §2.3 |
| **The per-award key `k1`** (stays Ed25519) | A fast machine could race an award's first sync and name its own payee, or release the first stage early | left out (D-844 item 9; Jean dissents). Trigger: a public estimate that a machine breaking a 256-bit curve key in under one hour exists or is two years away | DW-1562 |
| **The Monero parent chain** | No forged AGC block. Miners may leave, and AGC's proof of work weakens | section 6 | D-845 |
| **The hashes** (Poseidon2, SHA-256, BLAKE2b, RandomX) | Shor's algorithm does not apply to them. The whole migration route rests on Poseidon2, **whose margin is not established**, classical or quantum | none | `crypto-assumptions.md` §6 item 1 |
| **Past payment proofs** | If they leaked their witness, `sk` would be in it. The project argues they hide it, as a candidate argument that checks a necessary count only | **not established** | `zk-and-encryption-arguments.md` Part A |
| **The channel that carries a release, and node-to-node transport** | A forged release would be worse than the break | **not analysed in any record read for this page.** No release-signing procedure was found in `docs/` (DW-1684) | Story 16.20 |

---

## 2. The trigger

**What it is.** A public, credible warning: a named demonstration, or an announced machine with a published estimate. **Never a detected theft** (Jean, D-845). By the time a theft shows, if it ever shows, the supply is already forged.

**What it cannot cover.** A machine built in secret gives no warning. The only on-chain signals are arithmetic, and a careful forger produces none (`soundness-break-playbook.md` §3.2).

**Who decides.** `soundness-break-playbook.md` §3.2 reads D-65's triggers T1 and T7 as making the release the founder's, **pending his and Heiko's confirmation**. That the same holds for declaring a quantum warning met is **an open governance question** (question 1, section 8). What happens if he cannot be reached is also open.

**How nodes learn it.** By a release that operators install. The chain obeys no signed switch, and no such rule exists.

**An option, recorded with its risk and not recommended.** A signed item that halts BN254 payments with no release. It would act on every node at once. It is also a new consensus rule and one key that can stop every payment; a thief, or a quantum forger of that key, would hold it. The room closed exactly this idea for a soundness break (D-818; `soundness-break-playbook.md` §10, C1). Reopening it is the room's question before Story 1.12.

---

## 3. The steps, in order

`A` is the last height under the old rules.

| # | Step | Owner | Cost |
|---|---|---|---|
| 0 | **Before any warning** (before Story 1.12): finish Epic 23; build Stories 24.3, 24.6 and 24.7; close section 4; write how a release is signed; rehearse the switch on a test network | main machine; the founder for keys | 24.3: 3, 24.6: 8, 24.7: 10 points `[ESTIMATE]` (`epics.md`); the rest not estimated |
| 1 | **Decide the trigger is met** | The founder (open question 1); the room advises | time: not established |
| 2 | **Choose `A` and release** | the room proposes, the founder decides; operators install | a hard fork. Time to build: not established |
| 3 | **From `A + 1`, refuse every BN254 payment** | every upgraded node | no ordinary payment, and no private one, until a new proof system |
| 4 | **Move coins through the migration list**, no reveal until `A` is past the rewind cap (section 4, item 6) | each holder's wallet | public amounts; two steps; a fee |
| 5 | **Keep the chain running** | miners, operators | sections 4 and 6 |
| 6 | **Later: restore private payments** with a proof that does not rest on a curve | the room; external review (I-9) | not established; no candidate fits today |

### Step 2: choosing `A`

- A short margin strands operators. A long one lets the forger print more.
- The rewind cap is `MAX_REWIND_DEPTH`, **1,440 blocks** (`mechanisms.md` §2), about a day at 60 s. About **twenty hours** of it are usable by an operator who upgrades late (`soundness-break-playbook.md` §4, derived there, not measured). Past it, the node needs a manual resync.
- How long operators need between the announcement and `A` is not established.
- The new rules need most of the hash rate to follow them (same section).

### Step 3: the refusal

- **What is refused:** the one-input list, the two-input list, and any later BN254 list, including Story 24.7's new circuit. **Every one, not only the first.**
- **How:** a later `ConsensusConstants` entry with `effective_from_height = A + 1`, and a new header version whose list set keeps each old list **retired** (its count must be zero) (`design.md` §2.6; Story 17.20). ⚠️ **The one-input payments are not a list of any set** (`blocks/agc_block/lists.rs`), so they need a rule of their own that refuses them from `A + 1` (DW-2120). A later entry keeps the genesis id. A test that guards the constants must be changed on purpose, and the pruned-record layout of the new version must be written (`soundness-break-playbook.md` §11 and step 4).
- **The old keys stay compiled in** to replay history to `A` (same playbook, §5).
- **What does not stop. [DERIVED]** Coinbase notes, award releases and Foundation payments carry no payment proof, so they go on. The last two rest on authority signatures, which is one more reason Epic 23 comes first.
- **A founder checkpoint cannot do this step.** It supplies no rule and no key (D-231 §4; D-222).
- A wallet must not show a payment as confirmed from a node that has not upgraded (same playbook, step 10).

### Step 4: the migration list

**The route the founder approved: the emergency spend mode** (D-847, D-848; Story 24.6, not built). It carries **no proof**.

1. **Register.** `mig = Poseidon2(TAG_MIGRATE, sk)`, with one destination `pk' = Poseidon2(sk')`. No fee. Bounded by a per-block cap, an expiry if not revealed, and a small hash-based proof of work. The tag, the cap, the expiry and the work are not yet set. **No miner is paid to include one** (section 4, item 7).
2. **Wait 10 blocks** (D-848 item 3).
3. **Reveal.** `sk` and each note's opening (amount, blinding, stamp, leaf index). Each node recomputes `pk`, the commitment, its place in the tree and the nullifier, and adds that nullifier to the **same** set (I-11). Amounts balance in the clear (I-12). The reveal pays the fee for both steps. Any later reveal of that `sk` pays only the registered destination.

- **Size** (the room's arithmetic, not built): about 80 B to register, 200 to 300 B to move a wallet's coins (D-847). **[DERIVED]** It grows by about 52 B a note, so a wallet with many notes costs more.
- **Fee, [DERIVED]** from those sizes at 894 base units a byte (`fees.md` §9): about 0.00025 to 0.00034 AGC.
- **Capacity, [DERIVED]**, if blocks held nothing else, at the 27,230 B floor median (`fees.md` §9): about 70 to 97 wallets a block, 100,000 to 140,000 a day, before any per-block cap. 100 million wallets would take two to three years at that rate. A median that grows with use would raise it; the rate under load is not established.
- **What a quantum computer cannot do to it:** Shor does not forge it. It rests on Poseidon2, whose margin is not established, and it **accepts forged notes already in the tree**.

**The other route: a hash-based zero-knowledge proof** of "I know `sk` for a note in the tree" (D-845). Measured by Story 24.2, `[RESEARCH-GRADE]`, on one server, one witness:

| | proof size | zero-knowledge | prove | verify |
|---|---|---|---|---|
| A (small field) | about **324 KB** | yes, as far as its library claims | 7.3 s on 12 threads, 14.2 s on one core; 3.18 GiB | 3.7 ms |
| B (BN254 field) | about **67 KB** | **no: it publishes `sk` and the note** | 0.35 s on 12 threads, 0.79 s on one core | 9 to 13 ms |

- A's library claims **102.8 bits conjectured, 65.5 proven** (`RESULTS.md`; not a review). **No phone was measured.**

- ⛔ **Neither fits in a block while the median sits at its floor** (at most 54,460 B; `RESULTS.md`; DW-1404). B fits a block's byte caps from an effective median of 33,925 B, A from 162,983 B, and a block above the median burns part of its fees. Since Story 17.28 (`SURGE_FACTOR` 3, D-919 item 1) the short window lifts the effective median to at most 81,690 B over a floor-level long-term median, so only B is within its reach; A and the 488,804 B placeholder need the **long-term** median at 54,328 B and 81,484 B first (2.0 and 3.0 times the floor). At 10 the placeholder was inside 272,300 B. Byte caps are not the only limits (section 7a). A hard fork would have to add its own limit. **This is open for the room before Story 1.12** (DW-1404).
- The measured statement proves ownership only: no public amount, no bound destination, no demurrage (DW-1405; `RESULTS.md`). A usable one needs all three.
- So it is **not** the day-one route. It is a research path to step 6.

**The cap on forged supply, which D-847 does not carry.** Coins forged before `A` have openings their forger knows, so **they pass every check above** (DW-1682). **[DERIVED]** D-818 found the hook enough only if the fork enforces the **joint budget**: everything that crosses from the old era, `X + Q + D`, never exceeds `V = pool(A) + K_A` (`soundness-break-playbook.md` step 9, with its three open rules). The emergency reveal is such a crossing. D-847 and Story 24.6 only **report** a migrated total above the audited supply. So D-848 item 4's "what it minted is detectable" is narrower than it reads: forged coins that are fewer than the honest coins never moved are never seen. **[DERIVED]** The node can tell a note created after `A` by its leaf index, so a moved coin need not be counted twice.

**With the cap**, the supply is bounded and **honest holders are not made whole**: whoever crosses first takes the budget, and "honest holders should expect to lose most or all of what the forger can reach" (same playbook, §12 limit 2, which restates §3.2). If the warning came in time and nothing was forged or burned, nobody loses.

### What the wallet does

1. Learns of the switch from its release. Nothing on the chain announces it.
2. **Stops sending at the warning**, not at `A`: a pending payment shows its nullifiers (section 4, item 6).
3. Lists its own notes (it has scanned them already) and makes a **new** `sk'` from the seed for the destination. The derivation is not yet defined.
4. Registers. Waits for the delay. **Checks that no earlier registration of its `mig` names another destination** (section 4, item 1). **Does not reveal until `A` is more than 1,440 blocks deep** (item 6). Only then reveals. These checks reduce the risk; they do not close items 2, 5 or 7.
5. Pays the fee out of the coins moved. Confirms the destination note.

### What the user does

- **Before a warning: nothing but keep the seed safe.**
- **At the warning: stop sending.**
- After it: update the wallet from a source they can verify, then move the coins when the wallet says.
- A late user loses no deadline: a pool is never closed (D-222). With the cap, a late user may find the budget spent. What demurrage a move pays is not yet defined (section 4).

---

## 4. Gaps in the emergency mode: back to the room before Story 24.6 is specified

Items 1 to 4 were found on 2026-12-06 by this page's writer; items 5 to 7, and the corrections to 2 and 3, by Jean's read the same day. Neither is external review (I-9). **[DERIVED]**, on paper, no code exists. These do not reverse the founder's approval. They are for the room.

1. **The registration does not bind its destination to `sk`** (DW-1680). `mig` travels in clear. Anyone who sees a registration, a miner above all, can copy `mig`, name his own destination and be mined first. "The earliest registration wins" then pays him when the owner reveals. A wallet that checks before revealing avoids the theft but can be blocked this way again and again. *Candidate repair:* each registration also carries a seal, `Poseidon2(tag, sk, destination)`, and the winner is the earliest live registration **whose seal opens** under the revealed `sk`. Junk registrations can still crowd the per-block cap.
2. **A reorg deeper than the delay, or censorship past the expiry, redirects the coins** (DW-1683). Once a reveal is broadcast, `sk` is public. A branch that forks below the registration can register first with a valid seal; ten blocks is far less than the 1,440-block rewind cap. A miner who keeps the reveal out until the registration expires can then register himself. Both are likeliest when hash power has left (section 6). The delay and the expiry are security parameters, not conveniences. **The seal of item 1 closes neither, and censorship past the expiry stays open until the expiry rule itself changes.** No replacement rule is on record.
3. **Revealing `sk` exposes much of the wallet's past, not only the move** (DW-1681). A nullifier is `Poseidon2(TAG_NULLIFIER, sk, commitment)`. With `sk` public, **anyone, with no quantum computer**, can compute it for every published commitment. A match in the nullifier set names a **spent** note of this key and when it was spent; the public `owed` and age then give amounts for many (`crypto-assumptions.md` §5). Notes that carry their `pk` in clear under this key (coinbase notes) are named too, spent or not. A release note sits under its award's own key (`wallet/src/keys.rs`, `sk_C`), so it is named when that key is revealed. And `sk` gives `pk`, which is in the address (`pk ‖ pk_d`), **so every payer can name the wallet**. D-847 says privacy is lost "for spends made in emergency mode". It is more than that.

   📐 **Dated note, 2026-12-08 (Story 24.7c, D-909) `[CANDIDATE]`:** **The nullifier over `r` (D-900 item 2; written in the circuits beside the running ones, not live) narrows this: it stops anyone who holds only `sk` from naming spends. A payer, who knows the `r` of the note it made, and notes that publish their `pk` or `r` (coinbase, releases, Foundation payments) stay exposed, and so does the wallet's `pk`, by which every payer can name it** (DW-1681, still open; the cutover is Story 24.7a).

   📐 **Dated note, 2026-12-09 (Story 24.7a, P7b; Heiko's read) `[CANDIDATE]`:** the nullifier over `r` is live since the cutover. "A revealed `sk` names no spend" is true for **encrypted notes only**: a coinbase, a Foundation payment and a stage release have an `r` derivable from public block data (`wallet/src/scan.rs`, "Public notes"), so a revealed `sk` still names their spends, spent or not. The wording of the narrowing above is read with that exception.

4. **Forged coins pass, and no rule on record limits them** (DW-1682; step 4).
5. **The reveal is not signed, and only its destination is bound** (DW-1685, **critical**). It carries no signature and no proof, and `sk` is public once it is broadcast. A miner can rebuild it with the fee set to the whole value, choose the demurrage city, or give the output a blinding the owner cannot open. **Item 1's seal fixes none of this.** *Repair:* the node fixes the fee **exactly** (not as a floor), fixes the city and `owed`, and derives the output note itself; or the seal binds every one of them.
6. **A forger can burn notes** (DW-1686). A forged proof can publish any nullifier. He copies yours from a pending payment and gets his mined first: the note is dead, and a later reveal of it is refused. After a reveal, a reorg that forks below `A` does the same to every note of that `sk`. **So wallets stop sending at the warning, and no reveal is made until `A` is past the 1,440-block rewind cap.** A note whose nullifier was already seen stays at risk until `A`. No rule on record enforces the wait.
7. **No miner is paid to include a registration** (DW-1687). It pays no fee (D-848 item 3), and above the median it costs the miner width penalty, so he has reason to leave it out. The per-block cap must also keep `cap × registration size` plus the other bytes that pay no fee (92 B at list-set version 0, more with a new list's count) **at or below the 27,230 B floor**, or the invariant of `fees.md` ("Block weight": the penalty never exceeds the fees) no longer follows.

**Also not defined, for Story 24.6's spec:** what demurrage a reveal pays and which city it names; that a registration, once revealed, never expires (notes sent to that `sk` later must still go only to the destination); and how a holder pays **someone else**. As written, a reveal sends everything under one `sk` to one destination, with no change output. **So during the emergency AGC may have no ordinary way to pay at all.**

---

## 5. What is lost and cannot be repaired

- **Coins forged between the break and `A`.** They look like any other coin. The cap bounds the total, not who holds it. Value already traded away for goods is gone. **Notes the forger burned** (section 4, item 6).
- **Value paid out of forged `owed` and fees** into city counters and to miners before `A` (`soundness-break-playbook.md` §3.2).
- **The privacy of published ciphertexts under today's note encryption** (D-804: "No upgrade repairs published history"). **If Story 24.7 lands before genesis, no MainNet payment is ever under that scheme** (D-848's claim for an unbuilt story; it then rests on ML-KEM-512, a lattice assumption, since Grumpkin falls). If it does not land, every payment before the switch is readable by someone who has the address. TestNet history is under whatever scheme it ran.
- **`(owed, age)` and the city** were always public (K-2). 📐 *Story 24.7a, 2026-12-09: since the cutover the age is private; `owed` and the city are what is public.*
- **Privacy of every migration**, and of much of the moving wallet's past (section 4, item 3). **[DERIVED]** This undoes part of D-848 item 4 for anyone who migrates: every payer who holds the address can name the recipient.
- **A forged authority signature already applied**, for any authority key not yet hybrid when the break comes.

---

## 6. The Monero dependency

**What AGC's proof of work rests on.** Monero miners' RandomX hashes, through merge-mining (`design.md` §2.2). An AGC block carries a Monero header, a RandomX key and Merkle proofs; **it carries no Monero difficulty, and AGC reads no Monero chain** (`launch-security.md` §A.2).

**What a quantum break of Monero's keys does.** Monero's keys are Ed25519, so the same machine reaches them (D-845). **[DERIVED]** It makes no invalid AGC block valid: AGC checks hashes, not Monero signatures. The harm is indirect. If Monero loses its value or stops, its miners may leave, and AGC's work leaves with them. How fast, and how far, is not established. **A full Monero stall was never measured** (`design.md` §2.5; DW-23).

**What a sudden fall of hash power does.**

- **Difficulty** retargets from AGC's own headers over 90 blocks, and no solve time counts above 360 s (`consensus-register.md` A30), so it comes down only over many blocks. Meanwhile blocks are slow. The MainNet floor is 600,000 (`design.md` §2.5).
- **Everything counted in blocks stretches in time**: epochs, the activation margin, the 10-block delay.
- **A stalled Monero template stops being accepted.** A RandomX key may not be named more than 8,256 blocks after this chain first saw it (about 5.7 days at 60 s). A new key passes, so mining can go on, but only with software that builds one (`consensus-register.md`, "The seed-age rule"). No AGC tool or runbook for that was found.
- **Reorgs get cheap.** Hash power that left can return as an attacker's. With 1 % of Monero merge-mining AGC, a pool with 0.51 % of Monero is a majority (`launch-security.md` Part F). A node still refuses a reorg deeper than 1,440 blocks; two sides of a longer split stay apart until someone resyncs.

**The founder checkpoint's role** (D-231 §4; `design.md` §2.3). It can stop a node reorging below a block it already follows. It is honoured only if that branch carries at least 50 % of the heaviest known branch's work since the fork, so **[DERIVED]** an attacker with more than twice the honest work gets past it. It binds only until retirement (`launch-security.md` Part A) and is advice afterwards. It cannot re-point a node, change a rule or move money. **No step here asks it to.** It is only as good as its key: hybrid keys (23.5, 23.8) first.

**What a node operator does.**

1. Install the release.
2. Treat recent blocks as unsafe for longer. No confirmation count is established.
3. **Compare tips with nodes you trust.** If yours is on the wrong branch, **resync from scratch** (`incident-runbook.md` §2.2). Do not wait for the node to say it is stuck: on a measured split past the cap the losing nodes stayed `healthy` and `--repair-agc-state` refused (`NOT STUCK`). Story 18.13 has since added a reporting rule (DW-1095); it was not re-run on ten nodes.
4. Submit a founder checkpoint received through a channel they trust, while it still binds.
5. A change of Monero's mining algorithm has a built fork path (`design.md` §8, M-3). **Leaving merge-mining altogether has no design.**

---

## 7. The stop rule: does any step need what the format cannot give?

- **Refusing BN254** fits the built hook for the two-input list and any later list (a retired list). ⚠️ **The one-input payments are in no list set**, so refusing them needs a rule of its own from the activation height (DW-2120; step 3). That rule is not built.
- **The emergency list** fits it too: a new body list, small enough for today's limits. Its activation height **must** come from a later release entry. As the code stands, a value fixed in the genesis inputs cannot be changed without changing the genesis id (DW-1253), so **Story 24.6 must not make the activation height one.** Its registration cap is bounded by section 4, item 7. "Fits" is a reading, not a test.
- ⛔ **A hash-based migration proof does NOT fit today's block limits at the floor median** (DW-1404). That step needs a limit the current constants do not give. It is already filed and open for the room before Story 1.12. Section 7a lists every limit.
- **No step needs the founder key to act outside D-231 §4.**
- Section 4's repairs change the design of an unbuilt story, not a frozen byte. They go to the room before Story 24.6 is specified, and so before Story 1.12; item 3 before Story 24.7 freezes the circuit.

---

## 7a. A migration proof of the measured size against each limit (Story 24.3)

`[CANDIDATE]`. What was offered is **opaque bytes, not a proof**: byte 0 in the reserved range, appended by hand to a real version-0 block as a seventh `u32` count of 1 and one item with no length prefix. No list, kind, label, key row or constant was added, and **no node of this release reads or accepts it**. Nothing here was audited (I-9). This section is about the proof route only: **the emergency mode of D-847 and D-848 carries no proof, and none of these findings covers it** (Story 24.6).

The three sizes:

- **B** = 67,754 B, prover B's largest sample `[MEASURED]`. It is **not zero-knowledge**.
- **A** = 325,869 B, prover A's largest sample `[MEASURED]`, zero-knowledge as far as its library claims.
- **P** = 488,804 B, half over A `[ESTIMATE]`. The measured statement has no public amount and no bound destination (DW-1405), so a usable item may be larger than A.

**Decided by** says `test` where a test of the node's own code asserts the verdict (the names start `story_24_3_`), and `reading` where it was read and not run. Figures not tagged otherwise are `[DERIVED]` from the constants named. Paths: `core/` is `node/base_layer/core/src/`, `agcnode/` is `node/applications/agc_node/src/`, `math` is `reference/phase1-math/src/lib.rs`. `M` is the effective median. The payment formats here are this release's (778 B and 822 B): the pair-key codec beside them (`validation/payment/wire_pair.rs`, not live until Story 24.7a) was not offered the item, and the line numbers are those of the tree before that cutover.

### The block and its body

| Limit | Where | Value | B | A | P | Decided by | What a later fork would have to do |
|---|---|---|---|---|---|---|---|
| Whole length, checked before the header is decoded | `core/chain_storage/agc_state/mod.rs:2844`; `core/blocks/agc_block/codec.rs:131`; the push handler `core/base_node/comms_interface/agc_blocks.rs:115` | fee-weight cap + 46,544; 101,004 at the floor | passes under a header of up to 33,154 B; refused here too under a longer one (a header may be 46,544 B) | **refused** | **refused** | test (the handler: reading) | follow the fee-weight cap below |
| Fee weight, at the floor median | `core/chain_storage/agc_state/mod.rs:893`; `math:1009`, `math:1068` | `min(2M, 2^25)`; 54,460 at `M` = 27,230. Largest item: 54,364 | **refused** | **refused** | **refused** | test | its own height-gated limit (D-849), not an edit of a genesis constant (DW-1253) |
| Fee weight, at a raised median (the short window may lift `M` to `SURGE_FACTOR` times the long-term median: **3 times since Story 17.28**, D-919 item 1; 10 times before) | `math:1023`, `math:1062`, `math:1068` (lines at Story 17.28) | smallest `M`: B 33,925, A 162,983, P 244,450. From a long-term median at the floor the short window reaches at most 3 × 27,230 = **81,690**: B only. A and P are out of the short window's reach and need the **long-term** median to rise first, to **54,328** and **81,484** (2.0 and 3.0 times the floor, `ceil(smallest / 3)`), which only weight sustained across the long window can do (at most 1.7 times a half year, JR-8). At 10 all three were within 10 times the floor (272,300) | passes from 33,925, by the short window alone | passes from 162,983, once the long-term median is at least 54,328 | passes from 244,450, once the long-term median is at least 81,484 | test | nothing, if real traffic holds `M` there. Since Story 17.28 no cheap "pay for a wide median" route reaches A or P: a majority filling its own blocks lifts `M` to 81,690 at most (DW-1404) |
| With payments stopped, from the floor | `math:1062`, `math:1353`; the node's width windows | `M` can reach at most 32,864, so a block's fee-weight cap is at most 65,728 (today's lists, with one more count, fill at most 32,864 of it). This counts the blocks of today's lists (the coinbase, the counts and the Mechanism 3 budget); a later list outside that budget would add weight and was not modelled | **never fits** | **never fits** | **never fits** | test | on a young or quiet chain the limit above is required, not optional |
| With payments stopped, on a chain that had been busy | `math:1076` (the long-term clamp); the node's width windows | `M` falls by at most 1.7 times in each half of the long window (half a year). From a **long-term** median of 244,450, which is exactly P's smallest `M` (since Story 17.28 a long-term median that high comes only from weight sustained across the long window: the short window lifts `M` to at most 3 times it, and P needs a long-term median of at least 81,484 in any case). A median lifted only by the short window over a low long-term median instead falls back within the 200-block short window (reading) | fits for about 2 years | fits for about half a year | fits for about half a year | test (from 244,450 only) | how long depends on the median at the stop. For B it is longer than the "months" of D-849's note below |
| The template's cap | `core/agc_service/template.rs:85` | the fee-weight cap (less a header margin near the ceiling) | as the fee weight | as the fee weight | as the fee weight | reading | the template must also carry the new list |
| Absolute ceiling | `core/blocks/agc_block/codec.rs:71`, `:233`, `:255`; `math:1027` | 2^25 | passes | passes | passes | test | nothing |
| The declared size of a block built from a message | `core/blocks/agc_block/codec.rs:143` | the header, the payments and each list at its smallest, against 2^25 | passes | passes | passes | reading | add the new list to the sum |
| Mechanism 3 byte budget, **only if** a fork counted the list inside it | `core/chain_storage/agc_state/mod.rs:3022`; `math:1353` | `max(5 % of M, 32,768)` | **refused** below `M` = 1,355,080 | **refused** below 6,517,380 | **refused** below 9,776,080 | test (the arithmetic) | do not count the list inside it |
| The width penalty and the floor fee | `core/chain_storage/agc_state/mod.rs:2863`; `math:1000`, `math:1089`; payments' floor `core/validation/payment/mod.rs:645`, `:910`; the template's marginal rule `core/agc_service/template.rs:205`, `:229` | 894 base units a byte of the item covers the penalty in a block that holds only the coinbase and the item. Beside other bytes above the median, the penalty the item adds can reach 1,788 a byte `[DERIVED]`: B added to 300,000 B at `M` = 200,000 adds more than its fee, and a template using the marginal rule would leave it out | alone: covered, about 0.061 AGC | alone: covered, about 0.291 AGC | alone: covered, about 0.437 AGC | test (the coinbase rule and one case beside other bytes); reading (the 1,788 bound, the payments' floor and the template) | set the item's fee rule; no rule of this release charges it |
| The list set of a header version; the body decode | `core/blocks/agc_block/lists.rs:92`, `:126`; `codec.rs:348` | six lists, version 0 only; bytes after the last are `TrailingBytes` | **refused** | **refused** | **refused** | test | a new list in a new header version's set |
| The header version | `core/validation/header/header_full_validator.rs:63`; `lists.rs:166` | an unscheduled version is refused, and has no list set | **refused** | **refused** | **refused** | test | a height-activated constants entry and a `LIST_SETS` row |
| A pruned record's layout | `core/blocks/agc_block/lists.rs:202`; `pruned.rs:220` | version 0's list set only | **refused** | **refused** | **refused** | test (the layout check, an unknown version and another set) | write the new version's layout, or pruning nodes cannot prune |
| The item offered as a payment | `core/validation/payment/wire.rs:231`; `wire2.rs:197` | byte 0 of `0x31` and above is refused first | **refused** | **refused** | **refused** | test | nothing: it is meant to stay refused |
| The message form of a body | `core/proto/block.proto:79`; `node/applications/minotari_app_grpc/proto/block.proto:135` | fields 1 to 8; a ninth is dropped unread | not read | not read | not read | test (the first file); reading (the second) | a field in both |
| A list reader's count bound | `core/blocks/agc_block/items.rs:384` | a count times the smallest item, against the bytes left; no per-item size | passes | passes | passes | reading | give the new item its own encoding, with a length |

### Relay, mempool and the node's doors

| Limit | Where | Value | B | A | P | Decided by | What a later fork would have to do |
|---|---|---|---|---|---|---|---|
| Relay kinds and their bounds | `core/agc_service/item_relay.rs:47` (16 KiB a payment), `:83`; the peer's door `core/base_node/sync/agc_sync/service.rs:1349`, `:1359` | kinds 1 to 9, the largest 32,768 | **refused** | **refused** | **refused** | test | a new kind with its own bound |
| gRPC submit doors | `agcnode/grpc/agc_payments.rs:35`, `:98`, `:123` to `:132`, `:179` | 16 KiB a payment; at most 32 KiB an item | **refused** | **refused** | **refused** | test | a new door |
| gRPC message size | `node/common/src/lib.rs:83`; `agcnode/lib.rs:561` | 8 MiB | passes | passes | passes | test | nothing |
| The Mechanism 3 item lane | `core/agc_service/item_lane.rs:134`, `:138`, `:196`, `:499`, `:570`, `:625` | no variant for a new item. 131,072 in all, which is all the lane asks of an award, stage action or cancellation; Foundation and term entries have their own bounds; the doors apply per-item bounds of at most 32 KiB | **no variant** (the total would hold one) | **no variant**; over the total | **no variant**; over the total | test (the constants only); reading (the variants and the checks) | its own pool or lane, with a byte bound |
| The payment pool | `core/validation/payment/mempool_priority.rs:22`, `:199`, `:364`, `:384` | takes `AnyPayment` only; 2^24 bytes would hold 247, 51 and 34 | **refused** | **refused** | **refused** | test (the item does not decode as `AnyPayment`; the arithmetic); reading (the pool's type) | the same |
| A compact announcement | `core/agc_service/relay.rs:285`, `:335`, `:717`; `core/blocks/agc_block/items.rs:468` | length bound 1,677,741 (would hold 24, 5 and 3), but its items are decoded as exactly five lists, it has no field for another, and a rebuild builds only today's lists | **refused** | **refused** | **refused** | test (the decoder); reading (the length bound and its counts, which the test re-types from a private function; the fields and the rebuild) | a field or ids for the new list, a rebuild and a fetch for it |
| The item relay's queue | `core/agc_service/item_relay.rs:73` | 1,024 **items**, no byte bound | passes | passes | passes: a full queue would be 500,535,296 B | test (nothing dropped at 40 items); reading (no byte bound) | bound it in bytes (DW-2121) |
| Pending retries | `agcnode/agc_relay.rs:62`, `:172` | 512 retries, each holding its own copy | passes | passes | passes: up to 250,267,648 B | reading (the copy); test (the product) | bound them in bytes, or share the bytes (DW-2121) |
| The block relay's queue | `core/agc_service/item_relay.rs:76` | 8 blocks, shared and not copied a peer | passes | passes | passes | reading | nothing |
| Send deadline against the slowest uplink | `agcnode/agc_block_relay.rs:51`, `:57`; `agcnode/agc_relay.rs:49`, `:52`; `agcnode/time_budgets.rs:54` | 10 s, 16 sends at once, 2 Mbit/s up. With all 16 sharing, the largest that leaves in time is 156,250 B (not asserted by a test) | alone 0.27 s; 16 sharing 4.3 s: passes | alone 1.3 s; 16 sharing 21 s: **past the deadline** | alone 2.0 s; 16 sharing 31 s: **past the deadline** | test (arithmetic only; no link was run) | fewer sends at once, or a deadline by size (DW-2122) |
| The admission budget for proof checks | `core/agc_service/junk_defence.rs:97`, `:126`, `:143`, `:145` | a charge by list, in microseconds; no row for a new list. B's measured verify, 9 to 13 ms, is above the one-input charge of 6,400 us; A's is 3.7 ms `[MEASURED]`, on one server | no row | no row | no row | reading | the new list's own charge (D-222, obligations) |

### Frames, sync, the store and the wallet

| Limit | Where | Value | B | A | P | Decided by | What a later fork would have to do |
|---|---|---|---|---|---|---|---|
| RPC and messaging frames, fetch replies | `node/comms/core/src/protocol/rpc/mod.rs:37`; `node/comms/core/src/protocol/messaging/protocol.rs:106`; `core/agc_service/relay.rs:72`, `:87`; `core/base_node/sync/agc_sync/service.rs:130`, `:324` | 6 MiB and 8 MiB | passes | passes | passes | test | nothing |
| One-frame push of a whole block; a compact push's second call | `agcnode/agc_block_relay.rs:216`, `:236` | one RPC frame | passes | passes | passes | test | nothing |
| Pieces | `core/base_node/sync/agc_sync/pieces.rs:71`, `:80` | 1 MiB a piece; a reservation of 2^25 | passes (one chunk) | passes | passes | test | nothing |
| Piece time limits and the node-wide reservation | `core/base_node/sync/agc_sync/pieces.rs:83`, `:86`, `:90` | 30 s between two pieces; 600 s a block; 2 x 2^25 node-wide | passes | passes | passes | reading (at 2 Mbit/s up, P alone crosses in about 2 s) | nothing |
| Blocks a sync request | `core/base_node/sync/agc_sync/mod.rs:300` | 128; it counts blocks, not bytes | passes | passes | passes | reading | nothing |
| Sync response, windows, fetch cache | `core/base_node/sync/agc_sync/mod.rs:304`; `push_slots.rs:395`, `:470`, `:635`; `service.rs:123` | 64 MiB, 256 MiB, 1 GiB, 2^25 | passes | passes | passes | test | nothing |
| A branch given as bytes | `core/chain_storage/agc_state/mod.rs:167`; `core/base_node/sync/agc_sync/synchronizer.rs:631` | 1 GiB; 1,440 blocks each carrying one fit | passes | passes | passes | test (the bound); reading (the stream) | nothing |
| The client's buffered responses | `node/comms/core/src/protocol/rpc/client/mod.rs:96` | 32 MiB | passes | passes | passes | reading | nothing |
| The sync's decode budget | `core/base_node/sync/agc_sync/mod.rs:311` | 65,536 elements; the item is one | passes | passes | passes | test | nothing |
| The node's stores | `core/chain_storage/atomic.rs`; `core/chain_storage/agc_block_store.rs` | no size limit of their own was found | passes | passes | passes | reading | nothing for size; the disk cost is the list's |
| The wallet's readers | `wallet/src/grpc.rs:61`; `wallet/src/evidence.rs:29`, `:31`, `:301` | it reads no block bytes; 6 MiB an answer. Its payment evidence expects **five** list roots, version 0's layout | no size limit | no size limit | no size limit | reading | change the evidence layout for the new version |

**What a later fork would have to add, in one place:** a header version and list set; the list's own height-gated block limit; a relay kind, a door, a pool bounded in bytes and a verify charge; a message field; the compact announcement's carriage; the template carrying the list; the list in the declared-size sum; the item's fee rule; byte bounds on the relay queue and retries (DW-2121); sends bounded or a deadline set by size (DW-2122); a pruned layout; and the wallet's evidence layout. This is the list of what the **limits** need, not of everything a migration list needs: the verifier and its key, strict decoding, the statement and the cost of verifying a full block are not covered here (DW-2123). A **new constant** after launch would move the genesis id unless where it is carried is decided first (DW-1253). **Whether the freeze must provide for any of it is the room's question before Story 1.12** (DW-1404). One thing the hook does not give at all: the one-input payments are not a list of any set, so no list set can retire them (DW-2120; step 3).

---

## 8. Open questions for the founder

1. **Who declares the trigger,** and who acts if you cannot? (`soundness-break-playbook.md` §3.2 reads the release as yours under D-65 T1 and T7, pending your confirmation.)
2. **What counts as the warning?** DW-1562 has a threshold for `k1` only. Should the payment switch use an earlier one, since a single success forges for ever?
3. **Do you accept that revealing a key names that wallet's spent notes to anyone, and the wallet to every payer** (section 4, item 3), or should the room find another reveal before Story 24.7 freezes the circuit?
4. **The cap and who loses.** Should the emergency fork enforce the joint budget? It bounds the supply and can leave honest late movers with nothing.
5. **Do you accept that payments to others may stop** during the emergency, until a new private proof exists?
6. **How are releases signed,** so that the one carrying the switch cannot be forged (DW-1684)?

---

## Sources

| Subject | Record |
|---|---|
| Exposures and levels | `docs/security/crypto-assumptions.md` §1 to §6 |
| Decisions | D-221, D-222, D-231, D-804, D-812, D-818, D-844 to D-848 (`docs/decisions/decision-record.md`) |
| The hook | `docs/design.md` "Replacing the proof system" and §2.6; Story 17.20 |
| Forged coins, the cap, the margin | `docs/security/soundness-break-playbook.md` |
| Ownership, nullifier | `circuits/plonk/REGISTRY.md` §2 |
| The measurement | `bench/pq-migration-proof/RESULTS.md`; DW-1404, DW-1405, DW-1406 (laptop rows not measured) |
| Mining and checkpoints | `docs/design.md` §2.2, §2.3, §2.5, §8; `docs/security/launch-security.md`; `docs/consensus-register.md` |
| The plan | an internal planning record (not published) |
| Filed by this story | DW-1680 to DW-1687 (`docs/decisions/ledger.md`) |
| Section 7a | Story 24.3; `story_24_3_` tests; DW-1404, DW-2120 to DW-2124 |

## The room of 2026-12-07 (D-849)

- **Size of the replacement proof.** On a chain at the floor median with payments stopped, a block holds at most 92 + 32,768 B, so the 67,754 B proof does not fit. The activating release must carry its own height-gated block limit; it does not edit a genesis constant, and it keeps `G` as DW-1253 describes. A chain already busy keeps its long-term median for months. By arithmetic, not run.
- **The emergency mode.** The room recommends writing the repaired rules now and building them after genesis, and a nullifier change before genesis. Both wait for the founder: an internal planning record (not published).
- **the founder's answer (D-900, 2026-12-07):** yes to both. The repaired rules are written before genesis and built after it (Story 24.6, now documents only). The nullifier binds `r` before genesis (Story 24.7). Neither is built today. The rules: [`quantum-emergency-mode.md`](quantum-emergency-mode.md).
