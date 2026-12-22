# Open questions — what blocks AGC's own chain, with a recommendation for each

> ### 📐 Written 2026-09-18 by the Professor, alongside [`design.md`](../design.md)
>
> **Numbered `Q-C…` so they are never confused with the Aleo-era `Q0…Q19`**, which are
> archived in [`../archive/eras/aleo/phase-1-open-questions.md`](../../archive/eras/aleo/phase-1-open-questions.md).
> Where a question carries over, its old number is given, and the old file keeps the full
> reasoning.
>
> 🔴 blocks genesis · ⚠️ blocks a component · ⬜ can wait. **A recommendation is not a
> decision.** Every one below is the founder's call.

## 🔴 Blocks genesis

### ~~Q-C0 — Take the frozen `k` table?~~ ✅ CLOSED 2026-09-18 by D-6 (the founder: yes)
**Decided: yes.** Table `reference/phase1-math/k_table.bin`, sha256 `dd653c0e9a1dfe213070ed16276689193de7ef042650f9520188f61779249561`.
*The evidence, as it stood:* The evidence is complete: one lookup against a loop, which beat the
loop 77× on Aleo's fee and ran out of memory at 10.3 GB when proved in a circuit. The flat
rate makes the table 7,910 entries (123.6 KB). `design.md` §4.3.

### ~~Q-C1 — When do checkpoints retire?~~ ✅ CLOSED 2026-09-27 by D-27 + D-29 (H = 50% of Monero at genesis, median of the last 24 epochs)
**D-27 (2026-09-27):** binding until the FIRST of (AGC's own hashrate ≥ H for N months) or (90% of the main curve minted, ~year 14.5); advisory forever after. **D-29 set the numbers** (H = 50% of Monero at genesis, N = 24 epochs as a median), so the "X and N are not derived here" below is superseded.
**Written down 2026-09-28 (Story 1.9, D-40): [`launch-security.md`](../security/launch-security.md) Part A**, the exact predicate a node evaluates from consensus state alone, the never-met case (block 3,825,050, ~14.6 years at most) and the source that confirms Heiko's reason for not measuring Monero. ✅ **Decided by D-42 (2026-09-28):** the per-epoch estimator and the upper median (P-1), how H is frozen (P-2), D-27 item 5's guard (P-7: finality semantics and a 50% work-parity guard), and the acceptance of graduation on total hashrate (LS-2, P-8) and of the launch-day instamine (LS-9, P-9). Jean's review (`launch-security.md` §C.1) is answered.
`archive/eras/monero/architecture.md` §10.2 retired checkpoints once AGC's own hashrate matured. Under
merge-mining the measure is **the share of Monero's hashrate that merge-mines AGC.**
**Recommendation:** state a threshold and a minimum duration before launch (for example,
"≥ X% of Monero hashrate for N consecutive epochs"), so retirement is a published rule and
not a founders' judgement. *X and N are not derived here.*

### ~~Q-C2 — Who merge-mines AGC in year one?~~ ✅ CLOSED 2026-09-27 by D-28 (P2Pool first, fair launch, no private pool deals, founders mine openly from a published address)
**D-28 (2026-09-27) decided the plan. Written down 2026-09-28 (Story 1.9, D-40): [`launch-security.md`](../security/launch-security.md) Part B**, with the residuals D-28 left for this story: the per-pool limit (25% per entity over 3,600-block windows, acted on above 27%, a watch line), the operational remedy (a five-rung public ladder), how long the plan is active (the first 12 epochs) and the no-pool case (gate the launch on the public testnet). ✅ **Those four are decided by D-42 (2026-09-28)** (P-3 to P-6; P-4 to P-6 amended); Jean's review (`launch-security.md` §C.1) is answered.
**At launch, fees cannot cover a pool's cost of running an AGC node.** Without a plan, no
pool joins, and M-1 is wide open. **Recommendation:** a deliberate launch plan, with
P2Pool-style decentralised merge-mining so no single pool dominates, run on purpose until
fee income covers it. *A launch plan, not a protocol rule, and it must exist before
genesis.*

### ~~Q-C4 — The fee schedule: price per byte, and the block cap~~ ✅ CLOSED 2026-09-27 by D-25 (the founder: 112/B constant; median-rule width under a 2²⁹ B ceiling)
**The fee is charged per byte, and "low" means the lowest price at which spam is still
expensive.** The per-byte price and the block cap set each other. **Recommendation:** derive
both from the node cost that M-2 needs covered, then check them against a spam attacker's
budget. `[DECIDED 2026-09-27 — the founder, D-25, D-30, D-31]` **A floor of 112 atomic units per byte** (0.000940 AGC for an 8,392 B payment; 0.000775 AGC at D-33's 6,920 B), anchored to the permanent 600 AGC-per-block tail because AGC has no dollar price; f = 10% is the founder's dial;
**and a block width that follows the median of recent blocks under a 2²⁹ B ceiling**, not a fixed cap. Derivation, and what it does not do
(it cannot fund launch, and it does not bind a miner): [`fees.md`](../fees.md). Story 1.6's measured bytes per output are in (D-32) and are confirmed at Story 1.12's freeze; **Jean's review is still owed**, and the
implementation pass's own attack raised **Q-C29** below.

### ~~Q-C42 — Which proof system freezes at genesis?~~ ✅ CLOSED 2026-11-06 by D-233 (founder)
**PLONK on gnark, on Aztec's Ignition setup.** About 12 s on the cheapest phones is accepted, and the rule against a per-circuit setup stands. Evidence: `design.md` §3.3a, D-232. Note merging, the fee policy and the note trims stay open: D-233 §4.

### ~~Q-C41 — The note tree's capacity: a depth-40 tree at genesis, with the DW-37 rollover kept unbuilt?~~ ✅ CLOSED 2026-10-25 by D-227 (the founder accepted strategy D: depth 40, the index widened to `u64`, the rollover documented and unbuilt; Story 13.11, ~3 points, before Story 13.2)
*The question, as it stood (new, 2026-10-25; `P5`, T1):*
**`P5` (D-65)** — T1 — the tree depth is frozen into the circuit, the verification key, the genesis `note_root` and the chain id G.
**The problem (DW-37):** the note tree holds 2³² leaves, two a payment, never freed: about 2.15 billion payments over the chain's life, 64 days at a billion wallets paying once a month, 7.2 months at 10M wallets paying 30 times a month. Then no payment can be made.
**Measured (Jawad, 2026-10-25):** a deeper tree costs ~78 gates a level and **zero bytes on the wire up to depth 51** (the circuit stays at 2¹³, the payment at 6,920 B); depth 40 is 7,310 gates, proving +0.03 s, verify flat. **The room (Heiko, Jean, Ege), unanimous: strategy D** — depth 40 at genesis (45 years at 1B × 1/month, 27 years with every block full), the leaf index widened from `u32` to `u64` with a test that spends a note past leaf 2³², and the DW-37 rollover documented as an unbuilt escape hatch. About 3 points; a genesis gate before Story 1.12, best decided before Story 13.2 runs. The alternative, B, keeps depth 32 and builds the rollover later as a hard fork (no privacy cost beyond K-2 at an epoch boundary, corrected 2026-10-25; but a deadline fork at peak size, and a filling tree an attacker can use to force it for ~1.7M AGC).
**The full analysis:** [`TRANSACTION-CONSTRAINT-FUTURE.md`](../research/transaction-constraint-future.md) §2. **Owner:** The founder.

### ~~Q-C40 — Split the transaction id into a statement half and a proof half before genesis?~~ ✅ CLOSED 2026-10-25 by D-225 (the founder accepted the room's recommendation: yes; Story 13.9, 1.5 points, a genesis gate before Story 1.12)
*The question, as it stood (new, 2026-10-25, D-224; `P5`, T1):*
**`P5` (D-65)** — T1 — it changes a consensus id that sits inside `body_root`, so a later change is a hard fork of every block. **The founder:** *"6.4 is a priority. i think it is stable for at-least 10 years."* The 6.4 sitting (D-224) found disk is fine but pruned history cannot be CHECKED: the transaction id is one hash over all 6,920 B (D-86), so a node that drops a proof (Story 6.4) keeps a 32 B id it cannot connect to its 392 B statement.
**The question:** change the id to `H(domain ‖ H(statement) ‖ H(proof))` before genesis (Story 13.9, 1.5 points, drafted, parked)? **For:** the same 32 B and the same hashing; D-86's property kept (a different proof still changes the header); pruned history stays checkable; proof-less sync stays possible later without a fork. **Against:** 1.5 points and a gate before Story 1.12; it decides nothing about how a node would sync without proofs. **Recommendation (all three, Jean strongest): yes.** If no: a new node syncs only from archive nodes, every proof verified, and Mechanism 2's audit rests on archives existing for ever.
**Also asked, later (Story 6.4b, P5, T3):** whether ordinary nodes prune BY DEFAULT, whether very old blocks (about 5 years) may be deleted, and whether a node may sync without proofs by trusting proof of work or a release hash. None is needed to launch Story 6.4. (Story 17.11, 2026-12-09: the default part is ruled since, by D-815 section 5 and D-820: the home-node preset prunes, built by Story 16.27; a node with no setting keeps every block, and Story 15.4, held, decides the built-in default.)
**Not this question:** the note tree's 2³² leaves (DW-37; D-224 §5: fills in about 7 months at 300M wallets paying once a month). **Owner:** The founder.

### ~~Q-C39 — Can the payment proof be replaced after genesis without a flag day?~~ ✅ CLOSED 2026-10-25 by D-221 + D-222 (the founder: keep the option open, decide no size now; the hook is a new body list, byte 0's unreachable range `0x31`–`0xFF` reserved, invariants I-11 and I-12; Story 13.8, a genesis gate out of the MVP)
*The question, as it stood:*
**`P5` (D-65)** — T1 — the hook freezes with the payment format at genesis.
**The founder, 2026-10-25:** *"it might happen, that size is too big for a machine, and we need to cut size. If necessary that this decision is made at Genesis, it should be noted."* Then (D-221): *"I do not want to make that decision of size now, if 100M is covered easily by 6.4. I just want the option to be open later."*
A payment is **6,920 B, ~94% of it proof** (`design.md` §9). **Storage needs no fork:** pruning proofs (Story 6.4) keeps 356 B a payment, which covers
100M wallets at one payment a month (2.1 Mbit/s, 433 GB a year; D-221 §2 for 4-10 a month). **Bandwidth does:** a payment carries no proof-system
version, and the node compiles in one verification key and refuses any other (`circuits/payment/vk/`, Story 2.6a), so without a hook a later change
of prover, transcript or circuit is a **flag day**: every node and wallet switches at one height, and every payment proved the old way is refused.
**What is still open, and what genesis must carry: the hook only.** A way for a payment to name its proof system (for example one version byte, ~0.01%
of a payment), so a node can accept two during a migration window opened at a height; a new version is admitted only by a hard fork that adds a key,
never by a signer. **Which smaller proof, and when, is NOT decided** (D-221 §1). Candidates for later, none buildable today: an UltraPlonk-class
~2 KB proof (D-22 item 5: removed from Barretenberg), or a future prover with a universal setup. Folding and per-block aggregation stay ruled out
(D-22 item 5). Precedent: the award format was built without a version byte (`design.md` §2.6, D-123 §3.5).
**Next:** the room (Heiko, Jean, Ege) designs and estimates the hook at its next sitting: where it sits, what the transaction id and `body_root` bind,
and the I-10 test. Related: Q-C31 (channels and aggregation, a research track). **Owner:** the room for the hook; it is frozen with the payment format.

### Q-C31 — Everyday payments off chain: channels, and proof aggregation (new, 2026-09-27, D-36; a research track, not a story)
**`P5` (D-65)** — T3 — adopting channels or proof aggregation re-raises the payment architecture.
At 40-60 payments a person a month, everyday life for a billion people is ~27× the 2²⁹ B ceiling, and ~94% of a payment's bytes are proof. **Two routes,
neither buildable today:** (1) **payment channels**, compatible with demurrage because D-7's rate is flat and memoryless (settled once at close, owed by
age, routed to the city chosen at close); open problems: the privacy of opens and closes on a shielded chain, liquidity griefing, watchtowers, closing
races under D-34's congestible width (Jean). (2) **proof aggregation**, closed for today's provers by D-22 (~29,400 cores at 350 tx/s; folding shows the
folder the witnesses); revisit when provers change. Nothing here touches a genesis constant (Heiko). Related candidate: D-36 item 5's one-in, many-out
circuit, which amortises the proof for one-to-many payments. **Owner: none yet** (Ege's research, when the founder schedules it).

**2026-10-25 note (founder, in the 6.4 sitting, D-224/D-225; NOT decided, no story):** The founder's idea: instead of a new node trusting a founder checkpoint to skip old proofs (the assumevalid shape, which widens I-8), attach to each accepted release checkpoint a **succinct proof that the whole chain through height H was valid**, so a new node checks one proof and trusts no key. It needs recursion or aggregation of the UltraHonk payment proofs (D-22 item 5 ruled folding and per-block aggregation out for now), a pre-release prover, and I-9 review; the node still downloads the statements from someone. The split transaction id (Q-C40, D-225) keeps it possible without a fork. Until a candidate exists: archive nodes bootstrap new nodes (Story 6.4b, not filed). Research track only.

### ~~Q-C30 — What payment frequency does AGC design for?~~ ✅ CLOSED 2026-09-27 by D-36
**Answer:** capacity is stated in payments (the 2²⁹ B ceiling carries 1.68B a month); AGC's on-chain design point is ~4-10 payments a person a month
(168M-420M people); the ceiling stays 2²⁹ B and is raised by a fork on the evidence of real use; everyday payments go to a second layer (Q-C31); no
per-wallet cap, ever. Ege dissented on the ceiling (2³¹). *The question, as it stood (new, 2026-09-27, the founder):*
**Every "N wallets" figure in `design.md` §9, `fees.md` and AGENTS.md assumes one payment per wallet per month** (`design.md` §9's sizing). Nothing
in consensus caps payments per wallet, and nothing can: the chain sees one nullifier per note, unlinkable to a key, so a per-wallet cap is a Sybil
tax on the honest and would need a deanonymiser to enforce (Jean, Heiko, 2026-09-27). **The fee per byte is the only rate limit.** What the frequency
changes is how many *people* fit under the ceiling `[DERIVED]`: 2²⁹ B ÷ 6,920 B = **77,582 payments a block, 1.68 billion a month for the whole chain**,
so **1.68B people at one payment a month, 168M at ten, 56M at thirty.** Demurrage discourages holding, so AGC's velocity should be higher than ordinary
money's, not lower. **To answer:** the frequency AGC designs for; whether the ceiling (C2, D-25) moves with it, and what that does to D-26; and whether
frequent small payments belong on chain or on a second layer. **The founder's call.**

### ~~Q-C29 — Does D-25's fixed 112 atomic units per byte let the median width ever widen for real demand?~~ ✅ CLOSED 2026-09-27 by D-34
**Answer: not under D-30's reward penalty; yes under D-34's.** The width penalty is now charged in fees, `P = C1·(W−M)²/M`, never in block reward, so a
rational miner widens to ~1.5 M a block on floor-fee demand (the floor to 3 MB in ~10 hours), a payment stays 0.000775 AGC, and the emission curve is
untouched. Conditions: `Ml` floored, a rational default template, I-10's baseline stated, and a fee-market simulation owed before Story 1.12. [`fees.md`](../fees.md) §5.3.
*The question, as it stood (new, Story 1.7's implementation pass):*
**At 112 atomic/B a block above the median costs its miner far more reward than the fee it collects (32× for the 36th payment at the tail, 464× in year 1), so under honest load at the floor fee no block exceeds the
median, and it stays at the 300,000 B floor: 35 payments a block, ~756,000 payments a month.** D-30 item 2's growth path needs a majority of miners to forfeit ~1.77M AGC. (D-30's forfeited-reward rule; the code burns the penalty from fees and a majority reaches the cap for ~36.5 AGC, `docs/fees.md` §4.4, Story 17.10.) Monero's own nodes enforce a fee floor
that scales as 1/M² for exactly this reason; D-25 item 1 compared a fixed constant with "price ∝ reward ÷ cap", not with that. Payers *can* bid the road wider, but only at 32-7,300× the floor (F-1's qualification).
**The arithmetic, the source, the options (a)-(d) and what each costs are in one place: [`fees.md`](../fees.md) §5 F-1 and §7** (`bench/fee_model/model.py` §8 reproduces it, and asserts it). This is Story 1.7's Ask First
(a block cap that cannot carry the 1B-wallet load), so it is **the founder's call, after Jean and Heiko have looked. If confirmed it blocks the freeze of C1-C11 in `fees.md`.**

### Q-C8 — What is the annual deposit? (was Q1) · ✅ **CLOSED by D-13: the zone amounts are final as set (D-9)**
⚠️ **Partly resolved by D-9 (2026-09-18):** the single 10,512 AGC/city/year figure is
replaced by five zone amounts (4,000–60,000). **Still open, inherited unchanged:** none of
the five amounts, or the three thresholds between them, has an independent justification —
D-9 named the numbers the founder chose, it didn't derive them. Also still open: `X` (the total
annual mint) was sized against the old flat figure and is stale against the zone total's
+50.1% overshoot (236.73M against 157.68M since D-843, landing with Story 1.26; +45.8%, 229.84M, under D-809, landed with Story 1.24; +83.3% under D-806, +95.3% on the 34,100-city roster); it needs re-deriving, not just accepted.

✅ **Answered by D-809 (founder, 2026-11-13), landed with Story 1.24:** the zone basis moved to the city's REGION population on a new ladder, a 9 % country cap was added (the excess is not minted), and the ceiling was 229,836,200 AGC a year. The five amounts are kept. ⛔ **D-843 (founder, 2026-11-28, landing with Story 1.26) replaced the flat 9 % cap by an adjustment for each country's population, land and GDP; the ceiling is now 236,732,605 AGC a year (`mechanisms.md` §2).**

### ~~Q-C23 — Is a genesis-frozen zone misclassification ever correctable?~~ ✅ CLOSED 2026-09-19 by D-16 (the founder: no, fixed forever from genesis)
**Decided: no.** A zone is fixed forever from genesis, with no correction process (D-16). *The question, as it stood:*
`zone[city]` is write-once, forever, from a single population snapshot at genesis. 64 cities
sit exactly on a zone boundary in that snapshot (round-number populations, themselves a
data-quality flag); Z5 in particular carries the dataset's stalest and thinnest records
(6.0% of rows predate 2015, versus 0.2% in Z1). **No mechanism proposed for a
provably-wrong genesis classification.** Recommendation: none yet — this is a values
question (permanence vs. correctability) as much as a technical one.

✅ **The data-quality skew by zone is answered by D-809 (founder, 2026-11-13), landed with Story 1.24:** every city is measured the same way on one grid (its REGION population), so mixed-source figures no longer set zones. A zone stays fixed from genesis (D-16 is kept).

### ~~Q-C10 — How are judge keys managed across 34,100 cities?~~ ⛔ DOES NOT ARISE — D-45 (founder, 2026-10-04)
**Removed, not solved: there are no judges.** The founder's design authorises with **one key per city**, the
one named in the social-layer list, so there is no judge set to seat, rotate, lose or replace.
🔴 **It is replaced by a different question of the same weight — key custody (D-45 item 4):** one key per
city (decided), hardware-token custody for the MVP (decided), and re-pointing as the recovery path.
*The question, as it stood:*
### ~~Q-C10 (historical)~~ — How are judge keys managed across 34,100 cities? (was Q10)
⏸️ **Parked by the founder 2026-09-27, to be addressed later.** The roundtable split it into four parts (1: what happens to the money when judges are gone; 2: normal rotation; 3: some keys lost; 4: all gone, and who seats the first judges at genesis). Part 1 proposals were on the table, undecided: *(a) the money waits, never lost and never redirected; (b) a 6-monthly judge heartbeat.* Assumes a standing panel (Q-C14). ⛔ **All of it moot under D-45.**
**The largest operational risk in Phase 1**, and not a cryptographic one: rotation, loss,
and the case where a city's judges are all gone. Unchanged by the base.

### ~~Q-C34 — What stops a worthless bid from freezing a city's treasury?~~ ✅ CLOSED 2026-10-04 by D-46 (founder)
**Answer: the social layer, in two measures — a per-user completion ratio (applied vs finished; a pile of
unfinished work bars you from bidding) and the city selecting among bids.** ⛔ Lowest-bid-wins as an automatic
rule is dead. ⚠️ **The attack was mis-stated: it is task capture, not a treasury freeze** — the award's amount
*is* the winning bid, so a 1 AGC bid encumbers 1 AGC. **The chain never sees a bid, so this was never a
consensus question;** it stops blocking genesis and becomes a social-layer launch requirement.
⭐ **One chain-side addition: a signed cancellation releases the encumbrance** (D-46 item 4), which grants no
new power — the layer can already strand a worker by withholding `k₂` — and which **repairs Q-C12**.
⛔ **Rejected as not lean:** tenure to bid, caps on concurrent tasks, and a stake (a wealth gate).
🔴 **Accepted residual, named:** the patient attacker who builds a clean ratio first. *The question, as it stood:*
🔴 **The one hole the round table could not close, and it is not cryptographic.** A task's amount is the
**lowest bid**. An attacker bids 1 AGC on every task, wins, syncs — which encumbers the money — and never
reveals `k₂`. At six months the money returns and he bids again. **Nothing in the path costs him anything.**
**D-45's 10% monthly cap bounds it** to 10% of available a month rather than everything at once; it does not
remove it. ∎ *As the invariant: winning a bid costs nothing and freezes a treasury, and nothing in that path
requires real work — **D-26 / I-10** in a different costume.*
**Candidate shapes, none chosen:** (1) a stake posted with the bid, forfeited on default; (2) only established
members may bid — tenure or completed tasks, mirroring `archive/eras/monero/Social_layer_Aggora_Requirements.md` §4.2;
(3) a cap on how many tasks one worker may hold open; (4) the city chooses among bids rather than lowest-wins.
⚔️ **It has to be a rule, not a person.** **The founder's. Owner: the social layer's design.**

## ⚠️ Blocks a component

### Q-C26 — Where does AGC's first money come from? ✅ **CLOSED by D-10: the block reward, like Monero**
**Mechanism 1 is now AGC's only source of new money** (D-8/K-4 removed the block reward, which in the
Monero plan created ~17.8B AGC by year 15). Minted at payout, capped at **229.84M AGC/yr** (`CITY_ACCRUAL_CEILING`, `mechanisms.md` §2; D-809, landed with Story 1.24; 289.1M under D-806, 307.9M under D-9), with **no
genesis supply** and no premine (fair launch). So **no AGC exists until a city completes its first
payout tranche**, ~~which needs judges (Q-C10)~~ **which needs a signed award from the city's key (D-45)**, and that first payout has no AGC to pay its own fee.
**Options:** (A) accept it: all money enters through civic work, and the payout's fee is taken from the
payout; (B) a genesis distribution (a premine breaks fair launch; an airdrop needs identity, which I-2
forbids); (C) a block reward (reopens K-4, competing with the city mint). **The founder's call.**

### ~~Q-C24 — How do recipients find their notes?~~ ✅ CLOSED 2026-09-22 by D-17 (founder)
**Decided:** Zcash-style encryption (no memo) on **Grumpkin**, a **1-byte view tag** for
detection, a **32-byte tag field reserved** with byte 0 as the view tag, and the circuit **binds a hash
of the ciphertext** rather than proving the encryption. **Griefing accepted; there is no theft vector.**
**Measured 2026-09-27 (Story 1.6, D-32): 120 B of encryption an output (152 with its commitment); the ciphertext is bound by Story 2.4's per-output Poseidon2 digest, to which D-32 hands `CT_LEN` = 88 (`epk` ‖ ciphertext); the scan cost does not reproduce D-17's derived figure, see Q-C28.**
Research and Heiko's paper review: [`note-encryption.md`](../note-encryption.md). *The question, as it stood:*
The test chain's wallets knew every secret. **A real recipient needs an encrypted note it can
detect and open**, and nobody else can. That is a key exchange on a second curve, a ciphertext on
every output (bandwidth, §9), and a scanning cost for every wallet. **A cryptographic component
of its own; Heiko reviews it.** Blocks P1 (the circuit binds the ciphertext) and P3 (the wallet).

### Q-C28 — What removes the wallet's scan cost at 1B wallets? (new, Story 1.6, D-32)
**`P5` (D-65)** — T1 — any fix to the wallet scan cost reaches the note/output format, which genesis freezes.
**Measured, not derived** `[MEASURED]` (`bench/note_encryption/`, one thread, one x86-64 laptop, no phone): a wallet that scans every block pays one Grumpkin ECDH per output (**126.7 µs best, 185.0 µs sustained**; 89% of the work)
and must fetch every output's 32-byte key. **The view tag saves ~1% of the CPU** (it is a hash of the ECDH secret) **and 2.6× of the download** (33 B an output instead of 88). **At 1B wallets: 2.3–3.4 core-hours and 2.2 GB a day with the tag**
(2.3–3.5 h and 5.9 GB without); D-17 had derived ~2 minutes and ~96 MB. **D-17's format is not the problem and all of it stands.** Every figure below is `[DERIVED]` by `bench/note_encryption/throughput.py` from those µs,
with 2 outputs a transaction and 720 blocks a day; the arithmetic is shown.

📐 **Dated note, 2026-11-28 (Story 22.6, D-836) `[CANDIDATE]`:** *"2.6× of the download"*, and every download figure of this question that counts 33 B an
output, no longer holds. Since Story 16.9 the wallet fetches every ciphertext of every scanned block that has one,
whatever the tags say, so the tag saves it no download; the measured wire figures are in `design.md` §9, "What a wallet
asks a node". The text stays as the record of what was asked; its CPU figures are not touched by this note.

**(a) The D-26 / I-10 test: the worst a single party can impose on EVERY wallet with no real usage.** `[DERIVED]`
- **At D-25's ceiling:** 2²⁹ B ÷ 8,392 B a transaction = 63,974 transactions = **127,948 outputs a block**; × 126.7–185.0 µs = 16.2–23.7 CPU s a block; × 720 blocks (D-25's 120 s) = **3.2–4.7 core-hours a day per wallet, and
  3.1 GB a day** (127,948 × 33 B × 720, + the ciphertexts of the ~1/256 that pass the tag), **whatever the adoption**. The fee for filling a block is paid to the miner (D-25 item 1), and a miner that fills its own blocks recovers it.
- **But 2²⁹ B is the ceiling, not the working width** (D-25 item 2, D-30). The width follows the median, so **a party with under half the hashrate cannot move it at all.** Against any minority spammer a wallet's cost is bounded by the
  current width, which starts at D-30's 300,000 B floor: 35 transactions = 70 outputs a block = **at most 0.2 core-minutes a day.** A **majority** miner can widen it: D-30 item 2 gives at most 6 MB blocks on day 1
  (1,428 outputs a block: 2–3 core-minutes a day per wallet) and 85 MB after a year (20,256 outputs: 31–45 core-minutes a day), and item 4 says a sustained majority reaches the ceiling in ~2 years (3.2–4.7 core-hours a day).
- **Does that pass I-10 as written?** I-10 and D-26 are written about the cost of running a **node**; a wallet's scan cost is not a node cost, so the invariant is not literally engaged. Applying D-26's test to wallets in its own terms
  ("who can make every wallet more expensive, and must they be real usage?"): **it passes against every minority and fails "slowly, and visibly" against a sustained majority miner**, which is the standing D-30 item 4 already records for node cost.
  Whether wallet scan cost belongs under I-10 at all, and whether that standing is acceptable, **is the founder's call.**

**(b) Catching up.** An offline wallet, or one restored from seed, pays every block it missed. One year of blocks at 100M wallets: 9,260 outputs × 720 × 365 = 2.43 billion outputs = **86–125 core-hours** (3.6–5.2 core-days) and **81 GB** (× 33 B, + the ~1/256 ciphertexts; 214 GB without the tag);
at 1B: 24.3 billion outputs = 856–1,250 core-hours and 808 GB. **"Ordinary through ~100M" holds for a wallet that never falls behind.**

**(c) "Ordinary" is a desktop and node statement.** 222 MB a day at 100M wallets is ~6.6 GB a month of mobile data; **no phone was measured** (Q-C6's twin), and a phone throttles.

**Options, none decided:**
1. **Accept it** for a desktop, always-online wallet through ~100M; tag lookup can still be added later in the reserved 31 bytes.
2. **Specify tag lookup** (`note-encryption.md` Option C, the hybrid) so the field has a defined use. `[DERIVED]` A node that serves it learns which tags a wallet asks for.
3. **A cheaper key exchange.** A control, X25519, does the ECDH 2.7× faster (47.5 µs against 128.7 for decode + ECDH). ⚠️ **That compares hand-optimised, constant-time `curve25519-dalek` with generic, variable-time `ark-ec`, so implementation quality is part of the ratio.**
   D-17's reason for Grumpkin, native in-circuit arithmetic, would not apply to an exchange the circuit never touches, and `[DERIVED]` consensus never parses the key. Whether the curve is therefore a wallet convention rather than a genesis constant is `[CANDIDATE]`: ✅ Heiko confirmed no in-circuit use of the exchange is intended (D-33 item 7), and the curve is still part of every address, so changing it is a coordinated migration of every wallet. **This reopens D-17, which is the founder's; until the founder does, Grumpkin stands.**
4. **Tuning.** ark-ff assembly ran at 0.75–0.81× the time in paired runs. **Unmeasured cheap levers `[CANDIDATE]`:** an **uncompressed `epk`** (removes the ~14 µs square root, 11% of a scan, for +32 B an output) and **batch inversion**
   of the ~5 µs affine normalisation (the `zcash_note_encryption` `BatchDomain` hook); GLV and lock-step ladders. ⚠️ **The uncompressed `epk` is not tuning: it is a wire-format change** `[DERIVED]` (an output record 152 → 184 B,
   Story 2.4's `CT_LEN` 88 → 120, and every figure built on 152 B moves), so it had to be decided before Story 1.12's freeze. ✅ **Decided by D-33 item 7: rejected; `CT_LEN` is 88.** It costs every node 64 B a transaction and doubles the scanning download to save ~11% of scan CPU, and a compressed key is on the curve by construction. **D-33 item 8** lets Story 2.6's endpoint *serve* `epk` uncompressed as an option (the wallet checks the served `y` against the `x` on chain), so a wallet can buy the CPU back with bytes without the chain paying. Batch inversion and the rest are wallet-side and change no byte.
5. ⛔ **Not an option: giving a scanning server the `ivk`.** It reveals every payment the wallet receives to that server, and Story 1.6's `Never` forbids a scheme that makes the recipient trust a server to find payments.

**Story 3.2 measured the wallet (2026-10-09, `wallet/benches/scan_cost.rs`), and Q-C28 stays OPEN.** Same i5-1135G7, one thread, a 2,000-output block, 7-9 paired reps, **but the machine was loaded (load average 6-9, another project's test suite running), so
the absolute figures are NOT comparable with Story 1.6's 128.7 / 185 us**: pass 1 with a per-output normalisation (Story 1.6's path) 237-319 us an output (min), batched normalisation 256-366 us (no gain, within noise), a served uncompressed `y` 228-308 us (timed on the batched path, so about 11-16% below the batched compressed
path it replaces, in line with the ~11% the square root's share suggests; loaded-machine figures, not a measurement), the whole scan (both passes, Poseidon2 commitments, store write) 264-357 us. **Rerun on a quiet machine before any number is recorded as a measurement.** What the code settles: the tag-first two-pass scan is built and tested (it cannot skip the ECDH, as D-32 said);
the D-33 item 8 `y` check is built and refuses an off-curve `y` and `-y`; batch inversion is wallet-side and changes no byte but did not help here. Whether I-10 extends to wallets is still the founder's. No D-number is assigned.

**Not shown to block genesis by itself,** but the block-width parameters that bound (a) (D-25, D-30, D-31) freeze at genesis. ✅ Heiko: no in-circuit use of the exchange is intended (D-33 item 7). Heiko still to review the concrete choices the
measurement needed. **The founder's call.** ⚠️ Story 2.6's "serve byte 0 of each tag field" endpoint needs the 32-byte key too. **Owner: Story 3.2** (assigned 2026-09-27; it confirms the scan cost, and D-33 item 8's wallet check is its work). **D-35 item 3 adds Jean's JR-10 here:** whether I-10 should cover wallets too (under D-34 the width, and every wallet's scan cost with it, can move from day 1).

### Q-C25 — Fork Tari's base layer, or write the node? (new; the founder leans Tari)
**`P1` (D-65)** — no trigger — ANSWERED IN FACT: spiked GO 2026-09-18 and `node/` IS the Tari fork (Stories 2.1-2.3 landed). Bookkeeping: close it.
✅ **Spiked 2026-09-18: GO, fork Tari** — [`spike-tari.md`](../research/spike-tari.md). Merge-mining ran end to end
locally; in-process verification measured at 453–485 proofs/s on a laptop.
**Recommendation: a one-week P0 spike before deciding.** Tari gives Rust P2P, storage and Monero
merge-mining. **Costs to price:** removing its 50% SHA3 mining from consensus, and replacing
Mimblewimble transactions with notes, nullifiers and Noir verification. `design.md` §2.4.

### ~~Q-C3 — Block timing under merge-mining (was Q7, reshaped)~~ ✅ CLOSED 2026-09-24 by D-21 (Amelia, Story 1.8; measured)
**Answer: no, merge-mining does not force AGC's blocks onto Monero's timing, and the 120 s / 21,600-block epoch (R-25) survives it.**
AGC's difficulty retargets from AGC's own headers alone (reproduced exactly on 290 of 290 recorded blocks), and AGC's pace was the same with Monero at 6 s a
block and at 530 s a block. An epoch runs ~732 h, +1.7% over 21,600 × 120 s (Tari's estimator, not Monero); genesis `min_difficulty` must sit far below the launch equilibrium.
[`spike-block-timing.md`](../research/spike-block-timing.md). *The question, as it stood:* Does merge-mining with Monero force AGC's blocks onto Monero's timing? And does the 120 s /
21,600-block epoch (R-25) survive it?

### ~~Q-C5 — Can the proof get smaller without a trusted setup? (new, Jean's K-3)~~ ✅ CLOSED 2026-09-24 by D-22 (measured)
**Answer: yes, by 45%, with nothing new to trust.** UltraHonk with the **Keccak transcript** makes an **8,000 B** proof,
against 14,656 B with Poseidon2. It is the same proof system and the same universal setup, and it verifies ~2× faster. A transaction
is ~8.4 KB, **a ~0.35 KB miss against D-18's ≤ 8 KB**. Compressed curve points close it (Story 1.19), and ✅ **D-33 adopted them with the pairing object not sent: 6,920 B a transaction on `circuits/payment` `[MEASURED]`**, 1,080 B under an 8,000 B budget.
UltraPlonk reaches 2,144 B but Barretenberg has removed it. Aggregation (~29,400 cores at 350 tx/s) and folding (the folder
sees witnesses) are ruled out. [`spike-proof-size.md`](../research/spike-proof-size.md). *The question, as it stood:* the ~15 KB
transaction is almost all proof, and bytes are the only thing that limits throughput. Can the proof shrink without a
per-circuit setup?

### Q-C6 — How long does proving take on a phone? (new)
**`P5` (D-65)** — T5 — a measurement only the founder can make; the project has no phone.
0.33 s on a laptop. **Never measured on a phone.** It decides whether "users prove" holds
for the users AGC is for.

### ~~Q-C7 — City per spend, or once per wallet?~~ ✅ CLOSED 2026-10-04 by D-49 (founder)
**Answer: a wallet-level default, overridable per spend** — the recommendation, taken as it stood.
A fixed city per wallet is simpler but forces a second wallet on anyone who wants to support more
than one city; a per-spend-only choice makes every spend a decision. **The default carries the
common case and the override carries the rest.** ⚠️ **It is a privacy decision, not a UI
preference:** the city is public on every spend, so an observer can link spends that share one —
§7's linkability hint cuts both ways, and **the wallet must say so when the default is used**
(Story 3.0). Story **1.13** is retired unbuilt; Story **3.5** implements it. *The question, as it
stood:* **Recommendation: a wallet-level default, overridable per spend.**

### ~~Q-C9 — Can the deposit rate ever change, and how?~~ ✅ CLOSED 2026-10-22 by D-208 (founder)
**Answer: only by the Foundation's decision at a 25-year term boundary, applied from that boundary forward, within a total ceiling, never retroactively; with no decision the genesis zone schedule applies.** `mechanisms.md` §3. *The question, as it stood:* only with each city's accrued-to-date frozen at the fork, otherwise every city's history is silently recomputed.

### ~~Q-C37 — How long before a term boundary must a Foundation decision be recorded?~~ ✅ CLOSED 2026-10-22 by D-211 (founder)
**Answer: 12 epochs (one year), `DECISION_NOTICE_EPOCHS`; nothing is final until the cutoff, so the Foundation may replace a sealed decision until then and the last seal before it wins.** `mechanisms.md` §3 item 9.

### ~~Q-C38 — Mechanism 4's permutation when the roster grows or shrinks~~ ✅ CLOSED 2026-10-22 by D-211 (founder)
**Answer: seats are fixed at genesis. A removed city keeps its seat and its share is abandoned; an added city has no seat and no spill (accepted cost).** `mechanisms.md` §3 item 10.

### ~~Q-C11 — Encumber at approval?~~ ✅ CLOSED 2026-10-04 by D-45 (founder)
**Answer: encumber — at *claim*, not at approval, as a monotonic pair of counters.**
`encumbered_total[city]` rises by the award's total when the worker claims it, `disencumbered_total[city]`
rises on each release and on expiry of the remainder, and `available(city)` subtracts the difference
([`design.md`](../design.md) §5.2). An award nobody picks up therefore sterilises nothing. ⚠️ **The trade,
recorded:** it protects the worker only once they have synced, where encumber-at-approval protected them
whether they acted or not. ⛔ **Never one counter that decrements** — that is §5.2's underflow class.
🔴 **It opens Q-C33.** *The question, as it stood:* **Recommendation: encumber, and let `expiry` release
the encumbrance.** Otherwise a city can default on work already done.

### ~~Q-C12 — Downward progress, or cancellation mid-flight?~~ ✅ ANSWERED 2026-10-04 by D-46
⚠️ **D-45's WIPF broke the old answer.** *"Handle it off-chain"* was right until an award's money began to be
**encumbered on chain** — an off-chain decision cannot free on-chain money. ✅ **Replacement: the city's key signs
a cancellation and the chain releases that award's encumbrance.** ⛔ **The ratchet stands** — `progress` never walks
back — and ⛔ **there is still no clawback** of money already paid. *The question, as it stood:*
**Recommendation: keep the ratchet, and handle it off-chain.**

### ~~Q-C13 — Is the CODE a bearer instrument, or bound to a named recipient? (was Q19)~~ ✅ ANSWERED — D-132 (founder, 2026-10-19)
✅ **Bearer until claimed, then bound, and the claim is signed (option B).** The award commits to `K₁`, the public key of `k₁`; the first sync carries `K₁`, the payee and a signature by `k₁` over them, never `k₁`, so a relay or miner cannot front-run it and swap the payee (DW-157). The source that generated `k₁` (the social layer, under the city's own key) is the trust root by design (G5). Normative text: `mechanisms.md` §5 items 1, 1a (v1.3). Built by Story 9.7. The award format stays `[CANDIDATE]` until Story 1.12. The entry below is kept as the dated record.

**`P5` (D-65)** — T1 + T3 — bearer vs named recipient is the award format genesis freezes, and D-45 deleted `recipient`.
⚠️ **Leaning bearer** `[D-44 item 7, 2026-10-04 — a lean, not a decision]`. The founder's claim path has the
worker put the key *"in a wallet of his choosing"*, which is a bearer instrument. The trade: a bearer
code is stealable and transferable, but a named recipient needs the platform to hold a destination key
at award time, which **I-3 / N-1** forbid. **The founder's, when he takes it.**
A values question: privacy against irrecoverable loss. **No recommendation. The founder's call,
with Jean pricing the linkability.**
⏱️ **When (D-124, 2026-10-18):** before Story 2.20 is prepped, in a party-mode sitting the founder supervises. Story 2.18 builds the format as `[CANDIDATE]` without waiting for it.

### ~~Q-C14 — Judges: a standing panel, or drawn per case?~~ ⛔ DOES NOT ARISE — D-45 (founder, 2026-10-04)
**There are no judges**, so there is no panel to seat and no draw to make. ⭐ **G14's
grinding-resistant entropy is therefore not needed for this purpose** — a draw was its only consumer
here. *The question, as it stood:*
A draw needs randomness. **If the draw happens on-chain, G14 (grinding-resistant entropy)
returns in full, and it is still the hardest open G7 item.** Block hashes are grindable by
miners under merge-mined PoW, just as Aleo's block seed was; the change of base does not help.

### ~~Q-C15 — Per-payout `outflow` against I-7~~ ✅ **CLOSED 2026-10-05 by D-54 (Jean).** ⛔ **I-7 is AMENDED, not satisfied:** the outflow counter **cannot** be gated (`archive/eras/monero/city-treasury.md` §4.2.1 says so in its own words, and §4.4 — which I-7 was lifted from — contradicts it), its only compliant mode no longer exists (D-8/K-2 publish per spend), and gating it would disable the only alarm on a stolen city key (T.5). The requirement moved to the **output** side: payee as a commitment, a fresh one-time output per tranche, indistinguishable from an ordinary payment output. **Amended text: `docs/design.md` §10.** *Original question below, as the dated record:*
Each release advances a public counter by exactly that payout. **I-7 forbids that as
written.** The Aleo design accepted public awards as a civic-treasury property without
checking it against I-7. **Recommendation: take it to Jean before the payout circuit is
specified.**

### Q-C21 — Mint at payout, not at accrual? (was Q15) · ✅ **DECIDED by D-13: mint at payout**
**`P1` (D-65)** — no trigger — already DECIDED by D-13 in its own heading. Bookkeeping: close it.
**Recommendation: mint at payout.** Supply grows only when a city delivers value.
`design.md` §5.5.

### ~~Q-C22 — The judges sign, not aggora.org~~ ⛔ DOES NOT ARISE — D-45 (founder, 2026-10-04)
**There are no judges.** ⚠️ **Its warning survives in a new form and is load-bearing:** *whoever signs
can pay itself from that treasury.* That is why D-45 sets **one distinct key per city** (28,414, D-808; not one shared key), hardware
custody, and a **10% monthly cap no signature can lift**. *The question, as it stood:*
**Recommendation: the CODE carries `m` signatures from `m` distinct judge keys, and consensus
verifies them.** This is G5, resolved 2026-08-10; the recommendation restates it so it is not
simplified away.

### ~~Q-C33 — The encumbrance is a second public quantity advancing on a single event~~ ✅ **CLOSED 2026-10-05 by D-54 (Jean), together with Q-C15 as this file required.** The encumbrance **stays** (Q-C11 is the failure it prevents). ⚠️ Heiko's sharpening: under D-45 the amount is **not recovered by differencing at all — `Award{total, schedule}` and `Progress{bps}` are plaintext consensus state**, so both questions were about the shadow of a number already in the clear. The claim-time timing signal is accepted under one condition handed to the social layer: **publish an award no later than it releases `k₁`.** 🔴 **The leak that actually mattered was neither of these:** the payee binding (I-4, corrected in `design.md` §10). *Original question below, as the dated record:*
🔴 **I-7 forbids any published quantity advancing on a single payout**, and `outflow` already breaks it
per release (Q-C15, unresolved). **D-44's encumbrance is a second breach and earlier:** `encumbered_total[city]`
advances by the award's **full total at claim**, so it publishes the award's size **before any work is done**
and adds a timing signal the release path does not have. An observer watching one city's counters sees an award
appear, then its stages pay out.
**This is not a reason to drop the encumbrance** — a city that can default on finished work is the failure Q-C11
exists to prevent — but the leak must be sized, not assumed.
**Recommendation: take it to Jean together with Q-C15, before the payout circuit is specified.** They are one
question about the same counters, and answering them separately risks a fix to one that worsens the other.
**Owner: Jean. Blocks the payout circuit's specification, not genesis.**

## ⬜ Can wait

### ~~Q-C27 — Do the large derived `Resources/*.csv` files belong in git, or only their hashes?~~ ✅ CLOSED by D-807 (founder, 2026-11-13)
✅ **Neither: they left the repository.** `Resources/` keeps only the lean genesis roster, its sha256 and the key tables; every derived CSV, the GeoNames snapshots and the 2026-11 roster's provenance moved to the social layer's folder outside the repository (`Resources/README.md`), and none goes to GitHub. The text below is the question as raised.
**`P2` (D-65)** — ⚠️ NO TRIGGER FIRES, so this is the ROOM'S, not the founder's. Considered and rejected T1: the frozen roster and its hash stay in git either way (Story 1.17 validates it like `k_table.bin`); only the bulky DERIVED inputs are in question, and they are not consensus data.
**Raised, not answered — the roster freeze does not depend on it.** The genesis inputs
(`cities15000.txt`, `countryInfo.txt`, `build_roster.py`, `city-zone-roster.csv` +
`.sha256`) are settled and committed (D-19). Separately, `Resources/` also holds several
large *derived* analysis CSVs — `country-totals.csv`, `country-totals-with-wb-urban.csv`,
`country-allocation-pop-area-w040-w080.csv`, `geonames-vs-worldbank-population-by-zone.csv`,
`top50-countries-agc-per-year.csv`, `wb_urban_population_*.csv` — none of which any genesis
artifact is rebuilt from. They are committed in full today (`Resources/README.md`). **Ask
First, for the founder:** keep committing them in full, keep only their sha256 and regenerate on
demand, or drop the ones no longer referenced by a live decision.

### Q-C16 — Is Mechanism 2 meant to be unequal? (was Q5)
**`P5` (D-65)** — T3 — whether Mechanism 2 is meant to be unequal is design intent, not a verdict.
**Recommendation: yes, and say so.** The equal-mint promise lives in Mechanism 1. Mechanism 2
follows holders' choices.

### Q-C17 — Do the element names survive? (was Q6)
**`P5` (D-65)** — T6 — naming is taste and public voice.
**Recommendation: retire them for Phase 1** and name mechanisms by what they do.

### Q-C18 — A treasury can accumulate without limit (was Q8) · ⭐ **partly answered by D-208 (2026-10-22): a city idle for a whole term MAY be removed by a Foundation decision, abandoning its unminted entitlement**
**`P1` (D-65)** — no trigger — the cost is ALREADY ACCEPTED on the record (D-45 makes non-decay structural; AGENTS.md states unbounded accumulation as the accepted cost). Bookkeeping: close it.
**Recommendation: accept it for Phase 1**, and write down the size at which it would stop
being acceptable.
⚠️ **Sharpened 2026-10-04 (founder): city funds never decay, at any rate, ever** — it is structural
(a city holds no notes; coins are minted at payout, D-13), so unbounded accumulation is **the
accepted cost of that invariant, not an oversight**. `design.md` §5.2. ⛔ A drain on idle
treasuries (the archived **Air**) is not an available answer here.

### ~~Q-C19 — Does aggora.org's control over who becomes a judge break I-8?~~ ⛔ RESHAPED — D-45 (2026-10-04)
**No judges to appoint.** 🔴 **But the underlying concern is now sharper, not gone:** aggora.org *holds*
the signing key, so it does not need to appoint anyone. **I-8 survives because the key cannot move money
by itself** — consensus pays, the treasury is keyless (I-6), and the monthly cap bounds any signer. ⬜ The
live form of this question is **who may change a city's key entry after the MVP**
([`Proposed_ultimate_solution.md`](payout-design-statement.md) B.5). *The question, as it stood:*
**Recommendation: state plainly that Phase 1 accepts a bounded privileged party.** It cannot
move money, but it gates who can.

### ~~Q-C35 — Mechanism 4: does "equal" mean equal AMOUNT, or equal TIMING?~~ ✅ **CLOSED 2026-10-08 by D-74 (founder): 300 cities a month, cutting the longest wait from 28.4 years to 9.47** (on the 34,100-city roster; 7.93 on D-806's 28,536; 7.89 on D-808's 28,414)
**`P5` (D-65)** — T3: fairness across cities is design intent, not a verdict. ✅ **ANSWERED: The founder took the knob.**
⛔ **The spill is now 300 cities a month** (`floor(owed / 300)`, remainder retained), walked **CIRCULARLY** as
`(epoch × 300 + i) mod 28,414` (D-808's roster; it was 34,100, then D-806's 28,536), because ⛔ **28,414 is NOT divisible by 300** and a non-circular walk would end a lap
with a short group of 214 cities each paid MORE, breaking the equal split. Every city once per **94.71-epoch (7.89-year)
lap**; the walk returns to position 0 after **14,207 epochs = 150 laps** (`gcd(28,414, 300) = 2`). ⚠️ **The ordering
advantage is reduced 3×, not eliminated**, and that residual is accepted on the record.
*In the question as asked (34,100 cities, 100 a month):* ⛔ **The Foundation's frozen permutation pays a city at position 1 in month 1, and a city at position 34,100 in month
341 — twenty-eight years later.** ⛔ **And city treasuries never decay (D-45), so the early city holds usable funds for
28 extra years.** *(The question as asked: 34,100 cities at 100 a month. Under the answer, 300 a month over D-808's 28,414
cities, the last position is paid in month 95, 7.89 years after the first.)* ✅ **R-24 (*"equal division, never ranking"*) holds on AMOUNT within an epoch** — equal sums per group (cumulative totals differ by position, D-205 / E-4), an order derived
from a hash nobody chose, every city exactly once per cycle. ⚠️ **It is the TIMING that is unequal, and the advantage
is real.** Ege declined to resolve it: *"whether 'equal' means equal amount or equal timing is design intent."*
**Options if the founder wants it flatter:** raise the **100** — the knob is the **count**, never the method (D-66 §5); or
accept it, since every city's turn is certain and its arrival date is public from genesis. ⛔ **Frozen at genesis
either way.**

⛔ **EVERY per-city figure must state its YEAR, because the Foundation's balance ramps for ~17 years** (D-73, after
the founder caught an unqualified number):

| cities/month | full cycle (28,414 cities, D-808; on D-806's 28,536: 23.8 / 11.9 / 7.9 / 4.0 yr; on 34,100: 28.4 / 14.2 / 9.5 / 4.7 yr) | **month 1** | year-1 avg | **steady state** |
|---|---|---|---|---|
| **100** | 23.7 yr | **150.0** | 145.9 | **2,569.5** |
| 200 | 11.8 yr | 75.0 | 73.0 | 1,284.7 |
| **300** | **7.9 yr** | **50.0** | 48.6 | **856.5** |
| 600 | 3.9 yr | 25.0 | 24.3 | 428.2 |

⭐ **The count trades AMOUNT against FREQUENCY and does nothing about the ramp.** ⚠️ **At launch the amount is small at
every count** — 150 AGC at 100 cities, 50 at 300 — because the balance is still 3M, not 51.4M. **300 cities does not
reach 150 AGC each until year 3–4** (a 9,000,000 AGC balance). ⛔ **So choosing the count on launch-era numbers is
choosing on the least representative data the mechanism will ever produce.**

### Q-C32 — Per-city social-layer pointers: does a city get its own trust anchor? (new, 2026-10-04; revives `[G20]`)
**`P5` (D-65)** — T3 — a per-city trust anchor changes the payout trust model (D-45).
⬜ **Post-launch by prior decision, recorded now because the founder stated the intent.** At launch there is **one**
pointer and every city uses it. The founder's plan: a city whose social layer is shut down by its government asks to be
re-pointed at another (a site, a Telegram channel), the change is one entry in a per-city list, and the list is
held by the founder for the MVP and by a spread group later.
**Prior art, and it is not a fresh question:** `archive/eras/monero/architecture.md` §9.2 `[G20]`, deferred *"not for launch"*
with three unsolved problems — (1) *"the people of the city decide"* is unverifiable by construction, since the chain
never checks residence (I-2); (2) *"verified by a third party"* names a trust role that does not exist, and it cannot
be the platform, or a captured platform vetoes every city's escape; (3) 🔴 it multiplies the attestation surface by
28,414, and the guard is farmable — §10.3's dilution analysis shows an attacker can adopt a real but low-activity
city, which under per-city anchors buys **the power to issue attestations for it**, not merely a diluted share.
⛔ **The pointer is never a domain name.** §9.2 decided it is `{key, transports}`: the key is the trust anchor, the
transports are untrusted discovery hints tried in any order. Losing a transport to a seizure then costs nothing and
needs no governance round-trip, which is strictly better than editing a URL per takedown.
✅ **D-44 keeps this safe to hold unilaterally:** because the chain never contacts the social layer and judges sign,
re-pointing governs only where a wallet *fetches* a statement, never who may *author* one. **I-8 holds; the list-holder
cannot move money.**
**Recommendation: the global pointer stays the default and a city opts out of it, never 28,414 mandatory instances;
migration slow and visible; fallback always available.** **The founder's, post-launch.**

## ✅ Closed by the move to AGC's own chain

- **Q3, Aleo's permanent upgrade constructor:** gone. Consensus rules change only by hard
  fork, and no program owner exists.
- **Q9, `signature::verify` in `finalize`:** moot. Signature checks are native consensus code.
  *(It was answered yes on Aleo anyway, on a running chain.)*

## ~~Q-C36~~ · `P5` · ✅ **RESOLVED 2026-10-09 by D-86 — THE FOUNDER, in the room: the proof bytes ARE bound, and it costs the transaction NOTHING** — *was: does the AGC header gain a `proof_root`, so a proof-variant is a different block?*

> ⭐ **The ruling:** `body_root_for_network` chains each payment's **existing** `transaction_id_for_network` (`validation/payment/wire.rs:276`), which has covered the compressed proof bytes since Story 2.4. ⛔ **No new header field** — the header keeps its eight. A proof-variant becomes a different block and needs fresh proof of work. **DW-112's attack dies.** Work assigned to **Story 2.6d** (`+3` points), with two blocking checks first. **Q-C36 is CLOSED; nothing below is live.**
>
> ⭐ **Why it resolved in one exchange after three sittings:** The founder asked which shape kept the transaction **fast** and **small**. ⭐ **Neither did either harm** — the proof bytes are already on the wire, so the hash is computed by the node and never transmitted (6,920 B and 5.9 ms both unchanged), and `proof_root`'s 32 bytes are per **block header**, not per transaction. ⛔ **And the attack this closes IS a speed attack:** ~46,295 proof verifications per proof of work, unlimited — **~4.5 minutes of CPU, repeatable forever, for the price of one.** ⭐ Leaving it open was the slow option. It is also **less hashing than today** (32 B chained per payment, not 392 B) and cuts Story 6.4's pruning retention by **92%**.
>
> ⛔ **TWO FIGURES IN THE PARAGRAPH ABOVE ARE FALSE AND WERE CORRECTED THE NEXT DAY BY D-87 §5 — marker added 2026-10-10,
> and the ruling's own words are left exactly as they were ruled (a dated record):**
> 1. ⛔ **"less hashing than today" holds only for the OUTER hash.** Each `transaction_id` hashes the whole ~6,920 B
>    encoding, so **total** hashing rises **~17×** — [MEASURED] ~0.6 s against ~0.04 s for a full 46,296-payment block,
>    which is **~0.2% of the ~270 core-seconds of verification it protects.** ⭐ **The ruling is unaffected:** what decided
>    it was transaction size and verification time, and ⭐ **neither moved** (6,920 B and 5.9 ms both unchanged).
> 2. ⛔ **"cuts Story 6.4's pruning retention by 92%" IS BACKWARDS.** Story 2.7 retains the statement bytes **anyway**, for
>    the city counters — a pruned node still has to credit `(city, owed, age)` — so pruning retains **392 B PLUS 32 B: an
>    ~8% INCREASE** per payment. ⭐ **What D-86 genuinely buys pruning is unchanged and still good: the ~6,528-byte PROOF
>    is still droppable, which is 94% of the payment.**
>
> ⭐ **For the live figures read `docs/design.md` §10 and `spec-6-4`'s change log, never this paragraph.**

> ⚠️ **What it does NOT do (D-86 §12):** it clears **no I-9 gate**. A Blake2b hash outside the circuit touches no witness, no constraint system and no vk; `vk/agc_payment.vk` is unchanged and still `[CANDIDATE]`. **Heiko recommends; he does not certify.**

<details><summary>⛔ The question as it stood before D-86 closed it — a dated record, never edited in place</summary>


**Raised:** 2026-10-09 by **D-82** (Heiko, Jean, Ege and Amelia in party mode). **Owner: THE FOUNDER.**
⛔ **GENESIS-BLOCKING IN PRACTICE: free now, a HARD FORK the day after genesis.**

**The question in one line:** ⛔ **add a `proof_root` to the AGC header so a proof-variant is a different block —
accepting that a re-proved proof changes the header — or accept DW-112's attack on the record, forever.**

**Why it cannot be decided in code** (D-82 §2, Heiko's impossibility result): with the proof bytes outside the header
hash (**H-7**), two blocks with the same header and different proofs are **indistinguishable by the header**. ⛔ **So
a bad-block list keyed on the header hash alone must either charge once — and refuse an honest variant a peer
tampered with — or charge per variant — and let one valid proof-of-work header be resubmitted indefinitely, each time
costing ~46,295 proof verifications.** ⭐ **There is no third option and no value of N that escapes the trade.**

**What `proof_root` buys:** a proof-variant becomes a **different header**, which needs **fresh proof of work**. ⛔ The
attacker's scarce input is scarce again, **and** the forgery is no longer the same header as the honest block — ⭐ **both
attacks die at once.** A **root**, not the raw bytes, so ✅ **Story 6.4's pruning survives: the bytes can still be
dropped and the root remains.**

**What it costs:** ⚠️ it breaks **D-41 item 2**'s *"a re-proved proof is the same statement (H-7)"* — a re-proved
proof would change the header. ⚠️ **And D-41 refused this option explicitly, as *"safe, overbuilt: it pins proof
randomness nobody can exploit."*** ⛔ **DW-112's attack IS the exploitation of proof randomness, so that premise is
false** — which is why the question is being re-asked rather than treated as settled.

### ⛔ AMENDED 2026-10-09 by D-85 — THE INTERIM IS WORTH LESS THAN D-82 SAID. ⭐ You are being TOLD this, not asked anything new.

⛔ **D-82 §2's description of what the interim leaves open was WRONG ON THE FACTS**, and the hand-run Opus review of
Story 2.6c found it within the hour. The room ruled a **mechanism it had not read** (D-85 §10 now forbids that).

⛔ **The residual D-82 named cannot happen.** It said an attacker "varies the STATEMENT at that index". He cannot:
`body_root_for_network` (`node/base_layer/core/src/blocks/agc_block/mod.rs:238-241`) hashes `to_statement_bytes()` of
**every** payment, and `apply_authenticated` checks that root (`agc_state/mod.rs:1642`) **two lines before** it consults
the hint (`:1644`). A statement variant is refused as `BodyRootMismatch` **before any proof is touched.**

⭐ **The residual that DOES exist, and which no marking named:** the hint remembers **ONE** index
(`bad_blocks.rs:109-114`). ⛔ **The attacker ROTATES which payment carries the bad proof** — restoring a valid,
**publicly relayed** proof at the hinted index and corrupting another — so **every alternation is a full pass, without
limit, for ONE proof of work.**

| | |
|---|---|
| ⭐ **what still holds** | ⛔ **"DW-112 cannot be closed in code", and the charge-once-vs-charge-per-variant impossibility above.** Both rest on **proof bytes outside the header hash (H-7)**, never on statements — F1 does not touch them |
| ⛔ **what changed** | ⛔ **the interim is a CACHE FOR A NON-ADAPTIVE ATTACKER, not a mitigation.** It defeats a naive replay of the identical block for one check. ⭐ **Against anyone who adapts it buys nothing** |

⚠️ **Why this matters to your decision and nothing else about the question changes:** yesterday this entry let you read
*"there is a partial interim"* and reasonably conclude the question could wait. ⛔ **That reading is no longer
available.**

> ⛔ **There is no interim against an adaptive attacker. The only thing standing between AGC and D-53 §8's attack
> today is that GENESIS HAS NOT HAPPENED.**

⭐ **The question itself is unchanged, and the room did not re-raise it or design the header format — both are yours.**

**Until the founder rules:** Story 2.6c ships the **partial** interim, ⛔ **MARKED LOUDLY** in `bad_blocks.rs`'s module doc,
DW-112's ledger entry and `docs/design.md` §10's I-10 row (D-64: mark, never park) — ⚠️ **and D-85 §5 requires all three
to name the ROTATION residual and this question by number (`Q-C36`), checked by a test rather than asserted in prose.**
**Trigger:** before the genesis ceremony (`implementation-plan.md` P5a) — ⛔ **and before Story 2.6d wires any of it
live.**

</details>
