# AGC Phase 1 — Normative Specification of the Four Mechanisms

| | |
|---|---|
| **Status** | ⚠️ **DRAFT — PRE-GENESIS.** Normative for the four mechanisms; ⛔ **not audited (I-9).** |
| **Version** | 1.24 · 2026-12-06 |
| **Supersedes** | nothing. ⛔ **Takes precedence over all other documents on the FOUR MECHANISMS ONLY** (see §1.3) |
| **Authority** | The founder (design owner). Decisions **D-1 … D-80**, amended by **D-128, D-129, D-130, D-132, D-134, D-135, D-206, D-207, D-208, D-209, D-211, D-212, D-213, D-214, D-215, D-806, D-807, D-808, D-809, D-812, D-814, D-843, D-844, D-846**; this document is established by **D-78**; see [`decision-record.md`](decisions/decision-record.md) |
| **Audience** | implementers, reviewers, and the external auditors required by **I-9** |

---

## 1. Scope, precedence and conventions

### 1.1 Scope

This document specifies the **four mechanisms** that constitute AGC Phase 1, and **nothing else**. It does not
specify the chain, the transaction format, the proof system, fees, relay, the wallet, or throughput — those remain
in [`design.md`](design.md).

⚠️ One definition here reaches past the four mechanisms: the hybrid authority signature of §1.5 also covers the founder
checkpoint key.

### 1.2 Conventions

⛔ **Key words are to be interpreted as in RFC 2119.** **MUST** / **MUST NOT** state consensus rules: a
divergent implementation is a **fork**. **SHOULD** states a strong recommendation with a stated escape.
**MAY** states a genuine option.

- All quantities are **integers in base units**. **1 AGC = 10⁹ base units** (`COIN`).
- ⛔ **All arithmetic is integer-only and floors at every step.** Floating point MUST NOT appear on a consensus path.
  Decimal forms in this document are **exposition**.
- **Epoch** means `height / AGC_BLOCKS_PER_EPOCH` (§2: `EPOCH_BLOCKS` = 43 200 on mainnet; shorter on testnet and localnet). ⛔ **An epoch is a block count and MUST NOT depend on a clock.**
- **Year** means twelve epochs. ⛔ **There is no calendar anywhere in these mechanisms.**
- ⛔ **Chain binding (D-212).** Every message the chain verifies a signature over MUST begin with the 64-byte
  **chain prefix** `P(tag) = tag ‖ G ‖ 0x00…`, padded with zero bytes to exactly 64 bytes, where `tag` is the message's
  domain tag (ASCII, at most 32 bytes, no length prefix) and `G` is the 32-byte hash of **this network's AGC genesis
  block** (the chain's identity, `AgcChainState::genesis_hash`; ⛔ **not** the merge-mining aux-chain id). A signature
  made for one chain therefore verifies on no other: not another network, not a relaunch of the same network.
  ⛔ **A relaunch of a network MUST change that network's launch nonce** (the genesis input `launch.nonce`, one line of `genesis/MANIFEST.<network>.inputs`; the append-only registry `genesis/LAUNCHES`), so the relaunch has another `G`, another prefix and another first leaf (D-829 A7; Story 17.23).
  An address names its network by its version byte (wallet format, not consensus); a wallet MUST refuse an address of another network (D-829 A7; Story 17.22).
  ⛔ **`G` is never sent**: every node and signer knows it, so the binding adds **0 bytes** to any message on the wire
  and changes no fee. `P(tag)` is one full SHA-256 block, so an implementation SHOULD hash it once and reuse that
  state, which keeps every digest at no more compression rounds than without the binding. This binds §5's award,
  cancellation and first-sync signature, §6.6's Foundation payment, and every signed message added later (the term
  decision's seal, §3 item 9).

### 1.3 ⛔ Precedence, and the single-statement rule

⛔ **On the four mechanisms, this document WINS** over `design.md`, `economy.md`, every epic and story artifact, and
every decision-record entry it cites. **On anything else it is silent and `design.md` governs**, with one addition: on the
hybrid authority signature, §1.5 wins for every key it lists, the founder checkpoint key included (D-844).

⛔ **THE SINGLE-STATEMENT RULE, which is why this document exists:** every constant in §2 is stated **here and
nowhere else as a normative value**. Another document MAY quote a number for exposition, but ⛔ **MUST NOT be the
place it is defined**, and ⛔ **MUST cite this document when it quotes one.**
⚠️ **Rationale:** on 2026-10-08 a single change (100 → 300 cities) required edits in **15 documents**, and three
contradictions were introduced and then found by a verification pass (D-72, D-75). ⭐ **One definition site is the
only structural fix.**

### 1.4 ⛔ What is NOT settled

- ⛔ **I-9: nothing here is audited.** Noir and Barretenberg are pre-release. **A change of base clears no gate.**
- ⛔ **Nothing is frozen until the genesis block exists.** Every constant in §2 is frozen **at genesis** and
  ⛔ **MUST NOT change afterwards without a hard fork.**

### 1.5 ⛔ The hybrid authority signature (D-844) `[CANDIDATE]`

⚠️ **Carried for the CITY keys (Story 23.3), the FOUNDATION signer (Story 23.4) and the FOUNDER checkpoint key (Story 23.5).** The 28,414 genesis city keys are
64-byte hybrid keys, a city's award and cancellation carry the 7 920-byte hybrid signature (§5), a term decision's ADD key and a re-key's `new_key` are 64-byte
hybrid keys, the Foundation's signer set and the founder checkpoint key set hold 64-byte hybrid keys, and a Foundation payment (§6.6), a term seal (§3 item 9),
both halves of a re-key (§5 item 11) and a founder checkpoint ([`design.md`](design.md) §2.3) carry hybrid signatures; the node verifies all of them with
`HybridStrict` (Story 23.2). ⛔ **On MainNet and TestNet the SLH-DSA half of the Foundation's signer and of the founder checkpoint key is a placeholder for which
nobody holds a secret, so no Foundation signature, no founder checkpoint and no city re-key verifies there until Story 23.8.**

This subsection is the **definition site** of the scheme for every key it lists below, the founder checkpoint key included (as
§1.2's chain binding covers it); other documents quote it. The model of the rule is `reference/phase1-math` (`verify_hybrid`), with
known answers in §11 (T35, T36).

| symbol | value | what it is |
|---|---|---|
| `HYBRID_KEY_BYTES` | **64** | the public key: `ed25519_pk (32) ‖ slh_pk (32)`, `slh_pk` being `PK.seed ‖ PK.root` |
| `HYBRID_SIGNATURE_BYTES` | **7 920** | the signature: `ed25519_sig (64) ‖ slh_sig (7 856)` |

- **Parameter set:** SLH-DSA-SHA2-128s (FIPS 205), **pure** mode (never pre-hash), with the context string `AGC/v1/authority`
  (exactly 16 ASCII bytes, no terminator). The message FIPS 205's internal algorithms see is therefore
  `M' = 0x00 ‖ 0x10 ‖ ctx ‖ M` (FIPS 205, Algorithms 22 and 24).
- **Message `M`:** the item's 32-byte digest, exactly as that item defines it today. The chain prefix of §1.2 is already inside
  it and the scheme adds none. **Both halves sign the same `M`**; the Ed25519 half signs `M` as its message (pure Ed25519, no
  context).
- **Both halves MUST verify.** A signature that is not exactly 7 920 bytes, or a message that is not exactly 32 bytes, MUST be
  refused.
- **Order:** the Ed25519 half MUST be checked first, and the SLH-DSA half MUST NOT be computed if it fails.
  ⚠️ **What the order does not do:** neither half is bound to the other, so anyone who has seen a valid signature over `M` can
  join its Ed25519 half to any 7 856 bytes and make a verifier compute the SLH-DSA half, with no secret. The order spares that
  computation only against a signer who cannot produce or copy a valid Ed25519 half (D-844 item 1 says more than this). It is
  not a flood defence on its own; what an admission path checks before it is not specified here.
- **The two halves of a key MUST differ** (compared as 32-byte strings). A key whose halves are equal verifies nothing.
- **The Ed25519 half keeps its existing strict rules.** It is verified strictly (RFC 8032 as `verify_strict`: a canonical `s`, a
  canonical `R` that is not of small order, a key that is not of small order), and wherever the chain admits an authority key, that
  half MUST be the canonical encoding of a point of the prime-order subgroup. Every 32-byte string is a well-formed SLH-DSA public
  key, so the SLH-DSA half has no such admission check. Admission is the rule of whatever admits the key: the model's
  `verify_hybrid` does not check it.
- **Admission of a hybrid key (DW-1581, Story 23.3):** wherever the chain admits a city key (a genesis table row, a term decision's ADD key, a re-key's
  `new_key`) it MUST refuse a key whose Ed25519 half is not the canonical encoding of a prime-order point, whose two halves are equal, or whose **SLH-DSA half
  is all zero**. (An all-zero half is no real public key; it is the shape of a key nobody generated, and a table row of it would be a placeholder passing as a key.)
- **"Never re-used" applies to each half** (D-844, amending D-812 and D-814): where a rule forbids a key to be used again, each
  of its two halves is forbidden on its own, not only the 64-byte pair.
- **A second signature is not a second item** (D-844 item 7): two different valid signatures can exist over one message, so where
  anything keys on an item's wire bytes, a different valid signature on the same item MUST NOT apply it twice.
- **Signing:** a signer SHOULD use the **hedged** variant of FIPS 205 signing (fresh random `addrnd`, 16 bytes for this parameter set). The deterministic variant
  (no `addrnd`) is used for the published vector of §11 only. A verifier cannot tell the two apart and MUST accept either.

**Keys in scope:** the city keys, the Foundation signer, the founder checkpoint key, and therefore both of a city re-key's
signatures (the Foundation's and the founder's).
**Not in scope:** the per-award key `k1` / `K₁` (§5; DW-1562), which stays Ed25519, and every user key.

⛔ **What this does not claim (D-844).** It concerns the authority keys only. It does **not** make AGC quantum-safe: the payment
proof (PLONK on BN254) and the note key exchange (Grumpkin) still fall to a quantum computer.

---

## 2. ⛔ Parameters — THE definition site

| symbol | value | frozen at | source |
|---|---|---|---|
| `COIN` | **1 000 000 000** base units (9 decimals) | genesis | D-8 |
| `EPOCH_BLOCKS` | **43 200** blocks (≈1 month at 60 s; 21 600 at 120 s before Story 1.25, D-805): **mainnet's** epoch; a rule that must hold on every network reads `AGC_BLOCKS_PER_EPOCH` | genesis | R-25 |
| `AGC_BLOCKS_PER_EPOCH` | the epoch length **per network**: **43 200** mainnet (`== EPOCH_BLOCKS`, `phase1_math::BLOCKS_PER_EPOCH`, asserted by a test); **1 440** testnet (about a day at 60 s; Story 1.25: 21 600, 720 and 10 at 120 s); **10** localnet. One number per network, a function of the network and of nothing else (no height, no constants entry). ⛔ Not a Mechanism 2 change: `k(n)` is indexed by epoch **count**, so only the wall-clock length of an epoch differs | genesis | D-89 §2–§4, Story 8.7a |
| `AGC_FIRST_RELEASE_DEPTH` | how many blocks an award's first sync must be buried before its first release is accepted (§5 item 8a), **per network**: **1 440** mainnet (`== MAX_REWIND_DEPTH`, asserted by a test); **120** testnet (Story 1.25: 720 and 60 at 120 s); **3** localnet. A function of the network and of nothing else (`agc_first_release_depth`, no height, no constants entry) | genesis | D-204 P-2, D-205, Story 9.12 |
| `EPOCHS_PER_YEAR` | **12** | genesis | D-70 |
| `CITY_COUNT` | **28 414**: the genesis roster `Resources/city-zone-roster.csv` (every UN WUP 2025 city plus every GeoNames place over 15 000 not part of one, after D-808's country-by-country resolution of duplicates and conflicts; a city's position in the file, in ascending `city_uid` order, is its id and its `city_index` column; D-807 reduced the file to `city_index,city_uid,name,country_iso2,latitude,longitude,population,zone,agc_per_year`, and since D-809 `population` is the city's REGION population). It was 28 536 under D-806 and 34 100 under D-9 | genesis | **D-808**, D-806, D-807, D-16 |
| `DEMURRAGE_NUM` / `DEMURRAGE_DEN` | **995 / 1000** per epoch, flooring every step | genesis | D-6, D-7 |
| `ZONE_DEPOSIT[1..5]` | **60 000 · 40 000 · 20 000 · 8 000 · 4 000** AGC/yr: the ladder's amount for Z1 to Z5, before the country allotment (`ALLOCATION_*`, `COUNTRY_CAP`). ⛔ **A city's genesis rate is its OWN frozen amount**, the roster's `agc_per_year` (whole AGC, under the roster's sha256): the zone amount multiplied by its country's D-843 factor and rounded DOWN to a whole AGC. The chain reads the city's amount, never `ZONE_DEPOSIT[zone]` (D-809 item 7) | genesis | D-9, D-13, **D-809**, **D-843** |
| `ZONE_POPULATION_FLOOR[1..4]` | **3 000 000 · 1 000 000 · 300 000 · 100 000** people: the lowest REGION population of Z1 to Z4; Z5 is every city below the Z4 floor (a roster city always receives at least its Z5 amount). A city's region is its own area plus its 30 km band, every populated 1 km cell of the 2025 GHS-WUP grid given to the smallest city of its own country whose own area lies within 30 km. A population exactly on a floor is in the higher zone. Applied once, at genesis, to fill the roster's `zone`; the chain never reads a population | genesis | **D-809**, D-16 |
| `COUNTRY_CAP` | **9 %**: the MAXIMUM of Rule B's country ceiling (D-843). A country's ceiling is `9 % × min(1, ½ + ½ · L / P)` of the genesis schedule's yearly total, where `L` is the country's share of the world's land area and `P` its share of the world's population (both from `ALLOCATION_INPUTS`); it is 9 % where either is missing. A country whose adjusted amount (`ALLOCATION_*`) would exceed its ceiling is held at it, with `total = Σ uncapped amounts / (1 − Σ capped ceilings)`, repeated until no country is over; the excess is NOT minted, and every city's amount is then rounded DOWN to a whole AGC. Computed once over the roster at genesis and frozen into each `agc_per_year`; ⛔ the chain never recomputes it. On the genesis roster China (ceiling 6.40 %), India (5.08 %) and the United States (9.00 %) are held at theirs. It was a flat 9 % for every country under D-809 | genesis | **D-843**, D-809 |
| `ALLOCATION_INPUTS` | the World Bank snapshot `Resources/allocation-inputs-worldbank.csv` (sha256 `f2cc0b0db1fb6ea89bceabefab1acc97c7d2d897566c7ec8d3df00e6517e6a19`, carried by the genesis manifest's `artifact.allocation_inputs.sha256`): for every country `population` (`SP.POP.TOTL`), `land_km2` (`AG.LND.TOTL.K2`) and `gdp_usd` (`NY.GDP.MKTP.CD`, current US dollars), the most recent non-empty value of the database update of 2026-11-11, downloaded 2026-11-28; the row `1W` is the World aggregate of each. A country's shares `P`, `L`, `G` are its value over the `1W` value of the same column. A country with no value for a column has no share of it | genesis | **D-843** |
| `ALLOCATION_WEIGHTS` | land **1 / 3**, GDP **2 / 3**: a country's score is `(⅓ · L + ⅔ · G) / P`. Fractions, exact | genesis | **D-843** |
| `ALLOCATION_SCORE_MAX` | **2**: the score is limited to this before the multiplier is taken | genesis | **D-843** |
| `ALLOCATION_ADJUSTMENT` | **1 / 2**: the multiplier is `k = ½ + ½ · min(ALLOCATION_SCORE_MAX, score)`, so it runs from ½ to 1½ | genesis | **D-843** |
| `ALLOCATION_CUT_PROTECTION` | **2 000 000** AGC a year: with `S` the sum of the ladder amounts (`ZONE_DEPOSIT[zone]`) of a country's cities, `k ≥ 1` gives the country `S · k`; `k < 1` gives it `min(S, 2 000 000) + max(0, S − 2 000 000) · k`, so a cut never reaches a country's first 2 000 000 AGC; a country missing any of the three figures keeps `S`. Each city's amount is then `floor(ZONE_DEPOSIT[zone] × the country's final amount / S)`, in exact rational arithmetic, that floor being the only rounding. Applied once, at genesis, to fill the roster's `agc_per_year`; the chain reads amounts, never this rule | genesis | **D-843** |
| `DECISION_TERM_EPOCHS` | **300** epochs (`25 × EPOCHS_PER_YEAR`): the length of one decision term, counted from genesis; **boundaries are the multiples of it** (epoch 300, 600, …). Mechanism 1 has **no end**: at each boundary the Foundation MAY decide the next term's city accrual (§3), and with no decision the genesis schedule applies (each city's own frozen `agc_per_year`, `ZONE_DEPOSIT` row). ⛔ **Replaces `ZONE_DEPOSIT_SUNSET_EPOCH`** (D-104 set it at 1 200, D-207 at 300, both before any genesis) | genesis | **D-208** |
| `CITY_ACCRUAL_CEILING` | **236 732 605** AGC a year (229 836 200 under D-809's flat cap, 289 100 000 under D-806's zones, 307 896 000 before D-806): the most that all cities together may accrue in any term, however many cities there are and whoever decides. It equals the genesis schedule's total over the genesis roster (every roster city's own `agc_per_year` summed). A Foundation decision (§3) MUST NOT exceed it | genesis | **D-208**, D-809, **D-843** |
| `DECISION_NOTICE_EPOCHS` | **12** epochs (one year): a term decision MUST be SEALED (§3 item 9) at least this many epochs before its boundary, and all its chunks MUST land by the same cutoff. ⛔ **Nothing is final until the cutoff (D-211, the founder):** the Foundation MAY replace a sealed decision until then, the last seal before it wins, and after it nothing changes. Past the cutoff with a chunk missing, the genesis schedule applies | genesis | **D-211** |
| `REMOVAL_WINDOW_EPOCHS` | **24** epochs (the last two years of a term): a decision that REMOVES a city MUST be sealed no earlier than this many epochs before the boundary (the last two years, epoch 276 onward for the first boundary) and no later than the `DECISION_NOTICE_EPOCHS` cutoff. A seal with a removal outside that window is refused | genesis | **D-211** |
| `REMOVAL_REASON_MAX_BYTES` | **256**: each removal and each city re-key batch (§5 item 11) carries a reason code and text of at most this many bytes, recorded on chain for everyone (the `FOUNDATION_PURPOSE_MAX_BYTES` precedent). The chain does not judge it | genesis | **D-211**, D-812 |
| `CITY_ID_BOUND` | **65 536**: the payment circuit's `city < CITY_ID_BOUND` (was `ROSTER_SIZE` = 34 100). A `u16` city on the wire holds ids up to 65 535, so no wire change. ⛔ **It is headroom, not membership:** the node still refuses a city id that is not on the live roster, with a named error, and refuses one removed at the spend's epoch. `[CANDIDATE]`: built by Story 10.4a, which regenerates the verification key | genesis | **D-211**, H-3 |
| `TERM_CHUNKS_PER_BLOCK` | **2** chunks of a term decision per block, and at most one seal, inside `M3_BLOCK_SHARE`'s 5 % (§3 item 9). **120 an hour at 60 s (60 at 120 s): KEPT as a recorded choice (Story 17.16)**, because a boundary's rows are bounded for its whole life whatever the per-block rate (`TERM_MAX_CHUNKS` chunks a revision, `TERM_SEAL_MAX_REVISIONS` revisions) and only the Foundation's signature creates them, so the rate only sets how fast an honest decision uploads (at least 128 blocks for the largest, against `DECISION_NOTICE_EPOCHS`). A seal plus 2 chunks is also exactly `M3_BLOCK_FLOOR_BYTES`; that identity is pinned and is not by itself a reason (1 chunk would fit the floor too) | genesis | D-215, Story 10.2, D-829 A3 |
| `TERM_CHUNK_MAX_BYTES` | **4096** bytes: the wire size of one chunk (§3 item 9) | genesis | D-215, Story 10.2 |
| `TERM_SEAL_MAX_REVISIONS` | **8**: a boundary's seal carries a revision from 1 to this, and each MUST be exactly the latest plus one (Story 17.19); a ninth is refused (§3 item 9) | genesis | D-215, Story 10.2 |
| `TERM_MAX_CHUNKS` | **256**: the most chunks one seal commits to (256 chunks of 294 rate entries each, 75 264 in all, hold more than `CITY_ID_BOUND` cities; 294 is `(TERM_CHUNK_MAX_BYTES − 12 − 8 × 32) / 13`: a 12-byte chunk header, a path of up to 8 hashes and 13 bytes a rate entry) | genesis | Story 10.2 |
| `TERM_SEAL_MAX_BYTES` | **24576** bytes: the wire size of a seal, its removals and reasons included (8 192 before D-846: at most 8 124 B of content before D-846 plus the room for the two 7 924-byte hybrid signatures a seal may carry since Story 23.4, so the limit moved once; and `TERM_SEAL_MAX_BYTES + 2 × TERM_CHUNK_MAX_BYTES = M3_BLOCK_FLOOR_BYTES`) | genesis | Story 10.2, D-846 |
| `REKEY_DELAY_EPOCHS` | **3** epochs: a city re-key (§5 item 11) takes effect this many epochs after the epoch of its seal (D-810 §6 had 6). From the seal until then the city is FROZEN (nothing moves on an award its old key signed); at the switch every award the old key signed that is still open is VOIDED | genesis | D-812 |
| `REKEY_BATCH_MAX_ENTRIES` | **119** entries of 72 bytes (384 of 40 bytes before D-846; an entry is now `(city 4, new key 64, revision 4)`): one re-key batch names at most this many `(city, new key, revision)` entries. D-846's derivation, `3 × 7 924 + 405 + 119 × 72 = 32 745 ≤ 32 768`, prices a batch with the THREE hybrid signatures it may carry (two Foundation, one founder); since Story 23.5 a full batch is 24 685 bytes with one Foundation signature and 32 609 with two. The figure is conservative: its 405 B overhead already counts the two Ed25519 signatures that the hybrid ones replace, so the exact wire is `13 + 256 + 3 × 7 924 + 119 × 72 = 32 609` and the item bound would hold 121 entries; the limit is the ruled number, not the tightest. The whole roster is 239 batches | genesis | Story 16.24, D-846 |
| `REKEY_ITEM_MAX_BYTES` | **32768** bytes (16 384 before D-846): the wire size of one re-key batch, equal to `M3_BLOCK_FLOOR_BYTES` so one full batch rides alone at the floor (the term seal and chunk precedent, D-146); asserted equal by a test | genesis | Story 16.24, D-146, D-846 |
| `REKEY_ITEMS_PER_BLOCK` | **4** re-key batches a block at most, inside `M3_BLOCK_SHARE`'s budget, counted before any signature is verified (the `TERM_CHUNKS_PER_BLOCK` precedent; at the floor the bytes bind first: one full batch fills it) | genesis | Story 16.24 |
| `REKEY_VALID_EPOCHS` | **1** epoch: a signed batch is includable only at epochs `not_after_epoch − 1` to `not_after_epoch`, so a batch signed and carried between two air-gapped keys cannot be held and used months later | genesis | D-814 §1 (d) |
| `MAX_CHECKPOINTS` | **16** | genesis | D-47 |
| `MONTHLY_COMMITMENT_CAP` | **10 %** of a city's available funds, and nothing else: `cap = available × 10 / 100`, **with no floor** (D-209, the founder: *"10% cap is the final rule. Apply it everywhere. I want to keep things simple."*). D-45's floor (a twelfth of the zone deposit) and D-204 E-1, D-205, D-208 are withdrawn. An uncapped Z5 city's cap at epoch 1 is 33.33 AGC, an uncapped Z1 city's 500 AGC (a city of a capped country has a tenth of its own, smaller `available`: a Chinese Z5 city at 1 889 AGC a year has 157.41 available and a cap of 15.74 AGC); a plain cap is a maximum task size | genesis | D-45 §5.2a, D-209 |
| `MIN_AWARD_TOTAL` | **1 000 000 000** base units (**1 AGC**); an award with a smaller `total` MUST be refused | genesis | D-130 |
| `M3_BLOCK_SHARE` | Mechanism 3 items (awards, stage actions, cancels together) MUST use at most **5 %** of the block's byte limit at its median width, **but never less than `M3_BLOCK_FLOOR_BYTES`** (next row, D-146); payments keep the rest of the block's byte limit. ⚠️ Where the flat floor governs that is NOT 95 % (DW-1653): the floor (32 768 B) is above the median floor (27 230 B), so at the floor median these items can take 32 768 of the block's 54 460 B. A node's default template therefore chooses at most ONE city item before waiting payments (D-849 item 4; a template rule, never a validity rule: `design.md` §2.6). ✅ **Story 9.1's reading, confirmed by D-132 (founder, 2026-10-19):** the budget is `max(5 % × M, M3_BLOCK_FLOOR_BYTES)`, `M` the effective median width as of the parent (15 000 B at the old 300 000 B floor; since Story 14.8 the median floor is 27 230 B, where the share alone is 1 361 B and the flat floor governs: 32 768 B since D-846, 16 384 B before), counting the items' wire bytes without the lists' counts | genesis | D-130, D-146 |
| `M3_BLOCK_FLOOR_BYTES` | **32768** bytes (16 384 before D-846): the Mechanism 3 byte budget is never below this, whatever the median. ⚠️ **Why:** D-142 moved the median floor from 300 000 B to 27 230 B for the 778 B payment, which cut 5 % of it to 1 361 B, under every term chunk (`TERM_CHUNK_MAX_BYTES`) and seal (`TERM_SEAL_MAX_BYTES`); a floor lets one full seal or chunk ride alone, and the share governs from a median of 655 360 B up (`32 768 ÷ 5 %`; 327 680 B at 16 384). ⛔ **D-846 (Story 23.3) raised it from 16 384 to 32 768 because a city's award is now 8 041 B on the wire (the 7 920-byte hybrid signature, §1.5):** 32 768 is four of them, and it is the largest floor the relations allow: a floor block still carries one 778 B payment (`max_block_bytes(MEDIAN_FLOOR_BYTES)` = 54 460 ≥ 32 768 + 778), a seal and the two chunks a block may carry fill it to the byte (`24 576 + 2 × 4 096`), and one full re-key batch rides alone at it. `MEDIAN_FLOOR_BYTES` does NOT move (I-10: a hobbyist's node keeps what the median says, not what a key holder's items need) | genesis | D-146 (founder, 2026-11-12), D-846 |
| `MAX_AWARDS_PER_BLOCK` | **32** new awards (64 at 120 s: D-816, Story 1.25, a limit on the RATE of new rows halves with the block), inside `M3_BLOCK_SHARE` | genesis | D-130 |
| `MAX_AWARDS_PER_CITY_PER_BLOCK` | **2** (4 at 120 s: D-816, Story 1.25) | genesis | D-130 |
| `MAX_STAGE_ITEMS_PER_CITY_PER_BLOCK` | **8** stage actions and cancels together, per city, inside `M3_BLOCK_SHARE`. **480 an hour a city at 60 s, as at 120 s (16 a block; at 60 s 16 would be 960):** a release mints a note, a new row, so D-816's rule (a limit on the RATE of new rows halves with the block) applies per city (Story 17.16). It holds PER CITY only: across cities, release notes are bounded by `M3_BLOCK_SHARE`'s bytes, whose floor a block did not halve, so more cities' releases fit an hour than at 120 s, each needing its own city key, a releasable stage and a treasury fee | genesis | D-130, D-829 A3 |
| `MAX_AWARD_EXPIRY_EPOCHS` | **6**: `expiry_epoch − registration_epoch ≤ 6` | genesis | D-130 |
| `MAX_PRUNE_PER_BLOCK` | **256** award rows pruned to tombstones per block (§5 item 10); the rest on later touches | genesis | D-130 |
| `FOUNDATION_MINT` | **3 000 000** AGC per year | genesis | D-66, D-70 |
| `FOUNDATION_SPILL_CITIES` | **300** per epoch | genesis | **D-74** |
| `FOUNDATION_SIGNER_THRESHOLD` | **1 of 1** at genesis; m-of-n MUST be representable. A threshold above `MAX_FOUNDATION_SIGNATURES` MUST be refused: no item could meet it | genesis | D-66 F5, D-846 |
| `MAX_SIGNERS` | **8** keys: the most a Foundation signer set may hold (64 from Story 1.25 to Story 23.4, 255 before); each is a 64-byte hybrid key (§1.5) and no 32-byte half may appear twice in a set | genesis | D-844, D-846, Story 23.4 |
| `MAX_CHECKPOINT_SIGNATURES` | **4** signatures: the most one founder checkpoint may carry (16 before D-846), each `key 64 ‖ hybrid signature 7 920` bytes (§1.5). The checkpoint's wire is `height u64 LE ‖ block_hash 32 ‖ n u8 ‖ n × (key 64 ‖ signature 7 920)`, at most 31 977 bytes (1 577 before). A checkpoint with more MUST be refused before any signature is verified, and a founder threshold above this MUST be refused. The founder half of a city re-key carries exactly ONE signature (§5 item 11) | genesis | D-846, Story 23.5 |
| `MAX_FOUNDATION_SIGNATURES` | **2** signatures: the most one item may carry (a Foundation payment, a term seal, a re-key's Foundation half), each `index 4 ‖ hybrid signature 7 920` bytes. An item with more MUST be refused before any signature is verified | genesis | D-846, Story 23.4 |
| `FOUNDATION_PURPOSE_MAX_BYTES` | **256** bytes (UTF-8) — the longest stated purpose a Foundation payment may carry | genesis | D-66 §19, Story 8.5 |
| `FOUNDATION_MAX_PAYMENTS_PER_BLOCK` | **1** Foundation payment per block, inside `M3_BLOCK_SHARE`'s budget (5 % of the median, or the flat floor where that is more: payments do not keep 95 % there, see that row). A RATE, not a quota: ⛔ there is **no monthly or yearly cap** on Foundation payments (§6.6 item 3); at the ceiling the director can make 43 200 a month (1 a block, 43 200 blocks an epoch of 30 days). **60 an hour at 60 s, as at 120 s (2 a block; at 60 s 2 would be 120):** each payment mints a note, a new row, so D-816's rule (a limit on the RATE of new rows halves with the block) applies (Story 17.16) | genesis | D-206, D-829 A3 |
| `FOUNDATION_PAYMENT_MAX_EXPIRY_BLOCKS` | **10 080** blocks (7 days at the 60 s block): a Foundation payment's `expiry_height` MUST be at most the carrying block's height plus this; one further is refused (`ExpiryTooFar`), so a payment signed with `u64::MAX` cannot stay mineable forever (§6.6 item 5) | genesis | D-829 A5, Story 17.19, DW-566 |
| `MIN_FOUNDATION_PAYMENT` | **1 000 000 000** base units (**1 AGC**); a Foundation payment with a smaller `amount` MUST be refused (`BelowMinimum`; replaces `ZeroAmount`'s floor of one base unit) | genesis | D-206 |
| `MONEY_SUPPLY` | **18 446 744 073** AGC — ⚠️ bounds the **block-reward curve only** | genesis | D-11 |
| `TAIL_EMISSION` | **300** AGC per block at 60 s (600 at 120 s; the tail per YEAR is kept: D-805, Story 1.25) | genesis | D-11 |
| `BLOCK_TARGET` | **60** seconds, frozen once (`AGC_TARGET_BLOCK_TIME`); `docs/economy.md` §2 states it with the emission rule, which the genesis builder parses | genesis | D-805, Story 1.25 |
| `MAX_REWIND_DEPTH` | **1 440** blocks, a day at 60 s (720 at 120 s), on every network: the deepest reorg a node follows (D-55); mainnet's `AGC_FIRST_RELEASE_DEPTH` and `AGC_COINBASE_MATURITY` equal it by test. Ege dissents (720 suffices) | genesis | D-55, D-810 §4, Story 1.25 |

⛔ **Block weight (Story 17.18, D-829 A4).** **A block's fee weight is its encoded length minus its header's (`pow_data` included).** The width penalty, both median windows and the 2x-median block limit (`max_block_bytes(M)`) use the fee weight; the absolute ceiling (2^25 B, D-815) stays on the whole encoding.

**Derived, for exposition only** (⛔ no implementation MAY depend on a rounded figure here):
annual decay factor `(995/1000)¹² = 0.9416228…` → **5.8377 %/yr** · Foundation steady-state balance
**≈ 51 389 932 AGC** · steady-state monthly spill **≈ 256 950 AGC** → **≈ 856.50 AGC** per selected city (the **peak** month, right after the mint; steady-state months run 856.50 → 810.55, mean 833.33, D-204 / E-3) ·
month-1 spill **15 000 AGC** → **50.00 AGC** per city · year-1 total spill **≈ 175 132 AGC** ·
one permutation lap **28 414/300 = 94.71 epochs ≈ 7.89 years** · full return to position 0 at **14 207 epochs = 150 laps** (`gcd(28 414, 300) = 2`; `reference/phase1-math/tests/permutation.rs`).

---

## 3. Mechanism 1 — the annual city deposit, and the Foundation's term decision

**Intent.** Every roster city is entitled, each year, to an amount. At genesis the amount is the city's own frozen `agc_per_year`, set by its region's zone and the country cap (§2, D-809), and that **genesis schedule is the default of every term for ever**. Once every `DECISION_TERM_EPOCHS` (25 years) the Foundation MAY decide a different amount per city for the term that follows. (D-208, the founder, 2026-10-22; it replaces the sunset of D-104/D-207.)

1. **The genesis schedule.** Each city's genesis rate `agc_per_year[city]` (whole AGC, its row of the roster, §2 `ZONE_DEPOSIT`) is read from genesis state and ⛔ **MUST NOT be recomputed** (D-16, D-809 item 7); ⛔ the chain never reads `ZONE_DEPOSIT[zone]`. Entitlement accrues as
   `deposit_in(city) = floor((epoch_now − admission_epoch) × agc_per_year[city] × COIN / 12)` (⛔ multiplied to base units BEFORE the one floor; flooring in whole AGC would be a fork), `0` when `admission_epoch ≥ epoch_now`,
   ⛔ **worked out yearly and rounded ONCE** (D-14). ⚠️ A per-month rounded rate loses value permanently. ⛔ **It has no end:** there is
   no sunset, and no epoch after which it stops (D-208 replaces D-104 and D-207).
2. **Terms and boundaries.** Term `n` is epochs `[n × DECISION_TERM_EPOCHS, (n+1) × DECISION_TERM_EPOCHS)`. A decision can take effect at a
   boundary and at no other epoch.
3. **Who decides.** ⛔ **Only the Foundation** (Mechanism 4; the director for the lean MVP, D-67), and ⛔ **never a city**: no city sets its own
   accrual. The decision is a signed item in a block, like a Foundation payment (§6.6). ⛔ **The chain enforces its arithmetic, never its
   legitimacy** (the same line as Mechanism 3).
4. **What a decision sets.** For each city it names, the amount that city accrues a year in the next term. ⛔ **The sum over all cities
   MUST NOT exceed `CITY_ACCRUAL_CEILING`** (236 732 605 AGC a year, §2): the Foundation can redistribute, never raise total issuance. The number of
   cities may grow or shrink from `CITY_COUNT` (items 7 and 8).
5. **One term, then back to the default.** A decision is in force for the **one term** that follows its boundary and no longer. At the next
   boundary, with no new decision, ⛔ **the genesis schedule applies again.** A Foundation that is absent, or has lost its keys, therefore
   cannot hold a custom schedule for more than 25 years.
6. **Nothing accrued is rewritten.** ⛔ A decision applies from its boundary forward. Entitlement accrued before a boundary MUST NOT change
   (the answer to Q-C9: a rate is never applied retroactively). A city's entitlement is the sum over terms of what each term set.
7. **Adding a city (Story 10.4, `[CANDIDATE]`).** A decision MAY add a city. It accrues from its admission epoch (`admission_epoch`, as `deposit_in` already provides), and ⛔ **the admission epoch is the decision's boundary**: it accrues zero in that epoch and `amount / 12` in the next (D-14, one floor). ⛔ **There is no second table and no apply step:** the added cities are read from the same decision store as the rate entries (item 9), so the **live roster** is the `CITY_COUNT` genesis cities plus every city a COMPLETE decision's `add` entries name, a pure function of the store, and a rewind that undoes the decision undoes the city. Rules, each its own named refusal:
   - **Ids are strictly sequential and never reused** (D-215): the first addition takes `CITY_COUNT`, then each takes the next free id, across decisions, so a duplicate, a gap, an id of the genesis roster and an id an earlier decision used are each refused, and ⛔ **an id at or past `CITY_ID_BOUND` is refused** by the chunk's own form check. The genesis roster, its hash and `city_permutation.bin.sha256` are untouched.
   - **The key** is one 32-byte public key per city (D-45): a canonical, prime-order point, **distinct from every genesis city's key, every earlier addition's, every other addition of the same decision, the Foundation's signer keys and the founder checkpoint keys.** The genesis key row stays frozen by hash; an added city's key is read from the decision.
   - **The amount** is the city's annual accrual for the term that begins at its boundary, and it counts toward `CITY_ACCRUAL_CEILING` (item 9): the genesis schedule's total IS the ceiling, so an addition must be paid for by lowering other cities or removing one. ⛔ **In a term with no decision an added city accrues ZERO** (D-215 item 2; it lives only by a decision, so the default term stays within the ceiling), and a LATER decision MAY re-rate it with a `rate` entry (its default is zero, so an amount of 0 is "equal to the default" and refused). **No per-city cap is built** (DW-431, the founder's).
   - **It is a valid demurrage destination from its admission epoch and not before** (§5, H-3): a payment naming an added city is refused by name before that epoch (`CityNotYetAdmitted`), an id on no roster is refused (`CityNotOnRoster`), an id at or past `CITY_ID_BOUND` is refused (`CityOutOfRange`); the node's check is a membership test of the live roster at the payment's epoch, and every credit path re-checks it. The epoch opens for an added city from its admission epoch like any city's. It may hold awards under its own key; the audits walk the live roster.
8. **Removing a city (D-211, the founder).** ⛔ **At the Foundation's discretion, public, and only at the end of a term.** A decision MAY remove a city for **no payouts or for any
   other reason the Foundation gives; every reason is made public** (`REMOVAL_REASON_MAX_BYTES`, recorded on chain). The chain enforces what is arithmetic and
   nothing else: (a) **timing** (`REMOVAL_WINDOW_EPOCHS`: a removal is sealed only in the last two years of a term and no later than the notice cutoff); (b) **zero
   encumbrance at the boundary** (`encumbered_total − disencumbered_total = 0`, §5), so a worker with claimed, unpaid work is never stranded; (c) a reason is present.
   **It does not check that the reason is true.** Publicity is the control, as it is for a Foundation payment's purpose (§6.6): the reason, the city and the year of
   notice are visible to everyone. Dormancy (**ANY outflow** during the term makes a city active; no minimum amount) is now one reason the Foundation may cite,
   and anyone can verify it from the public outflow counter.
   ⛔ **From the seal, a city named for removal MUST NOT register a new award** (refused with a named error). Awards in flight expire within `MAX_AWARD_EXPIRY_EPOCHS`
   (6), the boundary is `DECISION_NOTICE_EPOCHS` (12) away, so the city reaches zero encumbrance in time; without this rule a city could stall its removal by
   registering a fresh award every epoch.
   ⛔ **A removal that is not applicable at the boundary (its encumbrance is not zero) is SKIPPED, never a reason to refuse the decision:** the rest applies. Otherwise any named
   city's key could void a whole decision. (Story 10.5, `[CANDIDATE]`, **how it is applied:** the removals of the boundary's complete decision are applied by the LAST block of the epoch before the boundary, when every award of
   the epoch is in; there is no sweep (the work is the decision's own removal list, bounded by `TERM_SEAL_MAX_BYTES`). For each removal in order: a city on no live roster, or already removed, is skipped; **a city with encumbrance is
   skipped, and encumbrance is READ-ONLY: an award that is registered, unsettled and not expired at the boundary (`expiry_epoch ≥ boundary`) with a remainder; an award that has expired but is not yet pruned counts as ZERO** (D-215 (ii)),
   so a removal never waits for a prune; every other city is flagged removed with `removed_epoch = boundary`.)
   ⛔ **The ceiling counts a removed city at its DEFAULT rate** (D-215 (iii), Story 10.5): a removal is applied only if the city has no encumbrance, so one that is skipped keeps accruing, and the term's real accrual
   must never pass `CITY_ACCRUAL_CEILING` (DW-433). A removal therefore frees NO room in the decision that makes it (a decision that removes a city and raises another by its rate is refused `CeilingExceeded`).
   ⚠️ **Not built: freeing that room in a LATER decision.** A later decision still counts a removed city at its default rate (a decision is judged by the Foundation's store, which does not read the cities' flags), so a removal never frees room; `[OPEN]`, Story 10.5's handoff.
   ⛔ **Removal is a PERMANENT flag on the city (D-215 (i)), not a one-term decision:** item 5 (a decision lasts one term) governs RATE entries; a removal's effect is that the city is gone, as its abandoned entitlement, its kept seat and
   the never-reused ids already say. From the removal epoch no claim, sync, release or cancellation is accepted on the city (its counters stay readable), it accrues nothing more (what it accrued before is untouched, item 6), and a spend
   naming it is refused `CityRemoved`. **The chain does not check that the reason is true: legitimacy is not enforced, publicity is the control.**
   ⛔ **Nothing is final until the cutoff:** a removal can be withdrawn by replacing the sealed decision until then (item 9).
   A removed city's unminted entitlement and routed demurrage are **abandoned**: it holds no coins (D-13), so ⛔ **no one's coins are burned and nothing that was ever
   minted is confiscated**, but AGC that would have been issued to it never is. ⚠️ **This is a deliberate amendment of D-45's "a dormant city is frozen, never confiscated"
   and the answer to Q-C18** (unbounded accumulation), and ⚠️ **it gives the Foundation's director discretion over any city's future income at each term's end.**
   ⛔ **A removed city's seat in §6.4's walk is kept and its share ABANDONED:** the other 299 cities of the month receive exactly `floor(owed / FOUNDATION_SPILL_CITIES)` as
   before; the removed city's share leaves the Foundation as decay but is credited to a counter nobody can use and is never minted. It is not redistributed (no incentive
   to remove) and not retained by the Foundation (no conflict of interest).
   ⛔ **A spend naming a removed city is REFUSED with a named error:** the node refuses it at inclusion from the removal epoch; nothing is lost (the payment is not spent),
   and the wallet rebuilds it with another city.
9. **Carriage and notice (D-211, closes Q-C37; the format: D-214, D-215, Story 10.2).** A decision is too big for one block (a full table is about 370 KB, 28 414 rate entries of 13 B, against about 15 KB of Mechanism 3 share), so it is **sealed first,
   then uploaded in chunks.** It is the block body's **fifth list** (`body_root` label `agc_body.term`), applied LAST in a block, after the Foundation's payments (§6.6 item 8). The **seal** is small and carries the Foundation's signature (the SAME signer set and rule as a Foundation payment, §6.6 item 5, chain-bound by §1.2: hybrid signatures since Story 23.4); it commits a Merkle root over the chunks, the chunk count and the total. Each **chunk** carries its index and a Merkle path, so anyone can relay it and nobody can forge or race it: chunks are not signed.
   A decision lists only the cities whose amount **differs from the genesis schedule.** It is valid only if the seal is recorded at least `DECISION_NOTICE_EPOCHS` before the boundary and every chunk lands by that cutoff;
   otherwise the genesis schedule applies. ⛔ **Nothing is final until the cutoff:** the Foundation MAY replace a sealed decision until then, and the last seal before it wins.
   - **The seal** is `TermDecisionSeal { boundary_epoch, revision, chunk_count, merkle_root, total, removals, signatures }`; `signatures` is at most `MAX_FOUNDATION_SIGNATURES` entries of `index 4 ‖ hybrid signature 7 920` (§1.5, Story 23.4), so a seal is `57 + its removals + 7 924 × signatures` bytes on the wire. The signers sign `SHA-256(P("AGC/v1/term-seal") ‖ boundary_epoch ‖ revision ‖ chunk_count ‖ merkle_root ‖ total ‖ n ‖ n × (city ‖ reason_code ‖ reason_len ‖ reason_text))`,
     `P` being §1.2's chain prefix, every integer big-endian (`u32` for the first three and each city, `u64` for `total`, `u16` for the others). `boundary_epoch` MUST be THE NEXT term boundary (a decision lasts one term, item 5), `revision` MUST be from 1 to `TERM_SEAL_MAX_REVISIONS` and EXACTLY the latest
     revision recorded for the boundary plus one, or 1 if there is none (⛔ **Story 17.19, EA-6, D-829 A5**: a skip, a repeat and a regress are each refused by name, `RevisionNotNext`, so a typo or a deliberate jump to revision 8 cannot leave a boundary with no replaceable seal; the rule is `phase1_math::seal_revision_accepted`; "nothing is final before the cutoff" is unchanged, a higher revision with missing chunks still voids a completed decision) (⛔ **a replayed older seal is refused for ever**: "the last seal wins" means the last INCLUDED, so without a revision an old valid seal could be replayed inside the window), `chunk_count` MUST be at most `TERM_MAX_CHUNKS`, the seal's wire size MUST be at most `TERM_SEAL_MAX_BYTES`, and `total` is the term's summed yearly accrual
     (the genesis schedule's total, `CITY_ACCRUAL_CEILING`, plus each rate entry's difference from its genesis rate, plus each addition's amount; ⛔ a removed city still counts at its genesis rate, item 8) and MUST NOT exceed `CITY_ACCRUAL_CEILING`. Each removal is `(city, reason_code, reason_text)`, strictly ascending by city, below `CITY_ID_BOUND`, the text a readable, non-blank reason of at most `REMOVAL_REASON_MAX_BYTES`
     (§6.6 item 6's text rules); a seal with a removal MUST be recorded no earlier than `REMOVAL_WINDOW_EPOCHS` before the boundary (item 8). A seal with `chunk_count` 0 commits to the empty root and is complete as it lands (a decision of removals alone, or the Foundation withdrawing an earlier decision).
   - **The chunk** is `TermDecisionChunk { boundary_epoch, index, entries, merkle_path }` with at most `TERM_CHUNK_MAX_BYTES` on the wire. Its entries are typed: `rate { city, amount }` (a roster city, ⛔ never equal to its genesis rate) or `add { city, zone, amount, key }` (a city NOT on the genesis roster, a zone 0 to 4, a usable 64-byte hybrid city key, §1.5, Story 23.3: 78 bytes on the wire; admitted by Story 10.4).
     City ids are strictly ascending within a chunk and across ALL chunks, below `CITY_ID_BOUND`, and no city of the seal's removals has an entry. A chunk is accepted only if its index is below `chunk_count`, it is not a duplicate, its path reaches the seal's root, and the running sum of its entries' amounts with every chunk received so far does not pass `total`.
     ⛔ **The last chunk to land completes the decision and is judged exactly:** the total computed from the entries MUST equal the seal's `total`, or that chunk is refused and the decision never completes. A chunk before its seal is refused by name.
   - **The tree** is RFC 9162's, its shape fixed by `chunk_count` alone (the split at the largest power of two below the size, no duplicate-last padding), with separate tags: a leaf is `SHA-256("AGC/v1/term-leaf" ‖ boundary_epoch ‖ revision ‖ index ‖ chunk_count ‖ entries)` (the four integers `u32` big-endian, the entries as on the wire: a `u16` little-endian count, then each entry), a node is `SHA-256("AGC/v1/term-node" ‖ left ‖ right)`, and the root of no leaf is `SHA-256("AGC/v1/term-empty")`. The leaf commits the revision and the count, so a chunk of another revision reaches no root.
   - **Limits (§2):** at most one seal, and it first, and `TERM_CHUNKS_PER_BLOCK` chunks in a block, inside `M3_BLOCK_SHARE`. ⛔ **The Foundation's balance pays each item's fee** (`FEE_PRICE_PER_BYTE × its wire size`, derived, never a field), which joins the block's fees; an item the balance cannot pay refuses the block. A refusal of any term item is the block's fault. ⛔ **The fifth list carries a third kind of item, a city re-key batch (§5 item 11, tag `0x02`),** inside the same budget and under the same fee rule; at most one seal and it first, then chunks, then re-key batches (a seal or chunk after a re-key batch is refused `RekeyNotLast`).
   - **State:** the latest seal for a boundary and the chunks received for it are consensus state, undone exactly on a rewind. The decision for a boundary is the LATEST seal's, if and only if every one of its chunks has landed: ⛔ an incomplete replacement seal gives the genesis schedule, not the seal it replaced. Chunks of a superseded revision stay in the table (bounded: `TERM_SEAL_MAX_REVISIONS` revisions of at most `TERM_MAX_CHUNKS` chunks, each paid for) and are never read.
   - **Applying** (Story 10.3, `[CANDIDATE]`). ⛔ **There is no "apply" step and no sweep:** a city's entitlement is a PURE FUNCTION of the decision store, `phase1_math::entitlement(genesis_rate, schedule, epoch_now, admission_epoch)` (`genesis_rate` the city's own `agc_per_year`, D-809) (one floor of the sum over terms, D-14, item 6), and the node resolves a city's `schedule` on its first touch from the decisions the store holds, for each stored boundary the LATEST seal's rate entries if and only if every chunk has landed (an incomplete one gives the genesis schedule). The same function feeds `Treasury::inflow` (so `available`, R-14 and the cap), the per-city mint rule `entitlement_violation` and the audit's `total_accrued`. A city a decision's rate entries do not name keeps its genesis rate for that term. A decision changes no epoch before its boundary, a rewind only rewinds the store (a seal in a losing branch is gone with it), and a term with no decision accrues at the genesis rate with nothing to revert. The cap is **10 % of `available`, and `available` is term-aware** (§5.2a; `open_epoch` stores the snapshot as before). A decision is judged whole (`verify_complete`) the first time it is read. A decision's REMOVALS are applied by Story 10.5 (item 8): a flag on the city's row cuts its entitlement at the removal epoch (`TermSchedule::with_removed`). ⛔ **Still NOT applied:** a real signer (a decision can be signed only by the LocalNet signer, on LocalNet; the founder's real key signs nothing yet: no tool exists). ADDITIONS are applied by Story 10.4 (item 7) the same way (the decision store, no sweep). The real signer is not live; nothing clears I-9.
10. **Mechanism 4's permutation (D-211, closes Q-C38).** ⛔ **The walk and its seats are frozen at genesis and never change:** `(epoch × FOUNDATION_SPILL_CITIES + i) mod CITY_COUNT` over the
    genesis roster. A removed city keeps its seat and its share is abandoned (item 8); **an added city has no seat and receives no spill.** ⚠️ **Accepted cost, stated:** an added city is
    second-class on the monthly spill (a seat is about 856.50 AGC at steady state). To be revisited when the first addition is real; a new derivation would need the lap arithmetic and
    the equal-group guarantee re-proved.
11. ⛔ **Coins MUST be minted only when a city actually pays out** (D-13). An unspent entitlement creates nothing.
12. ⛔ **A city mint MUST NOT enter `already_generated_coins`** (D-69, D-76). It is a separate issuance stream.
13. `[CANDIDATE]` **Partly built.** What is live is the genesis schedule, the decision's CARRIAGE (Story 10.2: the seal, the chunks, their validity, their state and their fee, item 9) and (Story 10.3) the ACCRUAL of a decision's rate entries (items 4-6, 9: entitlement, available, the cap and the audit, across terms) and (Story 10.4) ADDITIONS (item 7: the live roster, the key, the admission epoch). Removals (Story 10.5: the flag, the new-award freeze, the refused spend, the ceiling at the default rate) are built; a real signer is not live,
    and nothing here clears I-9.

## 4. Mechanism 2 — demurrage routing

**Intent.** Held value decays, and the decay funds a city the holder chooses.

1. Value decays by `995/1000` per epoch, ⛔ **flat at every age**, flooring at every step, from the frozen table
   `reference/phase1-math/k_table.bin`. ⛔ **The table MUST NOT be regenerated by any other method and `k(n)` MUST
   NOT be "optimised"** — the per-step floor does not commute, so a faster method is a **fork** (D-6).
   ⛔ **A rate that rises with age MUST NOT be restored** (D-7).
2. ⛔ **Decay is settled when a note moves, never by a sweep.** Nothing walks the set of notes or of treasuries
   (§4.4 of `design.md`). ⛔ **The ONLY exception is §6.5 of this document**, and ⛔ **a second exception is a design
   change, not a precedent.**
3. A spend publishes `(city, owed)` and that is **added to the city's public inflow counter**. 📐 **Story 24.7a, 2026-12-09: the age is private since the cutover** (before it a spend published `(city, owed, age)`).
   ⚠️ **Before the cutover this revealed the amount and the holding time, accepted on the record as K-2 (history for the age since Story 24.7a; D-837, D-909).** Now it reveals `owed`, the city and the epoch. With the age private, an observer sees `owed`, the epoch and the city, not the age. `owed` fixes the amount only through the unknown age (`a ≈ owed · 2^64 / (2^64 − k(age))`, the age anywhere from 0 to `min(epoch, 7,909)`), so the amount falls in a wider width than when the age was given (derived; no figure for it is measured on real traffic). The `(owed, age)` join is weaker, not gone: for a note whose amount and creation epoch are public (a coinbase, a Foundation payment, a release) the `owed` its spend must show at a given epoch is computable, so a spend whose `owed` equals it is still a candidate; `owed` alone collides more often than `(owed, age)` did, and `owed = 0` at age 0 still gives no figure.
   ⭐ **A two-input spend (D-234 section 3, Story 14.7) publishes TWO such tuples, one per spent note, and credits BOTH: each `(city, owed)` (`(city, owed, age)` before Story 24.7a, 2026-12-09) is added to ITS OWN
   city's counter, exactly as a one-input spend's single tuple is (the two cities may differ; each `owed` is the minimum for its own note's amount and age).** No
   constant is added or changed by this: the accounting rule is the same, applied once per spent note. ⚠️ The second tuple joins two `(city, owed)` pairs in one public
   transaction (before Story 24.7a, 2026-12-09 it linked the two notes' ages; the ages are private now): `design.md` §7, K-2. ⭐ **Its carrier (Story 14.8a, D-813) is the block's sixth body list, the two-input payments (`design.md` §2.6): both
   tuples' cities MUST be on the live roster, the two nullifiers MUST be strictly ascending and share the one nullifier set with every other payment list, and
   tuple a then tuple b is credited right after the one-input payments' tuples, before any Mechanism 3 item.**

   📐 **Dated note, Story 24.7a, 2026-12-09 (Story 24.7a, D-909) `[CANDIDATE]`: THE CUTOVER HAS LANDED (merge 27bd6c93), and the note of 2026-12-08 that follows now describes the statement that RUNS.** It read: this item states the running statement, and stays so until Story 24.7a lands. The circuits written
   **beside** the running ones (`circuits/plonk/payment_v2`, `payment2_v2`; Story 17.26a; nothing runs them) publish **no age**: the age is private and
   `k(age)` is looked up in a committed tree of the frozen table. After the cutover a spend publishes `(city, owed, fee)` and a nullifier computed over
   the spent note's blinding `r` as well as `sk` and the commitment (D-900 item 2). **Still public then:** the note-tree root, the epoch, the city, `owed`, the fee, the nullifier, both
   output commitments, both ciphertexts and view tags, the trailer flag and the trailer, and for a two-input spend the second `(city, owed)`. `owed`
   still depends on the amount and the age (derived: `a ≈ owed · 2^64 / (2^64 − k(age))`), so an observer now has that relation with two unknowns where
   the age was given. **Expect fewer links as traffic grows; some linking remains.** No constant, wire byte or validity rule of the running chain
   changes with this note.
4. The city ⛔ **MUST be on the frozen roster**; the choice is the holder's, free and revisable, and ⛔ **nothing
   about location is proved** (D-49).
5. ⛔ **`owed` MUST always be the minimum** consistent with the rule. No rule MAY create value rounding did not take.

## 5. Mechanism 3 — the staged city payout

**Intent.** A city pays a person for work, in stages, with no judges and no oracle.

1. An award carries ⛔ **ONE signature from the single key that city's entry names** (D-45). ⭐ **Since Story 23.3 (D-844) that key is a 64-byte
   hybrid key and the signature is the 7 920-byte hybrid signature of §1.5** (both halves MUST verify, Ed25519 first) over the award's digest: an award is
   `8 009 + 2 × (its checkpoints)` bytes on the wire (at most 8 041), a cancellation 7 988 (they were 153 and 132), and the digest, which never contained the
   signature, is unchanged. ⛔ **A second valid signature is not a second award (D-844 item 7):** SLH-DSA signatures are hedged, so many valid signatures exist
   over one digest, and the identity of an award is `(city, C)` and of a cancellation its target `(city, C)`, never its wire bytes: a copy of an award already
   pending or applied, or of a cancellation of an award already settled, MUST be refused as the duplicate it is, and a node SHOULD refuse it before it checks
   any signature (a copy carries a published Ed25519 half and costs an SLH-DSA verification to refute otherwise). ⛔ **There are no
   judges, no quorum and no m-of-n.** `C = H(TAG_AWARD_COMMIT, code, K₁_hi, K₁_lo, expiry_epoch, city)` is the award's
   commitment, and **`(city, C)` is its identity and store key** (D-829 A1, Story 17.12: a `C` that did not name its city let another city's key register a victim's `C` first, DR-5), where ⛔ **`K₁` is the public key of `k₁`** under the award signature scheme (Ed25519, the
   scheme of the city keys: `k₁` is the 32-byte seed, `K₁` its verifying key) (D-132, the founder, option B). ⛔ **`K₁` enters
   the hash as two field elements** (D-135, the founder, option b): `K₁_hi` is bytes 0–15 and `K₁_lo` bytes 16–31 of its
   32-byte compressed encoding, each read as a big-endian 128-bit integer, so every key hashes and the split is
   injective. ⛔ **`expiry_epoch` is the award's signed expiry, inside `C`** (D-134, the founder, option b). Registration
   cannot recompute `C` (it does not see `K₁`), so the first sync does, **with the registered award's expiry**: the
   old signed award is refused by the expiry window, and a re-registration of the same `C` under any other expiry
   can never sync, so ⛔ **a `C` can pay at most once.** So `K₁` sits inside `C`, and `C` inside
   the award the city's own key signed: ⛔ **the source that generated the chain (the social layer, under that city's
   key) is the trust root by design** (G5, item 8), and the chain debits only the city the award names, checked
   against that city's key: ⛔ **the key in force for that city at the block's epoch** (a city's key MAY be replaced after genesis, item 11).
   1a. ⛔ **The first sync (D-132, DW-157).** It **MUST** carry `K₁`, the payee and a signature by `k₁` over
   `(C, payee)` under its own domain tag, chain-bound (§1.2, D-212), and ⛔ **MUST NOT** carry `k₁`. The chain checks
   `H(TAG_AWARD_COMMIT, code, K₁_hi, K₁_lo, expiry_epoch, city) = C` (with the registered award's own `city`) and the signature, then binds the payee. ⛔ **A registration of another city's `C` is harmless:** its terms do not hash to that `C`, so it can never sync or pay, and the genuine award, keyed `(its city, C)`, is not its duplicate. A sync whose payee is not the one
   `k₁` signed **MUST** be refused: a relay or a miner that copies a waiting sync and swaps the payee cannot sign it.
   At the first release the chain links `k₂` to `K₁`: the key derived from `H(TAG_PROGRESS_LINK, code, ctx, G_hi, G_lo, k₂)` **MUST**
   equal `K₁` (one scalar multiplication). From `k₂` on, item 2 is unchanged: the payee is already bound, and
   revealing a later link cannot redirect a payout. Bearer until claimed, then bound (Q-C13).
   1b. ⛔ **`C` MUST be canonical (D-135).** Registration **MUST** refuse an award whose `C`, read as a big-endian
   256-bit integer, is not below the hash field's modulus: such a `C` is no hash output, so the award could register,
   hold its amount against `MONTHLY_COMMITMENT_CAP` and never sync. ⛔ **`code` MUST be canonical too (Story 17.12, DR-21):** registration **MUST** refuse an award whose `code`, read
   the same way, is not below the modulus (it cannot be absorbed by either hash), by the same refusal family.
2. Each checkpoint after the award is ⛔ **a link in a pre-generated hash chain**, `kᵢ₋₁ = H(TAG_PROGRESS_LINK,
   code, ctx, G_hi, G_lo, kᵢ)`, verified with **one hash and no signature** (D-47, D-60). ⛔ **`ctx = expiry_epoch ‖ city`**
   (D-829 A1, Story 17.12): one field element, `(expiry_epoch << 32) | city` as a big-endian `u64`, zero-extended, both taken
   from the stored award and never from the wire. ⛔ **`G` is the chain's genesis hash** (the value §1.2's chain prefix carries),
   split into two 128-bit halves `G_hi`, `G_lo` as `K₁` is. So a link made for one expiry, one city or one network is no link
   of another: a stranger who read the first release of an earlier approval cannot replay it onto a re-approval (DR-1), and a
   link made for one network releases on no other. Chain length is fixed **at award time**; at most `MAX_CHECKPOINTS`.
3. ⛔ **R-14: `outflow + release ≤ inflow`, checked BEFORE any write.** Counters only rise; ⛔ **there MUST be no
   clawback anywhere.**
4. `due = total × bps / 10000 − released`, computed ⛔ **from the total, never by summing slices** (which loses a
   unit per tranche). The `bps` ratchet is **strictly increasing**, so a replayed attestation pays nothing.
5. Funds are encumbered **at registration** into a Work-In-Progress Fund under `MONTHLY_COMMITMENT_CAP`
   (⚠️ **D-62 §0 corrected an earlier claim that nothing encumbers before first sync — it does**).
6. A **signed cancellation** releases an encumbrance early; ⛔ **a cancelled `C` MUST NEVER be re-used** (D-52).
   ⭐ **A cancellation's fee is charged outside `MONTHLY_COMMITMENT_CAP` (D-829 A2, Story 17.14, amending D-205; R-14 still bounds it), so a thief who fills the cap cannot block the rightful holder's cancel; a holder who watches daily can cancel any award a thief registers before its first release can be made (the first release needs the first sync's `k₁`, which the holder sees).**
   ⚠️ **Re-approval (D-829 A1, Story 17.12; it replaces the sentence D-134 put here, "the city key MAY approve the same `code` and `K₁` again with a
   new expiry", which is struck: it let a stranger who read the first release of the first approval bind as payee of the second, DR-1).** A re-approval
   **MUST** use a hash chain drawn from a **fresh tail seed**, and a tail seed **MUST NOT** serve two approvals. The chain cannot see the seed, so the
   enforcement is the hash: a reused tail under a new expiry is a different chain at every link (item 2), and a sync built on the old `K₁` is refused.
   While its tombstone lives, a cancelled, settled or expired `(city, C)` cannot register; after the tombstone is dropped
   (item 10), the city's own key could register that `C` again, but it can **never sync or pay** (item 1): it only
   holds the city's own cap until its expiry or a cancel.
   ⛔ **Cancellation MUST NOT pay anybody** — it moves a counter.
7. ⛔ **The chain contacts aggora.org ZERO times.** Only a CODE and signed attestations cross, carried by the wallet.
8. ⚠️ **G5 stands: whoever signs can pay itself from that treasury.** That is why there are `CITY_COUNT` distinct
   keys (⛔ one key per city AT A TIME: item 11 may replace it, and no key is ever used by two cities, or twice) and a monthly cap. ⚠️ **Accepted consequences, stated (D-205 / E-6, the founder):** a key holder can route its own demurrage to its own city and award it back (about a ten-month lag), so **key holders are exempt from demurrage**; and while aggora.org operates every key it directs up to the whole Mechanism 1 stream (**229.84 M AGC a year**, `CITY_ACCRUAL_CEILING` in §2, ≈ 11 % of year-one block emission, ≈ 77× the Foundation's 3 M; 289.1 M, 13 % and 96× under D-806). Forbidding a holder to name a city they control is rejected: the chain keys on what it publishes, not on who people are.
8a. ⛔ **A first release waits until its sync is `MAX_REWIND_DEPTH` blocks deep (D-204 P-2, D-205; Story 9.12).** The first release of an award
   publishes `k₁`, the key that signed the first sync (item 3, D-132). If a reorg orphaned both, anyone could sign a sync for his own payee. A
   release made while the award's hash-chain state is still `K₁` (the *first* release) **MUST** be refused, as the block's fault, unless
   the chain tip it extends is at least the depth past the block that carried the sync: `(h − 1) − sync_height ≥ depth`, `h` being the
   releasing block's height. The depth is **`MAX_REWIND_DEPTH` (1 440 blocks, about a day at 60 s) on mainnet**: no new frozen number, and beyond it
   no node follows a reorg (D-55), so the window closes by protocol. It is a function of the network and nothing else
   (`agc_first_release_depth`, beside `agc_blocks_per_epoch`): testnet 120, localnet 3, so a test network need not wait a day. Later releases are
   not gated (`k₂` is public from the first release). **Cost: about a day of latency on a worker's first tranche on mainnet.** The sync's height is
   part of the award row and of the public table's digest. `[DECIDED; code: Story 9.12]`
9. ⛔ **Fees: the city's treasury pays (D-128, the founder, option C).** Every award, stage action and cancellation
   **MUST** pay a fee of `FEE_PRICE_PER_BYTE × its wire size` (the payments' price, defined in `design.md`, D-25;
   no new constant). The fee is **debited from that city's treasury and minted into the including block's coinbase
   fee total, in the same block**, under R-14 (`outflow + release + fee ≤ inflow`, checked before any write). An award's fee **MUST count against `MONTHLY_COMMITMENT_CAP`**; ⛔ **a stage sync's, a stage release's and (D-829 A2, Story 17.14, amending D-205's ruling that it was capped) a cancellation's fee MUST NOT** (a sync's and a release's spend a worker's already-set-aside money, §5.2a; a cancel must not be blockable by a thief at the cap, DR-4); R-14 still bounds them. `[DECIDED; code: Story 9.11]` An item whose city cannot pay its fee **MUST** be refused, as
   the block's fault. ⛔ **The worker MUST NOT pay anything to receive a payout.** A fee is the cost of *acting*,
   not decay for *holding*: ⛔ **treasuries still never decay (D-45).**
10. ⛔ **Expiry is LAZY (D-129, the founder).** There **MUST NOT** be a sweep or a scheduled expiry action (§6.5 stands).
   An award whose expiry epoch has passed **MUST** stop counting against `MONTHLY_COMMITMENT_CAP`, and a stage sync
   or release against it **MUST** be refused. Its row **MUST** be pruned to a 32-byte tombstone of `C` the next time
   a block touches its city, so `C` can never be re-used (as item 6). A settled award is pruned the same way.
   ⛔ **A tombstone MUST be dropped once its award's expiry has passed (D-134, the founder, option b)**, by the same predicate
   that refuses registration; from then on that `C` can never pay again (item 1). Dropping is **global, oldest expiry first,
   in every block, and not tied to a touch**, inside the same `MAX_PRUNE_PER_BLOCK`; it changes no counter and no cap
   (storage reclamation, not an expiry action). Pruning
   is deterministic and part of the block's state transition. A city is TOUCHED by any credit to its counters in
   a block (a payment's demurrage, the Foundation's spill), ⛔ **and by any Mechanism 3 item of its own in the block
   (an award, a stage action or a cancellation): the block prunes that city's candidates BEFORE it judges that
   city's items, so a city that acts regains the cap its expired awards held before its new items are counted**
   (D-132, the founder, option 1; DW-350). A Mechanism 1 deposit is not a touch: it is derived by formula and never written
   to a counter. At most `MAX_PRUNE_PER_BLOCK` rows are pruned per block, oldest expiry first (⛔ **Story 17.13: awards a re-key voided (item 11) go first, then the rest in that order**). The limits are in §2
   (D-130). ⛔ **The epoch's cap snapshot is taken BEFORE any lazy prune (D-829 A1, DR-21; Story 17.13 states what the code does, it changes no rule):** a city's epoch opens, and its `epoch_cap` is frozen from `available`, before the touch prunes its expired awards, so an expired award nobody has pruned still shrinks the next epoch's cap; pruning frees `available` (R-14) for the items judged in that block, but it does not recompute the frozen `epoch_cap` and never lowers `claimed_in_epoch`.
    ✅ **Story 9.1's reading, confirmed by D-132 (founder, 2026-10-19) except where amended above:** *oldest expiry first* (after the voided awards of item 11, Story 17.13) orders the candidates of ALL the block's touched cities
    together (ties by city id, then `C`); a *candidate* is a settled row, or an unsettled row whose expiry epoch is below the block's epoch; a
    touched city with nothing credited and no item of its own is not touched; a Mechanism 1 deposit is NOT a touch (it is derived by formula from the epoch and never written to a counter); pruning runs after the block's credits and before its items; and an
    expired award stops counting against the cap **when it is pruned** (its remainder disencumbers then), not before. ⛔ D-132's option 1 makes this reading meet the item's MUST: a city's own item touches it, so the prune, and the cap relief, come before the item is judged.

11. ⛔ **The city re-key (D-812, the founder, 2026-11-14; D-814; Story 16.24).** `[CANDIDATE]`; nothing clears I-9. A lost or stolen city key MAY be replaced after genesis, by an item that **two different keys** sign. The chain checks arithmetic and signatures, never that a reason is true (publicity is the control, D-215).
    - **The batch** is `CityRekeyBatch { not_after_epoch, reason_code, reason_text, entries, foundation_signatures, founder_signatures }`; each entry is `(city, new_key, revision)` (72 bytes on the wire: the new key is the 64-byte hybrid key of §1.5, Story 23.3). It is an item of the Foundation's fifth body list (§3 item 9; tag `0x02`; ⛔ **0 bytes a block when no re-key is made**). Wire (little-endian, the term items' convention):
      `tag 1 ‖ not_after_epoch 4 ‖ reason_code 2 ‖ reason_len 2 ‖ reason ‖ n 2 ‖ n × (city 4 ‖ new_key 64 ‖ revision 4) ‖ f 1 ‖ f × (index 4 ‖ sig 7 920) ‖ k 1 ‖ k × (index 4 ‖ sig 7 920)`, `f` the Foundation's hybrid signatures (§1.5, at most `MAX_FOUNDATION_SIGNATURES`) and `k` the founder's: `k` MUST be exactly 1 (D-846; one founder key, D-801).
      A single re-key under 1-of-1 sets is `15 933 + r` bytes (`r` the reason's length); each further city is 72 bytes; a full batch of `REKEY_BATCH_MAX_ENTRIES` is at most 24 685 bytes with one Foundation signature and 32 609 with two. The whole roster is 239 batches (5 836 826 bytes with one-byte reasons, the shortest the form rules allow, to 5 897 771 with the longest, about 5.8 to 5.9 MB, under 1-of-1 sets; the fee `FEE_PRICE_PER_BYTE` × those bytes, about 5.2 to 5.3 AGC, from the Foundation's balance; 239 blocks at the Mechanism 3 floor).
    - **Form (no state, no signature, checked first):** `n` from 1 to `REKEY_BATCH_MAX_ENTRIES`; entries strictly ascending by city, each below `CITY_ID_BOUND`; the wire at most `REKEY_ITEM_MAX_BYTES`; the reason non-blank readable text of at most `REMOVAL_REASON_MAX_BYTES` (the predicates of §6.6 item 6); at most `REKEY_ITEMS_PER_BLOCK` batches in a block and no city twice in one block; the batches after any seal and chunk (`RekeyNotLast`). `not_after_epoch` must be at least the block's epoch and at most the block's epoch `+ REKEY_VALID_EPOCHS` (`RekeyExpired`; judged with the state, the epoch being the block's).
    - **The two tags and the one body.** The Foundation's signer set (D-210, at its threshold) signs under `AGC/v1/rekey-foundation`; the founder checkpoint set (D-801, at its threshold) signs under `AGC/v1/rekey-founder`. Both sign the SAME body: `D_x = SHA-256(P(tag_x) ‖ not_after_epoch ‖ reason_code ‖ reason_len ‖ reason_text ‖ n ‖ n × (city ‖ new_key ‖ revision))`, `P` the chain prefix of §1.2 (D-212), every integer big-endian (`u32` the epoch, the city and the revision; `u16` the rest). The signatures are not in it. The two tags are distinct from `AGC/v1/term-seal`, `AGC-FOUNDER-CHECKPOINT-V1`, `AGC/v1/award`, `AGC/v1/cancel` and every other tag, so a checkpoint signature can never be a re-key signature, nor the reverse. §11 T32 and T33 pin both digests.
    - **Two keys, kept apart, enforced.** Each half is judged by the one signature rule (indices strictly increasing and in range, every signature valid, at least the threshold; the Foundation half through the hybrid scheme of §1.5, at most `MAX_FOUNDATION_SIGNATURES`) over its own set: the Foundation half over the stored signer set, the founder half over the founder key set of the network, through the same hybrid scheme, with exactly one signature (so a founder threshold above 1 can sign no re-key and is refused) (on LocalNet only under the `localnet-checkpoint-signer` build feature; a placeholder signer or founder key verifies nothing; with either missing a LocalNet re-key is refused, never accepted). A batch whose Foundation half and founder half are signed by keys that share EITHER 32-byte half is refused (`RekeySameKeyBothRoles`) even though each signature verifies under its own tag. ⛔ **The founder key's re-key role survives checkpoint retirement** (D-814 §1 (b)); losing the founder key and its backup ends re-keying of every city for good.
    - **Signatures first (I-10), then the state.** After the epoch window, and before anything is read from the store, the two signature halves and the two-roles rule are judged (each is a pure function of the batch), so a junk batch is refused in one failed verification and not after a roster read per entry. The order inside that step (Stories 23.4 and 23.5): the Foundation half's cheap checks (count, indices, every Ed25519 half, threshold), then the founder half's, then the Foundation half's SLH-DSA halves, then the founder's, then the two roles: no SLH-DSA half is computed while any Ed25519 half in the batch is bad. Every refusal is the block's fault; only which name a batch wrong in several ways gets depends on this order.
    - **State, in this order, per entry:** the city is on the live roster at the block's epoch (`RekeyCityNotOnRoster`, `CityNotYetAdmitted`) and not removed (`RekeyCityRemoved`: the WHOLE batch is refused); its `revision` is EXACTLY the city's latest + 1 (the genesis or added key is revision 0, so the first re-key is 1; `RekeyRevisionNotNext`: the whole batch is refused for any other value, a replayed, older, skipped-ahead or `u32::MAX` one alike, and a city whose latest is `u32::MAX` can never be re-keyed again; D-825 §2, Story 16.39: nobody can jump ahead, so the other key pair can always seal the next revision and a both-keys theft is a stalemate, not a takeover; a batch's entries are strictly ascending by city, so a city is named once per batch, and a pending re-key is replaced by the next revision, which restarts its clock); the new key is a usable point (`RekeyKeyUnusable`) and distinct (`RekeyKeyNotDistinct`) from every genesis key, every added key, every key any re-key ever named, the Foundation's signers, the founder keys and every other entry of the batch and the block. ⛔ **A key once used by any city, signer or earlier re-key is never assigned again** (D-814 §1 (f)), not even to its own city, and a later term decision's addition may not take it (`AddKeyNotDistinct`). ⛔ **Distinctness holds inside one block as well as across blocks:** the test reads through the block's own pending rows, so a decision whose completing chunk is in the same block counts, and a re-key later in that block to one of its Add keys is refused `RekeyKeyNotDistinct` as the block's fault (Jean's J1; a block `[completing chunk, re-key to its Add key]` would otherwise leave a decision that fails its own re-judgement). The fee (`FEE_PRICE_PER_BYTE` × the wire size, from the Foundation's balance, as every term item's) is judged FIRST for every term item, before everything above, so `ExceedsBalance` precedes the epoch window and the signatures; the order of this list names the checks and never changes validity.
    - **Timing.** A re-key sealed in epoch `e` takes effect at epoch `e + REKEY_DELAY_EPOCHS`. One pending re-key per city: a second batch sealed before that epoch REPLACES the first (it must name the next revision, latest + 1) and restarts the clock; the replaced key is never in force and stays reserved. A batch sealed AT epoch `e + REKEY_DELAY_EPOCHS` is a new re-key (the first is already in force). A removed city (§3 item 8) cannot be re-keyed.
    - **The freeze (from the block AFTER the seal, D-814 §1 (c)).** While a re-key is pending, a new award, a first sync, a sync, a release and a cancellation under that city are each refused `CityKeyBeingReplaced`; an item for the city in the seal's own block stands (body order: awards, stage actions and cancellations apply before the fifth list). Payments naming the city still credit it, and its expired awards are still pruned.
    - **The void (at the switch).** From the first block of epoch `e + REKEY_DELAY_EPOCHS` an award registered under an older key revision is VOIDED: a sync, release or cancellation naming it is refused (ordinarily as "no live award", because a touched city's void award is pruned BEFORE its items are judged, item 10; as `AwardVoided` when the prune budget left a void row; a cancellation by the old key fails its signature); the first valid touch of its city (item 10) prunes it to a tombstone, exactly as an expiry does (⛔ **Story 17.13, DR-12: every voided award is pruned that way WHETHER OR NOT it is the front of the city's stream in expiry order, so a newer, earlier-expiring award registered under the new key hides none; up to `MAX_PRUNE_PER_BLOCK` voided awards go in a block, BEFORE any expired one, and the rest in the following blocks that touch the city; the node finds them by a revision index of its own, which no root or digest covers**): stages already released stand, the unreleased remainder (`encumbered − released`) stops counting against `MONTHLY_COMMITMENT_CAP` and returns to `available`, no coin is burned (D-13), and its `C` is never re-used (D-52). Lazy (D-129): judged when something touches the award, never swept. `MAX_AWARD_EXPIRY_EPOCHS` stays 6, so a voided award is freed at the latest when it is pruned: an expired, unpruned award still holds its remainder until then (item 10), and a city's voided set can be larger than one block's budget (an old stolen key can register at most `MAX_AWARDS_PER_CITY_PER_BLOCK` a block for up to three epochs, so up to about 259,000 awards, pruned `MAX_PRUNE_PER_BLOCK` a touched block, roughly 1,000 blocks); voided awards are pruned before expired ones across ALL the block's touched cities, so one re-keyed city's surplus can delay another city's expired prunes for that long (DW-1221, DW-1222: Heiko's read of Story 17.13). A removal's encumbrance test (§3 item 8) counts a voided award as zero.
    - **A pure function of the store.** The key in force for a city at an epoch is its genesis key (or the key of the decision that added it) overlaid by the re-keys sealed (`phase1_math::rekey`: `CityKeyRecord::{apply, key_at, revision_at, pending_at}`); nothing is applied at the switch, and a rewind that un-seals a re-key un-switches it. The genesis key table is never rewritten. §11 T34 pins a record's walk. An item's signature is judged under the key in force at the block's epoch, read from the state the block extends.
    - ⛔ **What the two keys TOGETHER can do (stated plainly, D-67's rule; Jean's J3).** The Foundation signer and the founder key together can replace ANY city's key with a key the holder of both controls; three epochs later that holder signs awards against that city's treasury, under the same plain 10 % monthly commitment cap as any signer (G5, item 8: whoever signs can pay itself from that treasury). The same pair can freeze and void any city repeatedly: a replacement restarts the three-epoch clock (a re-key per epoch keeps a city frozen), costs one batch fee, and every open award of that city is voided at each switch. "Moves no coin directly" is exact; "can never spend" is NOT, once both keys act together. A stolen founder key ALONE still cannot move money, and a stolen Foundation key alone cannot re-key at all. What bounds the pair: every batch, its reason and its entries are public on the chain with `REKEY_DELAY_EPOCHS` epochs of notice before it takes effect (a watcher sees it, and the old key stays in force until then, so a legitimate owner can object or hold a replacement), what an abuse can take is bounded by the 10 % cap and by the awards' own expiry, and **control of both keys is control of the cities, so the control is public notice and custody, not the chain.** The pool holds at most `LANE_MAX_REKEY` (8, two blocks of a drain) pending batches (I-10, `agc_service/item_lane.rs`); it is a pool bound, not a validity rule.
    - ⛔ **What a re-key does NOT touch:** Mechanism 1 accrual, Mechanism 2 credits, the Foundation's spill, a city's removal rule, any other city's key, the payment circuit and its verification key, the Foundation signer set, and the founder checkpoint door.
    - **Public (§8):** every batch's reason and entries (city, new key, revision), and each city's key record.
    - ⭐ **The re-key reserve is a TEMPLATE rule, not a validity rule (Story 17.16, D-829 A3, DW-1043):** while a batch waits in a node's pool, its block template chooses the term and re-key items first, from the whole `M3_BLOCK_SHARE` budget, before awards and stage items (ordinary and Foundation payments also get only the room left, and a Foundation payment that would leave no balance for the re-key's fee is left out), but a block that leaves the batch out is valid (a miner may ignore the rule, as it may censor anything), and a thief of city keys cannot fill the reserve, because only term and re-key items enter it: a seal or chunk needs the Foundation's signature and a re-key needs two different keys' (I-10).

## 6. Mechanism 4 — the Foundation

**Intent.** Fund the work that propagates AGC, pay the people who do it, and in future convene a UN-like council.

⛔ **The Foundation is NOT a city and NOT a treasury** (D-66 §18). It is **not** on the roster, has **no** zone,
receives **no** Mechanism 1 deposit, ⛔ **MUST NOT appear in its own permutation**, and
⛔ **`MONTHLY_COMMITMENT_CAP` MUST NOT be applied to it** — that is a city rule.
⭐ **A city's single key is made safe by a CAP; the Foundation's single key is made safe by BEING WATCHED.**

### 6.1 Form

1. A **named account in consensus state** holding a ⛔ **plaintext** balance — **not** a note commitment.
2. Authority is a **threshold signer set** `{signers, threshold}`, written **once at genesis**, ⛔ **MUST NOT be
   rewritable by a block**, at `FOUNDATION_SIGNER_THRESHOLD`. ⛔ **m-of-n MUST be representable in the format** so a
   future council is a configuration change and **not** a fork.
   ⛔ **Every signer key is a 64-byte hybrid key** (§1.5, D-844, Story 23.4), stored as `threshold 4 ‖ count 4 ‖ count × 64`
   (the two integers big-endian). At most `MAX_SIGNERS` keys, each admitted by §1.5's key rule, no 32-byte half used twice,
   and a threshold of at most `MAX_FOUNDATION_SIGNATURES`.
   ⛔ **On MainNet and TestNet only the Ed25519 half is a real key until Story 23.8:** the SLH-DSA half of every network's
   compiled signer is the placeholder `SHA-256("AGC/v1/placeholder-foundation-slh" ‖ network byte)`, a public hash for which
   nobody holds a secret, so **no Foundation signature verifies there until the real half replaces it.**
   ⛔ **On LocalNet alone (D-206)** the signer is a 1-of-1 key with published, worthless seeds (the Ed25519 seed
   `AGC-LOCALNET-WORTHLESS-FDN-KEY-1`; the SLH-DSA seed material the first 48 bytes of
   `SHA-512("AGC/v1/localnet-foundation-slh" ‖ 1 as u32 LE)`), compiled only under a
   Cargo feature that no release profile enables; under that feature any other network MUST refuse to start. On
   MainNet the key is the founder's real key (DW-500, D-210: `Public_keys/id_ed25519_foundationKey.pub`, 1-of-1); TestNet has its own key (D-212: `Public_keys/Testnet_Keys/testnet_foundation_key.pub`; ruled, and the node takes it when Story 8.8 builds it); on any other network it is the genesis placeholder. m-of-n is proved by a unit
   test, not a live run.

### 6.2 Mint

⛔ **`FOUNDATION_MINT` MUST be credited whenever `epoch % EPOCHS_PER_YEAR == 0`, beginning at epoch 0**, and
⛔ **MUST NOT be credited in any other epoch.** The mint ⛔ **MUST happen before that epoch's decay.**
⛔ **No pro-rata, no calendar, no first-year special case** (D-70).
⛔ **It MUST NOT enter `already_generated_coins`** (D-69) — so the block reward is **byte-identical with and without
the Foundation**, and ⭐ **R-23 holds: miners keep 100 % of what they mine.**
⚠️ **It is minted unconditionally**, unlike Mechanism 1 — the spill needs a balance to take a share of.

### 6.3 Decay

`owed = balance − floor(balance × DEMURRAGE_NUM / DEMURRAGE_DEN)`, applied **every epoch**.
⭐ **The Foundation settles every epoch, so `n` is always 1** and a repeated one-step floor **is** exactly the frozen
table's meaning. ⛔ **No new arithmetic, and `k_table.bin` MUST NOT be touched.**

### 6.4 Spill

1. The epoch's cities are permutation positions ⛔ **`(epoch × FOUNDATION_SPILL_CITIES + i) mod CITY_COUNT`, for
   `i` in `0 .. FOUNDATION_SPILL_CITIES − 1` — a CIRCULAR walk.**
   ⛔ **`CITY_COUNT` is NOT divisible by `FOUNDATION_SPILL_CITIES`** (94.71; 28 414 = 94 × 300 + 214), so ⛔ **a non-circular walk would end
   a lap with a short group of 214 cities, and a short group MUST NEVER occur** — fewer cities would each receive
   **more**, breaking §6.4.2.
2. ⛔ **Each selected city MUST receive exactly `floor(owed / FOUNDATION_SPILL_CITIES)`** — an **equal** split
   (D-66 F4), with ⛔ **no zone weighting.**
3. ⛔ **The remainder (`0 .. FOUNDATION_SPILL_CITIES − 1` base units) MUST remain with the Foundation** and continues
   to decay (D-66 F10). ⛔ **No rule MAY create value that rounding did not take.**
4. The permutation is **frozen before genesis**, hash-pinned as `k_table.bin` and the roster are, and
   ⛔ **MUST be derived by Fisher–Yates from a domain-separated hash of the frozen roster file** — ⭐ **so that
   nobody chooses the shuffle.** ⛔ **Randomness MUST NOT be used:** any value a miner influences, a block hash above
   all, makes the selection **miner-chosen**, and a seat is worth ≈856.50 AGC at steady state.
5. Every city is selected ⛔ **exactly once per lap**, and the walk returns to position 0 after **14 207 epochs = 150
   laps** (`gcd(28 414, 300) = 2`, and 28 414 / 2 = 14 207; asserted by `reference/phase1-math/tests/permutation.rs`).

### 6.5 ⛔ The epoch boundary — the ONLY scheduled consensus action in AGC

1. At the block where `height % AGC_BLOCKS_PER_EPOCH == 0` (§2; `EPOCH_BLOCKS` on mainnet): mint if due (§6.2), decay (§6.3), credit the epoch's cities
   (§6.4) — ⛔ **all inside that block's single atomic batch** (§5.2z).
2. ⛔ **The whole effect MUST be undone on rewind**, correct across `MAX_REWIND_DEPTH` (1 440), with a before-image
   journal. ⛔ **A reorg MUST NOT double-credit any city.**
3. ⛔ **Cost MUST be `O(FOUNDATION_SPILL_CITIES + 1)` = 301 writes per epoch, a number fixed in the design.**
   ✅ **I-10 holds: nobody can make 301 grow.** ⚠️ **This is the named, bounded exception to §4.2** — 301 writes is
   not a set walk, and ⛔ **nothing walks the notes or the treasuries.**

### 6.6 Paying a person

1. The public balance **decrements** and a **note is created** for the recipient — ⭐ reusing Mechanism 3's payout
   path. ⛔ **A payment MUST NOT mint; total supply MUST be unchanged.**
2. ⛔ **MUST be authorised by the threshold signer set and by nothing else.**
3. ⛔ **The Foundation MUST NOT pay more than it holds**, checked before any write. ⚠️ **`MONTHLY_COMMITMENT_CAP`
   does NOT apply.**
4. ⛔ **Every payment MUST carry a stated purpose**, bounded in length and counted in the fee.
   ⛔ **The purpose MUST describe THE WORK AND MUST NOT NAME A PERSON** — **I-2: AGC has no identity layer, anywhere,
   and must never acquire one.** ⚠️ **Consensus cannot enforce prose, so this is a documented obligation on the
   director; it is stated here because publicity is the control that makes a single key survivable, and a payment
   that says nothing cannot be checked by anyone.**
   ⭐ **For the director, in one sentence (D-68, I-2): the purpose names the WORK, never a person** — write *"Lagos
   translation of the wallet guide"*, never *"paid <name> for the Lagos translation"*. A name written here is in
   consensus state forever. ⚠️ **No validity rule and no test covers this; it is the director's obligation.**
5. **Authorisation (Story 8.5).** A payment carries `seq, amount, pk, tag_field, purpose, fee` and `(signer index,
   hybrid signature)` pairs (§1.5: 4 + 7 920 bytes each, Story 23.4; at most `MAX_FOUNDATION_SIGNATURES`) over `SHA-256(P("AGC/v1/foundation-payment") ‖ seq ‖ amount ‖ pk ‖ tag_field ‖ purpose_len ‖
   purpose ‖ fee ‖ expiry_height)`, where `P` is §1.2's chain prefix (D-212), `seq`, `amount`, `fee` and `expiry_height`
   are 8-byte big-endian integers, `pk` and `tag_field` are their 32 bytes, and `purpose_len` is the purpose's byte length
   as a 2-byte big-endian integer. ⛔ **`expiry_height` (D-213, Story 12.9):** a payment MUST be refused (`Expired`) in any
   block whose height is at or past it, so two signatures for one `seq` cannot both stay mineable forever, and ⛔ **(Story 17.19, D-829 A5, DW-566)** in any block whose height plus `FOUNDATION_PAYMENT_MAX_EXPIRY_BLOCKS` (§2) is below it (`ExpiryTooFar`: the heights at which a payment is mineable are a window of at most that many blocks, 7 days at the 60 s target, that ENDS at `expiry_height`; it is not counted from signing, so one signed further ahead is dormant until the chain comes within the window, while its `seq` is unused; a template and the pool lane never offer or keep an expired one). It costs
   8 bytes per payment, at most 1 a block (`FOUNDATION_MAX_PAYMENTS_PER_BLOCK`), and one integer comparison. Indices MUST be strictly increasing and in range, every signature MUST verify (both halves, §1.5), and their count MUST
   be at least `FOUNDATION_SIGNER_THRESHOLD` and at most `MAX_FOUNDATION_SIGNATURES`; any invalid one rejects the payment.
   ⛔ **Every entry's Ed25519 half MUST be checked before any SLH-DSA half is computed** (Story 23.4; an order of work, not of
   validity), here, in a term seal and in a re-key's Foundation half. The digest does not cover the signatures and hybrid
   signing is hedged, so one payment has many valid signatures: `seq` (a seal's `revision`) is what applies it once, and no
   second signature makes a second payment or a second charge (D-844 item 7). `seq` MUST equal the number of payments
   made so far (a replay, a skip or a duplicate is rejected by name).
6. **The purpose (Story 8.5).** MUST be at most `FOUNDATION_PURPOSE_MAX_BYTES` (§2) (`PurposeTooLong`); MUST be valid
   UTF-8 and MUST NOT contain a control character (U+0000–U+001F, U+007F–U+009F), a line or paragraph separator
   (U+2028, U+2029), a bidi control (U+061C, U+200E, U+200F, U+202A–U+202E, U+2066–U+2069) or an interlinear
   annotation control (U+FFF9–U+FFFB) (`PurposeNotText`); and MUST contain at least one character that is NOT blank
   (`PurposeMissing`), where *blank* is ASCII space and ASCII punctuation, and U+00A0, U+00AD, U+034F, U+115F, U+1160,
   U+1680, U+17B4, U+17B5, U+180B–U+180F, U+2000–U+200D, U+202F, U+205F–U+2064, U+2800, U+3000, U+3164, U+FE00–U+FE0F,
   U+FEFF, U+FFA0, U+1D173–U+1D17A, U+E0000–U+E007F, U+E0100–U+E01EF.
   ⛔ **These are fixed code-point lists, frozen at genesis, and MUST NOT be replaced by a Unicode property** (alphabetic,
   control, whitespace): those change with the Unicode version a toolchain ships, so a toolchain upgrade would change
   which payments are valid — a fork. Any other character (an ASCII letter or digit, any other script) states something.
   It is counted in the fee: `fee ≥ FEE_PRICE_PER_BYTE × wire size`, where the wire size is `68 + 32 + purpose_len +
   7 924 × signatures` bytes (`seq` 8, `amount` 8, `pk` 32, `purpose_len` 2, `fee` 8, `expiry_height` 8 (Story 12.9), a 2-byte signature count, the 32-byte
   `tag_field`, the purpose, and 4 + 7 920 bytes per signature; Story 23.4: it was 4 + 64, so a one-signature payment grew by 7 856 bytes and the largest, with a
   256-byte purpose and two signatures, is 16 204 bytes), so nobody enlarges a block for free (I-10) (`FeeBelowFloor`). A payment's wire size is part of the block's
   weight wherever weight is used (the byte cap, the width penalty, the width windows, the chain record). A payment's
   amount MUST be at least `MIN_FOUNDATION_PAYMENT` (§2; `BelowMinimum`, which replaced the old not-zero rule, `ZeroAmount`, in Story 8.7d, D-206) and its `pk` MUST be a canonical field element (`RecipientNotCanonical`).
   It is recorded in consensus state beside the amount, the fee and the height, so *"the Foundation is watched"* can be checked.
7. **The note and the order (Story 8.5).** The chain DERIVES the recipient's note from the public amount (never taking a
   commitment from the sender): `H(TAG_NOTE, pk, amount, r, stamp)` with `r = H(AGC/v1/foundation-note, seq)` and `stamp`
   the payment's epoch, appended after the block's own payment leaves. ⚠️ `pk`, `amount` and `r` are all public, so
   the note is linkable to `pk`, and its later spend is linkable to the note by the public `(owed, age)` join whenever it is made at age ≥ 1 (D-204 P-4; D-203 W-2: sweep at age 0; ⭐ since the cutover (Story 24.7a, 2026-12-09) the age is private and the join runs on `owed` alone: weaker, not gone (`mechanisms.md` §4 item 3's note; derived, not measured on real traffic)): the recipient SHOULD give a **fresh `pk` for
   every payment**, never a reusable one, as a miner should for a coinbase (D-54's output side; guidance, not consensus). The fee joins the block's fees (it reaches the
   miner). In an epoch-boundary block the boundary (§6.5) settles FIRST, then the payments in `seq` order, in one batch:
   a payment can spend what the mint just added. All of a block's payments are judged together against a running
   balance, before any write.
   📐 **Dated note, 2026-11-28 (Story 22.6, D-836) `[CANDIDATE]`:** *"sweep at age 0"* above, and *"unless made at age 0"* in section 8, cover one hop only (finding L2 of the AGC-17 report, named in section 8; derived from the code, not
   measured). A spend at age 0 publishes `owed = 0`, so the join does not reach the note it spends. Its output is another
   matter: spend a public amount `A` alone, at age 0, with no change, as the stock wallet's sweep does
   (`wallet/src/plonk_pay.rs`, `build_core`, `Plan::Sweep`: the output is `A - owed - fee`, the change 0, the fee a
   constant), and an observer can work out the new note's amount from `A`. When that note is next spent at age ≥ 1, its
   `(owed, age)` is matched the same way, without the observer having to find the age-0 spend. In that case the age-0 spend
   delays the link by one payment; it does not remove it (Story 22.13). 📐 **Story 24.7a, 2026-12-09:** the `(owed, age)` of this paragraph is `owed` alone since the cutover: the age is private. For a note whose amount and creation epoch are public the `owed` of its later spend is still computable, so the match is still a test, but `owed` alone collides more than the pair did; a spend at age 0 still publishes `owed = 0`. The stock wallet's `sweep` takes award (release) notes only,
   and it has no command made for giving a Foundation payee a fresh key (Story 22.12). No rule changes.
8. ⭐ **The carrier (Story 8.7d, D-206).** Foundation payments are the **fourth body list**, after the cancellations, with
   one `u32` count on the wire and one root under `agc_body.foundation` appended to `body_root` (`design.md` §2.6); their
   weight is a term of `encoded_len`. ⛔ **The order across a block's effects is a consensus rule: the epoch boundary
   settles, then awards, stage actions, cancellations, then Foundation payments in `seq` order.** A block MUST carry at most
   `FOUNDATION_MAX_PAYMENTS_PER_BLOCK` (§2) and each payment's `amount` MUST be at least `MIN_FOUNDATION_PAYMENT`. In a
   node's pool a Foundation payment is kind 5 of `submit_agc_item`, has its own quota, is checked against `seq` at
   admission, and is placed in a template AFTER every ordinary payment that fits: ⛔ it never delays or evicts one.
   ⚠️ *Superseded (was: not yet reachable, Story 8.5):* until Story 2.6d carries payments in the block body there was **no production
   route** to a Foundation payment; the path was exercised through a test-only entry point. The public re-addition audit
   (`audit_city_counters`) replays the boundaries AND the payments, the latter from their records in state (height,
   amount, fee, purpose), because payments are not yet in the block body.

---

## 7. Supply

⛔ **THREE mechanisms create coins; one moves them.**

| stream | creates coins? | in `already_generated_coins`? |
|---|---|---|
| the miner's block reward | ✅ | ⛔ **yes — it is the only one** |
| **Mechanism 1**, at payout | ✅ | ⛔ **no** |
| **Mechanism 4**, at the year boundary | ✅ | ⛔ **no** |
| **Mechanism 2** | ⛔ no — it moves value from holders to cities | — |
| **Mechanism 3** | ⛔ no — it releases what Mechanism 1 mints | — |

**From year 23: about 397 M AGC a year** (397.41 M) — 157.68 M miners (300 AGC × 525 600 blocks), up to 236.73 M cities, 3 M Foundation — **for as long as the genesis schedule holds, which is for ever unless the Foundation decides otherwise at a term boundary (D-208)**; the 236.73 M is the ceiling (`CITY_ACCRUAL_CEILING`, §2; 229.84 M under D-809, 289.1 M under D-806, 307.9 M before it), and `economy.md` §8 shows the default.
⚠️ **Total issuance exceeds `MONEY_SUPPLY` by design**, because that constant bounds **the block-reward curve**, not
AGC's total issuance. ⛔ **R-21's archived text ("two mechanisms create supply") is SUPERSEDED and reads unamended in
`archive/eras/monero/` forever.**

---

## 8. What is public

| per spend | the Foundation |
|---|---|
| the chosen city · `owed` · the note's `age` · the fee | ⛔ **its whole balance** · every payment's **amount and time** · every payment's **purpose** · the epoch's 300 cities |

📐 **Dated note, 2026-12-08 (Story 24.7c, D-909; updated Story 24.7a, 2026-12-09, the cutover has landed) `[CANDIDATE]`:** the left column above is what a spend published BEFORE the cutover; its "the note's `age`" is struck since Story 24.7a. The note's
`age` is private, so the age has left this column; the note-tree root, the epoch, the city, `owed`, the fee, the nullifier (then over `r` too),
both output commitments, both ciphertexts and view tags, the trailer flag and trailer, and a two-input spend's second `(city, owed)` stay public (§4 item 3's
note). Fewer links are expected as traffic grows, not none.

**Private in both:** ⭐ **the people paid.** A payment reveals **an amount and a time, never a recipient.**

📐 **Dated note, 2026-11-28 (Story 22.6, D-836) `[CANDIDATE]`:** *"never a recipient"* is false for a Foundation payee who gave the key of their
address. The payment publishes the recipient's `pk` (§6.6 item 7), and an address carries that `pk`
(`wallet/src/enc.rs`, `Address`), so anyone who was ever given the address can list the Foundation payments made to it
(finding L4; the same holds for the blocks that person mined; finding numbers L1 to L23 are those of
an internal security record (not published)). With a `pk` that was never shown with a name, the payment
by itself names nobody; what the note's later spend gives away is said in §6.6 item 7 and below. Story 22.12.

**Mechanism 3 (the staged payout), what a block publishes** (D-204 P-10; the item encodings are `blocks/agc_block/items.rs`):
**an award:** its `code`, `city`, `total`, `expiry_epoch`, `C` and schedule; **a sync:** `C`, `K₁` and the **`payee`** (the key a release pays);
**each release:** `C`, `k_i` and `bps`, plus the height and `due` epoch the chain records it at; **a cancel:** `code`, `city`, `C`; **a city re-key (§5 item 11):** its `reason_code` and `reason_text`, `not_after_epoch`, every entry's `(city, new_key, revision)` and both signature sets. The release **note's
opening is public** (`pk`, `amount`, `r`, `stamp`), so a release is **linkable to the note it creates**, and the note's later spend is linkable by the
`(owed, age)` join unless made at age 0 (📐 **Story 24.7a, 2026-12-09**: since the cutover (Story 24.7a, 2026-12-09) the age is private and the join runs on `owed` alone: weaker, not gone (`mechanisms.md` §4 item 3's note; derived, not measured on real traffic)). ⚠️ So "never a recipient" holds for a **payment**, **not** for a release (D-203 option A, D-205: the guarantee
is onward unlinkability, carried by the wallet obligations W-1..W-3, Story 9.13).

📐 **Dated note, 2026-11-28 (Story 22.6, D-836) `[CANDIDATE]`:** that *"onward unlinkability"* is weaker than the words say (finding L2; derived from
the code, not measured). A release's amount is public, and the sweep (W-2) sends it alone, at age 0, with zero change,
less a constant fee. So the swept note's amount can be worked out, and its next spend at age ≥ 1 is matched by
`(owed, age)` (since Story 24.7a, 2026-12-09, on `owed` alone: the age is private). *"Unless made at age 0"* therefore protects the sweep itself and **delays the link by one payment**; it
does not break it. The paragraph above also says that *"never a recipient"* holds for a payment; the note on *"Private in both"* limits that too: it does not hold for a Foundation payee who gave the key of their address. A release made too late in an epoch to be swept in that epoch cannot be swept at age 0 at all
(finding L3), and its sweep is then matched directly. Story 22.13 measures this and the room chooses what follows
(D-837 item 7). No rule changes.

⚠️ **The Foundation's balance is public because consensus CANNOT compute a share of a balance it cannot see** — coins
are commitments, so automatic settlement **requires** a public balance. There is no third option.
⛔ **Foundation payments MUST BE EXCLUDED from any anonymity-set measurement** (D-76 §3): a payment whose amount is
public offers cover to nothing.

---

## 9. Invariants that bind these mechanisms

| | |
|---|---|
| **I-2** | no identity layer, anywhere — ⛔ **see §6.6.4** |
| **I-4** | ⛔ **narrowed (D-71): USER wallets, not INSTITUTIONAL accounts.** The Foundation's account is a persistent public identifier by design |
| **I-5** | one city's value never becomes another's |
| **I-6** | the treasury is keyless — the city's key **authorises, never custodies** |
| **I-7** | ⛔ **amended (D-54):** the counters are public **by necessity**; what is owed is on the **output** side |
| **I-8** | founder checkpoints **vouch for history and MUST NOT move money** |
| **I-9** | ⛔ **external audit before mainnet. UNDELEGABLE** (D-64 §1) — ⛔ **no internal review satisfies it** |
| **I-10** | node cost grows **only** with real use — ⛔ **see §6.5.3** |
| **R-14** | sufficiency is an integer comparison, checked **before** any write |
| **R-23** | ⛔ **miners keep 100 % of what they mine** — ⛔ **see §6.2** |
| **R-24** | **equal division, never ranking** — ⚠️ **satisfied on AMOUNT within an epoch** (every city in a group receives the same sum; **cumulative** receipts differ by position: 7.6× after the first lap, 1.74× after three, 1.11× after 100 years on D-808's 28 414 cities (7.6×, 1.75× and 1.11× on D-806's 28 536; 9×, 1.70× and 1.13× on the 34 100-city roster), D-205 / E-4, the founder re-confirmed). The permutation order imposes a timing spread of up to one lap (**7.89 years**; 7.93 years under D-806, 9.47 years before it), reduced 3× by D-74 and **accepted on the record** |
| **NFR4** | ⛔ **one copy of consensus arithmetic** — it lives in `reference/phase1-math` |

---

## 10. Security considerations

1. ⛔ **Selection grinding (closed).** Randomness from miner-influenced bytes is **miner-chosen**. Closed by §6.4.4's
   frozen permutation: **there is nothing to grind.**
2. ⛔ **Shuffle choice (closed).** An author who picks the seed can grind it and nobody could prove it. Closed by
   deriving the permutation from the **frozen roster's own hash**: **there is no seed to pick.** ⚠️ This holds **only while the roster file is byte-frozen**: any roster edit before genesis re-derives the permutation, so one must be committed with its reason **before** the new permutation is computed (D-204 / E-11).
3. ⛔ **Single-key custody (accepted).** Key loss **freezes** the Foundation while it keeps decaying outward; key
   theft drains up to ≈51.4 M AGC indistinguishably. **Mitigation is publicity (§8) plus a threshold format that
   extends without a fork.** ⚠️ **Accepted on the record for the lean MVP.**
4. ⛔ **Identity leakage via the purpose field (open obligation).** See §6.6.4. ⚠️ **Not enforceable by consensus.**
5. ⛔ **Hash-primitive availability.** A non-canonical field input breaks the node's Poseidon2 pipe, and a hasher
   error is treated as a **rejection** — so one bad input would make a node silently reject valid blocks. Closed by a
   canonicality guard **in the primitive** (D-61).
6. ⚠️ **Timing inequality (accepted).** §9's R-24 row.
7. ⛔ **Nothing here is audited (I-9).**

---

## 11. Test vectors and conformance

⛔ **An implementation is conformant only if it reproduces all of these.** The authoritative model is
`reference/phase1-math`; ⛔ **a disagreement means the implementation is wrong, not the model** (NFR4).

| # | input | required output |
|---|---|---|
| T1 | epoch 0 | Foundation balance = **3 000 000 AGC** after the mint, **before** decay |
| T2 | epochs 1…11, 13…23 | ⛔ **no mint** |
| T3 | balance 3 000 000, one epoch | `owed` = **15 000 AGC**; each of 300 cities **50.00 AGC**; remainder **0** |
| T4 | twelve epochs from 3 000 000 | total spill **≈ 175 132 AGC** |
| T5 | epoch 204 (17 years, the time constant) | balance **≈ 30 985 354 AGC** before the next mint (**66 %** of steady state); year-17 spill **≈ 1 920 979 AGC** `[MEASURED, D-204 / E-3]`. The balance reaches **99 %** of ≈ 51 389 932 AGC at about **76 years**, and only then does the annual spill approach 3 000 000 AGC. ⚠️ Until D-204 this row read "~17 years → 51 389 932", which no conforming implementation reproduces; the exact integer vector is pinned in `reference/phase1-math/tests/foundation_conservation.rs` (`epoch_204_balance_and_year_seventeen_spill_are_pinned`: balance 30 985 354 734 691 500 and spill 1 920 979 422 852 900 base units; `ninety_five_percent_at_about_fifty_years_and_ninety_nine_at_about_seventy_six`) (D-204 / DW-527) |
| T6 | `owed` = 299 base units | every city **0**; ⛔ **299 retained** |
| T7 | balance 0 | `owed` = 0; ⛔ **no underflow** |
| T8 | epoch 94 | positions `28 200…28 413` **and** `0…85` — ⛔ **exactly 300 cities, the group WRAPS** (epoch 95 on D-806's 28 536-city roster, epoch 113 on the 34 100-city roster) |
| T9 | any 94.71-epoch lap (28 414 consecutive seats) | ⛔ **every one of the 28 414 cities exactly once** |
| T10 | epochs 0…14 206 | ⛔ **every city exactly 150 times**; position returns to 0 at 14 207 (and not before) |
| T11 | all credits + final balance + remainder | ⛔ **== total minted. EXACTLY.** |
| T12 | the block reward, with and without the Foundation | ⛔ **byte-identical** |
| T13 | one roster byte changed | ⛔ **a different permutation**, and the committed `.sha256` fails |
| T14 | a rewind across an epoch boundary | balance and all 300 counters ⛔ **restored exactly**; no double credit |
| T15 | a reorg replacing a boundary block | the old spill undone, the new applied, ⛔ **no double credit** |
| T16 | an uncapped Z5 city (`agc_per_year` 4 000) at epoch 1 (D-209, Story 9.11) | `available` = **333.33 AGC** = `agc_per_year/12`; `MONTHLY_COMMITMENT_CAP` = **33.33 AGC** (a tenth of `available`; no floor). At `DECISION_TERM_EPOCHS − 1`, at it and after it the cap is the same function of `available` |
| T17 | a city at epoch `DECISION_TERM_EPOCHS`, an award of its cap `+ 1` | ⛔ **refused** (§5 item 5 cap); an award of exactly the cap is accepted. The boundary changes nothing about the cap |
| T18 | a city whose awards have used the WHOLE epoch cap | a stage **sync** and a stage **release** (fee ≤ `available`) are **accepted**, `claimed_in_epoch` **unchanged**; an award's fee is **refused** at the cap, and a cancellation's fee is **accepted** (D-829, `claimed_in_epoch` unchanged); any fee above `available` is refused (R-14) |
| T19 | no decision: a Z2 city (40 000 AGC/yr), admitted at epoch 5, judged at epoch 700 (D-208, Story 10.1) | `entitlement` = `deposit_in` = `floor(695 × 40 000 AGC / 12)` = **2 316 666 666 666 666** base units; the empty schedule changes nothing for any zone, epoch or admission |
| T20 | the same city with a decision for term 1 of `40 000 AGC + 5` base units and for term 2 of `40 000 AGC + 7` (terms 0, 1, 2 overlap 295, 300 and 100 epochs) | ⛔ **one floor of the summed numerators = 2 316 666 666 666 850**; a sum of per-term floors would give 2 316 666 666 666 849 and is **wrong** (D-14: the remainders 4 + 0 + 8 add up to 12). Nothing at an epoch up to term 1's boundary (300) differs from T19 |
| T21 | a decision over the genesis roster: (a) no entries; (b) one uncapped Z5 city raised by 1 base unit; (c) (b) plus one Z1 city removed | (a) total = `CITY_ACCRUAL_CEILING` and accepted; (b) ⛔ **refused, `CeilingExceeded`, total 236 732 605 000 000 001**; (c) ⛔ **refused, `CeilingExceeded`, total 236 732 605 000 000 001**, the same as (b): a city this decision removes counts at its DEFAULT rate (D-215 (iii), Story 10.5), so a removal frees no room in the decision that makes it |
| T22 | a removal for the boundary at epoch 300, sealed at epoch 275, 276, 288, 289; and a city with `encumbered_total` = 10 AGC and `disencumbered_total` = 10 AGC − 1 base unit (D-211) | window **closed, open, open, closed** (the window opens at `300 − REMOVAL_WINDOW_EPOCHS`, its cutoff is `300 − DECISION_NOTICE_EPOCHS`); the removal is **not applicable** (encumbrance ≠ 0, so it is skipped), and is applicable when the two totals are equal |
| T23 | **D-212 (Story 12.1)**, test chain `G` = 32 bytes of `0x11`: the Foundation payment `seq` 7, `amount` 5 000 000 000, `pk` 32×`0x22`, `tag_field` 32×`0x33`, purpose `Lagos translation`, `fee` 123 456, `expiry_height` 1 000 000 | digest = SHA-256(`P("AGC/v1/foundation-payment")` ‖ fields as §6.6 item 5) = **`12e620cb13ce27a7925d882bd31004ff6ecd3e2caafe0a7508ec6f2c06ebdece`**; with `G` = 32×`0x12` the digest is ⛔ **different** |
| T24 | the same `G`: the award `code` 32×`0xC0`, `city` 5, `total` 1 000 000 000 000, `expiry` 40, `C` 32×`0x44`, schedule `[5000, 10000]` | digest = SHA-256(`P("AGC/v1/award")` ‖ code ‖ city ‖ total ‖ expiry ‖ `C` ‖ n ‖ schedule, big-endian) = **`7a45b3534ea6c8424cefb8e1b9f577f8dbf1bbb183c0cc43e8768419cfa3d05d`**; another `G` ⛔ differs |
| T25 | the same `G`: the cancellation of `code` 32×`0xC0`, `city` 5, `C` 32×`0x44` | digest = SHA-256(`P("AGC/v1/cancel")` ‖ code ‖ city ‖ `C`) = **`8d228554d49125c44a0458a6a6376769b55f9091a00c859741feb751f616d5e0`**; another `G` ⛔ differs |
| T26 | the same `G`: the first sync of `C` 32×`0x44`, payee 32×`0x55` | the signed message (raw, 128 bytes) = `P("AGC/v1/award-sync-sig")` ‖ `C` ‖ payee = **`4147432f76312f61776172642d73796e632d7369671111…1111` (tag, then `G`, then 11 zero bytes, then 32×`0x44`, then 32×`0x55`)**; another `G` ⛔ differs |
| T27 | the same `G`: the founder checkpoint at height 1 000, block hash 32×`0x66`, MainNet (network byte `0xA5`) | digest = SHA-256(`P("AGC-FOUNDER-CHECKPOINT-V1")` ‖ `0xA5` ‖ height (8, **little**-endian) ‖ hash) = **`9995c05c89faf5fd834e795a8ae400149d7065474a74f648315557277364db6d`**; another `G` ⛔ differs |
| T28 | any of the five signed for chain `G` and verified on a chain whose genesis is `G'` ≠ `G` (D-212) | ⛔ **refused, by the same name as a bad signature**; verified on `G` it is accepted exactly as before. The model (`reference/phase1-math/tests/chain_binding.rs`) hand-assembles T23-T27 with an independent SHA-256; the node (`chain_storage/chain_binding/tests.rs`) reproduces them byte for byte |
| T29 | **Story 10.2 (D-215)**, test chain `G` = 32×`0x11`: the term seal `boundary_epoch` 300, `revision` 2, `chunk_count` 3, `merkle_root` = T30's root, `total` 307 000 000 000 000 000 (a digest vector only: since D-806 this total exceeds `CITY_ACCRUAL_CEILING` and a real seal carrying it is refused), one removal `(city 7, reason_code 3, "no outflow in the term")` | digest = SHA-256(`P("AGC/v1/term-seal")` ‖ 300 ‖ 2 ‖ 3 ‖ root ‖ total ‖ 1 ‖ 7 ‖ 3 ‖ 22 ‖ text, big-endian) = **`7fc75388e80dcedff7189cc5be8a25a1ec57996c0f195ca18e3a8601537e1eda`**; with `G` = 32×`0x12` it is ⛔ **`318c5c9574fe2d4908c484cfc93d432c81706bdc3ee7f450273340de80c951f2`** |
| T30 | **Story 10.2**, boundary 300, revision 2, 3 chunks: chunk 0 = `[rate(city 0, 100)]`, chunk 1 = `[rate(city 5, 200), add(city 40 000, zone 2, amount 5, key 64×0xA2)]`, chunk 2 = `[rate(city 9, 7)]` | leaves **`68bab31c6e0381d1567ac2ccedd9f2889c7fa07f904e79e6693c920c7917ac9b`**, **`d6b71e16ded0431d2e322641381e682786f56a82bed79d642f491a012eda831d`**, **`259a00c5e9cc2c5fef6715f5866778b290883523a4c9e2c072b2eb4646bdc86c`**; root = node(node(leaf 0, leaf 1), leaf 2) = **`f7b463857f2ce6860f90aadcbb6bb4b646669e731d9b48fbaa2ef8dc26535650`**; chunk 2's path is the one hash `e3db1100965e8ad0f740d5b82064494f7217463d064d03bab249a9492181dcab`; the root of no leaf is `5d4f59dce94b09db5f91a4c419542bf68d80df8d6addd93f57c80788ea876c8b`. Derived by Python's `hashlib`, pinned by `chain_storage/foundation/term/tests.rs`; the block's wire form and `agc_body.term` root by `kat_independent.py` |
| T31 | **Story 1.24 (D-809), re-derived by Story 1.26 (D-843)**: a capped city, an Indian Z3 city (`agc_per_year` 5 276, the Z3 amount 20 000 scaled by India's Rule B factor and rounded down; 9 077 under D-809), admitted at epoch 0, judged at epoch 1 | `deposit_in` = `floor(1 × 5 276 × 10⁹ / 12)` = **439 666 666 666** base units: the city's own rate, multiplied to base units before the one floor, never `ZONE_DEPOSIT[Z3]` |
| T32 | **Story 16.24 (D-812)**, test chain `G` = 32×`0x11`: the re-key batch `not_after_epoch` 12, `reason_code` 3, reason `key lost`, entries `(city 7, key 64×0xA7, revision 1)` and `(city 9, key 64×0xA9, revision 2)` | the Foundation's digest = SHA-256(`P("AGC/v1/rekey-foundation")` ‖ 12 ‖ 3 ‖ 8 ‖ `key lost` ‖ 2 ‖ 7 ‖ key ‖ 1 ‖ 9 ‖ key ‖ 2, big-endian) = **`4766d38c9949533e14d123c64f7afcfbeb626132a1a103f91e73a8b52699dae6`**; with `G` = 32×`0x12` it is ⛔ **`09aad7e64214a3516600ada2369d0bce2b04202656efedf9eeeee1a0f5d1f223`** |
| T33 | the same batch and `G` | the founder's digest, the SAME body under `P("AGC/v1/rekey-founder")` = **`a575a54d3383d3bd8edcc9811740038da7c4847eb4491d5601fce790873d8324`**; with `G` = 32×`0x12` it is ⛔ **`f64b2551dd983a3dfa424d086cbd3223adde23b9b8e0fdc9ee2dd06a28c526a6`**; ⛔ it differs from T32's, so a signature made for one half verifies under the other's digest never |
| T34 | a city whose genesis key is `B`: a re-key sealed in epoch 10 (revision 1, key `K1`), replaced in epoch 12 (revision 2, `K2`), then a new seal in epoch 15 (revision 3, `K3`) | after the seal in 10 and its replacement in 12 (switch 15): epochs 0-14 give key `B`, revision 0, and epochs 10-14 are **pending**; epochs 15 and after give `K2`, revision 2, not pending. After the third seal (switch 18): epochs 15-17 give `K2`, revision 2, **pending**; epochs 18 and after give `K3`, revision 3, not pending. `K1` is never in force (replaced while pending) and stays reserved. The seal in epoch 15 is a NEW re-key, not a replacement: `K2` was already in force |
| T35 | **Story 23.1 (D-844, §1.5)**, published and worthless test seeds: the Ed25519 seed = SHA-256(`AGC/v1/test-hybrid-ed`) (32 B); FIPS 205 key generation's `SK.seed ‖ SK.prf ‖ PK.seed` = the first 48 bytes of SHA-512(`AGC/v1/test-hybrid-slh`) (16 B each) | the 64-byte hybrid public key = **`2dd83746e2f89831a5066d43b2a4a00cecb1ddc7f1acb976d019b1a5a3778daa8c146ed63b72ba8f109c79c19615817bc0e064b1198881c232afbbb74c1993db`** |
| T36 | T35's keys over the 32-byte message `M` = SHA-256(`AGC/v1/test-hybrid-message`), the SLH-DSA half signed with the **deterministic** variant (no `addrnd`) under context `AGC/v1/authority` | SHA-256 of the 7 920-byte signature = **`471d5afabca06617ebf9c72bcd43d5866759da9f8fd455f0b340828a114fd553`**; the signature verifies under T35's key, and is ⛔ **refused** with either half altered, its halves swapped, or at 7 919 or 7 921 bytes (`reference/phase1-math/tests/hybrid_signature.rs`; the node's `HybridStrict`, Story 23.2, is held to it; nothing on a live path calls it yet) |

---

## 12. Change log

| date | change |
|---|---|
| **2026-12-08** | **No §2 value, no wire byte, no validity rule, no version bump: Story 24.7c (D-909).** Dated notes at §4 item 3 and §8 say what a spend will still publish once Story 24.7a cuts over to the circuits written beside the running ones (no age; the nullifier over `r`). Until then both sections describe the running statement. `[CANDIDATE]` |
| **2026-12-07** | **No §2 value, no wire byte, no validity rule, no version bump: Story 23.7 (D-849 item 4; DW-1653).** The `M3_BLOCK_SHARE` and `FOUNDATION_MAX_PAYMENTS_PER_BLOCK` rows no longer say payments keep 95 % of a block: at the floor median the item budget's flat floor is above the median. §1.5's widths and the D-846 limits are listed in the consensus register and the genesis manifest; the manifest names `k₁`'s 32-byte and 64-byte widths as `K1_KEY_BYTES` and `K1_SIGNATURE_BYTES` (the genesis id moves; no value does) and adds the re-key's one founder signature, `REKEY_FOUNDER_SIGNATURES`. |
| **2026-12-07** | ⛔ **v1.25, Story 23.5: the founder checkpoint key and both halves of a re-key are hybrid (D-844, D-846); the genesis moves.** §1.5 now says the founder key is carried. §2 defines `MAX_CHECKPOINT_SIGNATURES` (**4**, was 16 in the code), and with it the checkpoint wire (`n × (key 64 ‖ signature 7 920)`, at most 31 977 bytes). §5 item 11: the founder half carries exactly ONE hybrid signature (4 + 7 920 bytes on the wire), a single re-key is 15 933 + r bytes (8 077 + r before), a full batch 24 685 (16 829) and 32 609 with two Foundation signatures (24 753); the two roles must share neither half; no SLH-DSA half is computed while any Ed25519 half is bad. `REKEY_ITEM_MAX_BYTES` and `REKEY_BATCH_MAX_ENTRIES` do not move. MainNet's and TestNet's founder keys keep their Ed25519 halves and take placeholder SLH-DSA halves until Story 23.8. What a checkpoint may do (D-231 §4) does not change. No digest moves, so §11's T27, T32 and T33 stand. `[CANDIDATE]`; nothing clears I-9. |
| **2026-12-06** | ⛔ **v1.24, Story 23.4: the Foundation signer is hybrid (D-844, D-846); the genesis moves.** §1.5 now says the Foundation signer is carried (the founder key is not yet). §2 defines `MAX_SIGNERS` (**8**, was 64 in the code) and `MAX_FOUNDATION_SIGNATURES` (**2**), and a threshold above the latter is refused. §6.1: the signer set holds 64-byte hybrid keys; MainNet's and TestNet's SLH-DSA halves are placeholders nobody can sign with until Story 23.8. §6.6, §3 item 9 and §5 item 11: a Foundation signature is 4 + 7 920 bytes on the wire (4 + 64 before), every Ed25519 half is checked before any SLH-DSA half, and the founder half of a re-key stays Ed25519 until Story 23.5. No digest moves, so §11's T23, T29, T32 and T33 stand; §1.5's vectors T35 and T36 are unchanged. `[CANDIDATE]`; nothing clears I-9. |
| **2026-12-06** | ⛔ **v1.23, Story 23.3: the 28,414 city keys are hybrid (D-844) and D-846 moves the coupled constants; the genesis moves.** §1.5 now says the city keys, a term ADD key and a re-key `new_key` are carried (the Foundation and founder keys are not yet), and adds the admission rule of DW-1581 (a hybrid key whose SLH-DSA half is all zero is refused). §2: `M3_BLOCK_FLOOR_BYTES` 16 384 → **32 768**, `TERM_SEAL_MAX_BYTES` 8 192 → **24 576**, `REKEY_ITEM_MAX_BYTES` 16 384 → **32 768**, `REKEY_BATCH_MAX_ENTRIES` 384 → **119**, the re-key entry 40 → **72** bytes, the share crossover 327 680 → **655 360**; `MEDIAN_FLOOR_BYTES` (27 230) does NOT move. §3 item 9: an ADD entry is 78 bytes (a 64-byte key). §5 item 1: an award is 8 009 + 2 × checkpoints bytes and a cancellation 7 988, with a second valid signature never a second item (D-844 item 7). §11: T29, T30, T32 and T33 are re-made (the keys in them are 64 bytes; the old values are history). `Resources/city-signing-keys.bin` and `-localnet.bin` are 28 414 × 64 B. `[CANDIDATE]`; nothing clears I-9. |
| **2026-12-05** | ⛔ **No §2 row, no §2 value, no wire byte, no validity rule in force, no version bump: Story 23.1 (D-844) adds §1.5, the definition of the hybrid authority signature** (Ed25519 AND SLH-DSA-SHA2-128s: a 64-byte key, a 7 920-byte signature, the context `AGC/v1/authority`, both halves required, Ed25519 checked first, the keys in and out of scope) and the vectors T35 and T36. Ruled, not yet carried: Stories 23.3 to 23.5 move the items. `[CANDIDATE]`; nothing clears I-9. |
| **2026-11-28** | **v1.22, Story 1.26: D-843 (founder) re-allots the genesis city amounts by population, land and GDP.** §2 defines `ALLOCATION_INPUTS` (the World Bank snapshot and its sha256), `ALLOCATION_WEIGHTS` (land 1/3, GDP 2/3), `ALLOCATION_SCORE_MAX` (2), `ALLOCATION_ADJUSTMENT` (1/2) and `ALLOCATION_CUT_PROTECTION` (2 000 000 AGC); `COUNTRY_CAP` stays 9 % as the MAXIMUM of Rule B's ceiling `9 % × min(1, ½ + ½ · L / P)` (D-809's flat cap rewritten); `CITY_ACCRUAL_CEILING` 229 836 200 → **236 732 605** AGC a year. The cities, their order, region populations, zones and the ladder do not move; every city's `agc_per_year` is recomputed (23 817 of 28 414 change; China, India and the United States are held at their ceilings; the excess is not minted). The roster (sha256 `2e68c4d9…`, was `977b2e9a…`) and the §6.4 permutation (`c32ff67a…`, was `3f164ecc…`, re-derived by the unchanged rule from the roster's bytes) moved, and so did the genesis. §3 item 4 quotes the new ceiling, §7's year-23 line is about 397 M a year, T21's total is 236 732 605 000 000 001 and T31's city is 5 276 AGC a year (439 666 666 666 base units). ⛔ No validity rule, wire byte or other §2 value moves. |
| **2026-11-28** | ⛔ **No §2 row, no §2 value, no wire byte, no version bump: Story 17.24 (D-829 A7; D-828; DW-897) put every constant the register classes `consensus` into the genesis id (not covered: a rule with no such row, DW-1252; a later height-activated constants entry, since the manifest reads height 0).** Every row of class `consensus` of `consensus-register.md`, the inherited ones included, is now carried by a line of the genesis manifest's inputs (`genesis/MANIFEST.<network>.inputs`, the new ones named `constant.*`). The constants entered the manifest's inputs; **no §2 row was added**, and §2 stays the definition site of the constants it holds. Each value is the one in force at height 0. The genesis moved once. |
| **2026-11-26** | ⛔ **Story 17.18 (D-829 A4; DR-3): a VALIDITY rule changes, no §2 value and no wire byte moves, no version bump.** §2 defines a block's fee weight (its encoded length minus its header's, `pow_data` included): the width penalty, both median windows and the 2x-median limit use it and the 2^25 B ceiling stays on the whole encoding, so an empty block under the largest header is valid at the median floor; the genesis re-derivation was empty (no manifest moved). `[CANDIDATE]`; nothing clears I-9. |
| **2026-11-25** | ⛔ **Story 17.16 (D-829 A3; DW-896, DW-1043): two §2 values move, no wire byte, no version bump.** `FOUNDATION_MAX_PAYMENTS_PER_BLOCK` 2 → 1 and `MAX_STAGE_ITEMS_PER_CITY_PER_BLOCK` 16 → 8 (the 120 s rates an hour are kept: 60, and 480 a city); `TERM_CHUNKS_PER_BLOCK` is KEPT at 2, recorded (its rate went 60 → 120 an hour); §6.6 item 5 quotes the new figure; §5 item 11 states the re-key reserve, a template rule. The genesis manifests are re-derived for the two values. `[CANDIDATE]`; nothing clears I-9. |
| **2026-11-24** | ⛔ **Story 17.19 (D-829 A5; EA-6, DW-566): one new §2 row, no wire byte, no version bump.** §2 defines `FOUNDATION_PAYMENT_MAX_EXPIRY_BLOCKS` (10 080 blocks, 7 days) and the `TERM_SEAL_MAX_REVISIONS` row's text changes with the rule (its value does not); §3 item 9: a term seal's revision MUST be exactly the latest plus one (`RevisionNotNext`, was "strictly greater"); §6.6 item 5: a payment's `expiry_height` is at most the block's height + 10 080 (`ExpiryTooFar`). The genesis manifests are re-derived for the new §2 constant. `[CANDIDATE]`; nothing clears I-9. |
| **2026-11-24** | ⛔ **No §2 row, no wire byte, no version bump: Story 17.13 (D-829 A1; DR-12, DR-21).** §5 items 10 and 11: every award a re-key voided is pruned at the first touch of its city whether or not it is the front of the stream (voided before expired, at most `MAX_PRUNE_PER_BLOCK` a block; the node's revision index is node-private state); the cap snapshot is taken before the lazy prune (DR-21, the sentence now says what the code does; the code order is unchanged). |
| **2026-11-24** | ⛔ **No content change, no §2 row, no version bump: Story 17.22 (D-829 A7) added one sentence to §1.2:** an address names its network by its version byte (0x01 MainNet, 0x02 TestNet, 0x03 LocalNet; wallet format, not consensus) and a wallet MUST refuse an address of another network. |
| **2026-11-24** | ⛔ **No §2 row, no version bump: Story 17.23 (D-829 A7; D-828; DW-564, DW-1056) made §1.2's "not a relaunch of the same network" a MUST.** A relaunch MUST change the network's launch nonce, a genesis input (`launch.nonce`, `genesis/LAUNCHES`), not a §2 constant; the genesis moved once, with the new manifest line. |
| **2026-11-23** | ⛔ **No content change, no §2 row, no version bump: Story 17.20 (D-829 A6; D-828, EA-11) built the hook D-222 names.** The block body's list set is a function of the header's `version` (`node/base_layer/core/src/blocks/agc_block/lists.rs`; `design.md` §2.6): a version names its ordered list set, a list outside it has no root and no count, a retired list's count is zero, an activation is a `ConsensusConstants` entry plus a table row, and version 0 (today's six lists, the genesis's) reproduces every root and wire byte. Cost of a later activation: 4 B a list a block (`soundness-break-playbook.md` §9). |
| **2026-11-22** | **v1.21, Story 17.12 (D-829 A1; amends D-134): an award's identity names its city, its expiry and its chain.** §5 item 1: `C = H(TAG_AWARD_COMMIT, code, K₁_hi, K₁_lo, expiry_epoch, city)` and the award is keyed `(city, C)`; item 1a: the first sync recomputes it with the registered city; item 1b: `code` MUST be canonical (DR-21). Item 2: `kᵢ₋₁ = H(TAG_PROGRESS_LINK, code, ctx, G_hi, G_lo, kᵢ)`, `ctx = expiry_epoch ‖ city`, `G` the chain's genesis hash in two 128-bit halves. Item 6: the MAY sentence of D-134 (re-approving the same `code` and `K₁` with a new expiry) is struck; a re-approval MUST draw a fresh tail seed and a tail seed MUST NOT serve two approvals (DR-1). The squat of DR-5 is harmless. No §2 constant, key, circuit or payment byte changes; no genesis moves. |
| **2026-11-13** | **v1.18, Story 1.24: D-808/D-809 landed.** §2 `CITY_COUNT` 28 536 → **28 414** (D-808); `ZONE_POPULATION_FLOOR` is the REGION ladder 3 000 000 / 1 000 000 / 300 000 / 100 000 (D-809); `ZONE_DEPOSIT` 60 000 / 40 000 / 20 000 / 8 000 / 4 000 is the ladder's amount before the new `COUNTRY_CAP` (9 %, excess not minted; China 0.472401, India 0.453869), and a city's genesis rate is its OWN frozen `agc_per_year`, rounded down to whole AGC; `CITY_ACCRUAL_CEILING` 289 100 000 → **229 836 200** AGC a year (167 Z1, 899 Z2, 5 349 Z3, 9 219 Z4, 12 780 Z5). §3 item 1's `deposit_in` and item 9's `entitlement` take the city's own rate; §3 item 4 quotes the new ceiling; the `MONTHLY_COMMITMENT_CAP` example says uncapped. The roster (sha256 `977b2e9a…`) and the §6.4 permutation (`3f164ecc…`, re-derived by the unchanged rule) moved: lap 94.71 epochs ≈ 7.89 years, `gcd(28 414, 300) = 2`, return at 14 207 epochs = 150 laps, a non-circular walk's short group 214. T8, T9, T10, T16 and T21 restated from `reference/phase1-math/tests/`, and T31 added (a capped city's `deposit_in`); the R-24 spread (7.6× / 1.74× / 1.11×) replayed with `settle_epoch`; §7's year-23 line is 391 M a year. The governing rule ("until Story 1.24, D-806 is correct") is lifted. |
| **2026-11-13** | **D-808 and D-809 (founder) RULED; no §2 value changes here.** D-808 changes the roster size (`CITY_COUNT`), D-809 the zone basis, the bands, the amounts' freezing per city, a country cap and `CITY_ACCRUAL_CEILING`. ⛔ §2 and the code move together with Story 1.24 and not before; until then every §2 value is correct. Notices sit at the rows concerned. |
| **2026-11-13** | **v1.17. D-807 (founder): the roster file is lean.** `Resources/city-zone-roster.csv` keeps only `city_index,city_uid,name,country_iso2,latitude,longitude,population,zone,agc_per_year`; continents, sources, UN names and every other city fact moved to the social layer, outside the repository. Same 28 536 cities, ids, zones and amounts; the file's bytes changed, so its sha256 (`bbe5d4e4…`), the §6.4 permutation (`ec9a57ad…`) and the genesis hashes moved with it. No value in §2 changes. |
| **2026-11-13** | **v1.16. D-806 (founder): the genesis roster is 28 536 cities.** §2 `CITY_COUNT` 34 100 → **28 536** and `CITY_ACCRUAL_CEILING` 307 896 000 → **289 100 000** AGC a year (the genesis schedule's total over the new roster: 515 Z1, 612 Z2, 5 434 Z3, 9 285 Z4, 12 690 Z5). The roster is the UN-first list of `Resources/roster-2026-11/` (moved outside the repository by D-807, v1.17) (every UN WUP 2025 city plus every GeoNames place over 15 000 not part of one, reviewed country by country); a city's id is still its row position, now in ascending `city_uid` order (`city_uid` = geonameid, or 10¹⁰ + the UN code). The permutation is re-derived from the new file by the unchanged §6.4 rule (lap 95.12 epochs, return at 2 378 epochs = 25 laps); T9, T10 and T21 restated; the R-24 row's position spread restated (7.6× / 1.75× / 1.11×, lap 7.93 years; `settle_epoch` replayed over the new roster size). `ZONE_DEPOSIT`, `CITY_ID_BOUND` (65 536) and every other value are unchanged; how zones are allotted is to be discussed again (founder). |
| **2026-11-12** | **v1.15. D-146 (founder, Story 14.8): the Mechanism 3 byte budget has a flat floor.** §2 defines `M3_BLOCK_FLOOR_BYTES` (16 384) and says the budget is `max(M3_BLOCK_SHARE × M, M3_BLOCK_FLOOR_BYTES)`. Needed because D-142's median floor (27 230 B) left the 5 % share at 1 361 B, under a term chunk and a seal (DW-830). No other §2 value changes. `[CANDIDATE]`: the genesis changes with it (the manifest lists §2). |
| **2026-10-24** | **v1.14. Story 10.5 (D-211, D-215 item 3): a decision REMOVES a city.** §3 item 8 says how it is applied (a PERMANENT flag on the city's row, written by the last block of the epoch before the boundary for the cities with no encumbrance, the rest SKIPPED; the encumbrance test is read-only and an expired-but-unpruned award counts as zero; the new-award freeze from the seal; no claim, sync, release or cancellation from the removal epoch; a spend naming the city is refused `CityRemoved`; accrual stops at the removal epoch). ⛔ **Item 8 and item 9's `total`: a city a decision removes counts at its DEFAULT rate, so a removal frees no room in the decision that makes it (D-215 (iii), closes DW-433); §11 T21(c) changes from *accepted* to *`CeilingExceeded`*.** No §2 value changes. `[CANDIDATE]`: the real signer is not live; nothing clears I-9. |
| **2026-10-24** | **v1.13. Story 10.3: a sealed decision becomes the city's entitlement.** §3 item 9 "Applying" and item 13 say what is now live: the accrual of a complete decision's rate entries through one resolver, `entitlement`, which `Treasury::inflow`, `entitlement_violation` and the node's audit all call; the cap is 10 % of a term-aware `available`; no sweep, no apply step, nothing in a committed root. Removals, additions and a real signer remain not live. No constant is added or changed. `[CANDIDATE]`. |
| **2026-10-24** | **v1.12. Story 10.2 (D-214, D-215): a term decision is carried in a block.** §2 defines `TERM_CHUNKS_PER_BLOCK` (2), `TERM_CHUNK_MAX_BYTES` (4096), `TERM_SEAL_MAX_REVISIONS` (8), `TERM_MAX_CHUNKS` (256) and `TERM_SEAL_MAX_BYTES` (8192); §3 item 9 states the seal (with a strictly increasing revision), the typed chunks, the tree, the limits, the Foundation's balance paying the fee, and the state; §11 adds T29-T30. The fifth body list is `agc_body.term`. No other §2 value changes. `[CANDIDATE]`. |
| **2026-10-21** | **v1.6.** §2: `FOUNDATION_MAX_PAYMENTS_PER_BLOCK` (2, a rate; no monthly cap) and `MIN_FOUNDATION_PAYMENT` (1 AGC); §6.6 item 8: the fourth body list, the order across a block's effects, the pool lane (D-206, the founder). The LocalNet signer is a release-off feature honoured on LocalNet alone (`design.md` §2.3, Story 8.7d). |
| **2026-10-20** | **v1.4.** §5 item 1: `C = H(TAG_AWARD_COMMIT, code, K₁_hi, K₁_lo, expiry_epoch)`: `K₁` enters as two big-endian 128-bit halves (D-135, the founder, option b), and the signed expiry is inside `C` (D-134, the founder, option b). New item 1b: registration refuses a non-canonical `C`. Item 6 reads `C`, not `code`, and says plainly that re-approving a code with a new expiry is a new `C` under G5. Item 10: a tombstone is dropped once its expiry has passed, globally, oldest first, inside `MAX_PRUNE_PER_BLOCK`. No new constant. |
| **2026-10-19** | **v1.3.** §5 item 1: the award commits to `K₁`, the public key of `k₁` (`C = H(TAG_AWARD_COMMIT, code, K₁)`); new item 1a: the first sync carries `K₁`, the payee and a `k₁` signature over `(C, payee)`, never `k₁`, and `k₂` links to `K₁` at the first release (D-132, the founder, option B; Q-C13 answered: bearer until claimed, then bound; DW-157). §5 item 10: a city's own Mechanism 3 item touches it, pruning before its items are judged (D-132, the founder, option 1; DW-350). Story 9.1's readings confirmed (DW-349), including §2's `M3_BLOCK_SHARE` reading. No new constant. |
| **2026-10-18** | **v1.2.** §2: Mechanism 3's limits, `MIN_AWARD_TOTAL`, `M3_BLOCK_SHARE`, `MAX_AWARDS_PER_BLOCK`, `MAX_AWARDS_PER_CITY_PER_BLOCK`, `MAX_STAGE_ITEMS_PER_CITY_PER_BLOCK`, `MAX_AWARD_EXPIRY_EPOCHS`, `MAX_PRUNE_PER_BLOCK`; §5 item 10 defines a *touch* and bounds pruning (D-130, the founder, under "fast speed and low transaction size"). |
| **2026-10-18** | **v1.1.** §5 item 9: Mechanism 3's items pay a per-byte fee from the city's treasury, minted to the miner, counted against the monthly cap (D-128, the founder, option C). The worker pays nothing. No new constant. §5 item 10: lazy expiry with a 32-byte tombstone, no sweep (D-129, the founder). |
| **2026-10-08** | **v1.0.** Created at the founder's instruction as the single normative statement of the four mechanisms, after a 100 → 300 change required edits in 15 documents and introduced three contradictions (D-72, D-75). Content consolidated from D-1 … D-77; ⛔ **§2 is now the only definition site for every constant it lists.** |
| **2026-10-09** | ⛔ **No content change.** Authority row corrected: the range read `D-1 … D-77`, and ⛔ **the entry establishing this document — D-78 — had never been written** (found by the D-64 digest as a numbering gap, D-77 → D-79). D-78 is now filed, the range is **D-1 … D-80**, and `check_reviewer_prompt_freshness.py` now fails on a gap. |
| **2026-10-10** | **Story 8.5:** §2 defines `FOUNDATION_PURPOSE_MAX_BYTES` (256); §6.6 items 5-8 state the authorisation, the purpose rules, the derived note and the boundary ordering, and the I-2 obligation in the director's words. |
| **2026-10-10** | **Story 8.7a (D-89 §4):** §2 defines `AGC_BLOCKS_PER_EPOCH` per network (mainnet 21 600 = `EPOCH_BLOCKS`, testnet 720, localnet 10). ⛔ **No change to mainnet and none to Mechanism 2:** the short values exist so a non-mainnet network can cross an epoch boundary without mining a month. §1.2's *Epoch* and §6.5's boundary rule now read `AGC_BLOCKS_PER_EPOCH`, which is `EPOCH_BLOCKS` on mainnet. |
| **2026-10-15** | **Story 1.23 (D-104):** `phase1_math::ZONE_DEPOSIT_SUNSET_EPOCH` = 1 200 and the `min` inside `deposit_in` implement §2/§3; no change to the text of either. `design.md` §5.1 and `economy.md` §1, §5 and §9 now cite the sunset, and `economy.md` §7–§8's long-run supply rows after year 100 are re-computed with the city column capped at 30.79B (D-104 §3). |
| **2026-10-21** | **D-204 (text only, no value changes):** §2 states `MONTHLY_COMMITMENT_CAP`'s floor (E-1, accepted by the founder); T5 and the steady-state spill figure corrected to the measured values (E-3); §7 states the sunset (E-9); §10.2 states the roster-freeze condition (E-11). |
| **2026-10-22** | **v1.9. D-209 (founder): the commitment cap is a plain `available × 10 / 100`, no floor.** §2 `MONTHLY_COMMITMENT_CAP` and T16 restated; D-45, D-204 E-1, D-205, D-208's floor withdrawn. No other constant changes. |
| **2026-10-22** | **D-207 (founder): `ZONE_DEPOSIT_SUNSET_EPOCH` 1 200 → 300**, then ⛔ **replaced the same day by D-208:** the sunset is gone. §2 defines `DECISION_TERM_EPOCHS` (300) and `CITY_ACCRUAL_CEILING` (307 896 000 AGC/yr); §3 is rewritten as the term decision; the cap floor applies at every epoch (T16, T17). Opens Q-C37 (notice) and Q-C38 (the permutation under a changing roster). No genesis exists, so no fork. |
| **2026-10-22** | **D-211 (the founder rules Story 10.0's questions):** §2 defines `DECISION_NOTICE_EPOCHS` (12), `REMOVAL_WINDOW_EPOCHS` (24), `REMOVAL_REASON_MAX_BYTES` (256) and `CITY_ID_BOUND` (65 536); §3 items 8-10 rewritten (removal at the Foundation's discretion with a public reason, only in the last two years of a term; zero encumbrance at the boundary; no new awards from the seal; an inapplicable removal is skipped; a removed city's spill share is abandoned; a spend naming a removed city is refused; seal-then-chunk carriage; nothing final until the cutoff; seats fixed). Closes Q-C37 and Q-C38. |
| **2026-10-22** | **Story 10.1 (no change to any §2 value; the model gains code and §11 gains vectors):** §11 adds T19-T22 (the term-aware entitlement with one floor across terms, the ceiling refusal, the removal window and encumbrance predicate), reproduced by `reference/phase1-math/tests/term_schedule.rs`; the four constants D-211 added to §2 are now pinned to this table by a test. `[CANDIDATE]`: the model exists, the chain does not carry a decision yet (Epic 10). |
| **2026-10-22** | **v1.10. D-212 (founder, on Vikram's finding): every signed message is bound to its chain.** §1.2 adds the chain prefix `P(tag) = tag ‖ G ‖ zero padding to 64 bytes`, with `G` the network's AGC genesis hash. §6.6 item 5's digest begins with `P("AGC/v1/foundation-payment")` instead of the bare tag; §5 item 1a's first-sync signature is chain-bound. ⛔ **0 bytes on the wire and no fee change** (`G` is never sent), and no extra SHA-256 round when the prefix block is hashed once. No §2 value changes; no new constant. Story 8.8 implements it. |
| **2026-10-23** | **Story 12.1 (D-212):** §11 adds T23-T28, the five chain-bound known-answer vectors and the cross-chain refusal. No change to the text of §1.2 or any other section, no new constant. TestNet's Foundation signer and founder checkpoint key are now its own (`Public_keys/Testnet_Keys/`), which this document does not define. |
| **2026-10-22** | **v1.11. D-213 (the founder accepted the 49th sitting): a Foundation payment carries `expiry_height`** (§6.6 item 5), refused at or past it. +8 bytes per payment (≤ 2 a block), one comparison. No §2 value changes; no new constant. Story 12.9 implements it. |
| **2026-10-24** | **Story 10.4 (D-208, D-211, D-215 item 2; no §2 value changes, no new constant):** §3 item 7 rewritten: a decision's additions are read from the decision store like its rate entries (no second table), the admission epoch is the boundary, ids are strictly sequential and never reused, the key is distinct from every other key, an added city accrues ZERO in a term with no decision, and it is a valid destination from its admission epoch and not before; items 9 and 13 updated. The node's payment check becomes a membership test of the live roster (`CityNotYetAdmitted`, `CityNotOnRoster`), the circuit's bound stays `CITY_ID_BOUND`. |
| **2026-11-14** | **Story 14.8a (D-234 §3, D-813; no §2 value changes, no new constant):** §4 item 3 names the two-input spend's carrier, the block's sixth body list (`design.md` §2.6): both tuples' cities on the live roster, the two nullifiers strictly ascending and in the one nullifier set, tuple a then tuple b credited right after the one-input payments' tuples. The fee is D-25's `FEE_PRICE_PER_BYTE` on the payment's own 822 B. `[CANDIDATE]`; nothing clears I-9. |
| **2026-11-15** | **v1.20, Story 16.24: the city re-key (D-812, D-814).** §2 defines `REKEY_DELAY_EPOCHS` (3), `REKEY_BATCH_MAX_ENTRIES` (384), `REKEY_ITEM_MAX_BYTES` (16 384), `REKEY_ITEMS_PER_BLOCK` (4) and `REKEY_VALID_EPOCHS` (1), and extends `REMOVAL_REASON_MAX_BYTES` to the re-key's reason; §5 item 11 states the batch (a third kind of item in the fifth body list: 0 bytes a block with no re-key), its two tags and one body, the two-key rule, the state checks, the freeze from the block after the seal, the void at the switch, and the key record as a pure function of the store; §5 items 1 and 8 read "one key per city at a time"; §3 item 9 and §8 name the new item; §11 adds T32-T34. ⛔ The genesis moves (the new §2 rows are manifest inputs). `[CANDIDATE]`; nothing clears I-9. |
| **2026-11-14** | **v1.19, Story 1.25: the 60 s block target (D-805).** §2 defines `BLOCK_TARGET` (60 s) and `MAX_REWIND_DEPTH` (1 440, D-810 §4) for the first time here; `EPOCH_BLOCKS` and mainnet `AGC_BLOCKS_PER_EPOCH` 21 600 → **43 200**, testnet 720 → **1 440**; `AGC_FIRST_RELEASE_DEPTH` 720/60/3 → **1 440/120/3**; `TAIL_EMISSION` 600 → **300** AGC a block (the tail per year kept); `MAX_AWARDS_PER_BLOCK` 64 → **32** and `MAX_AWARDS_PER_CITY_PER_BLOCK` 4 → **2** (D-816: a rate of new rows halves; work-per-block limits stay). Every epoch-counted constant, 995/1000 and the k-table are unchanged. The byte constants moved in `fees.md` (D-815 §1). |
| **2026-11-20** | **Story 16.39 (D-825 §2, DW-1054; no §2 value changes, no wire byte).** §5 item 11: a re-key entry's `revision` MUST be exactly the city's latest + 1 (it only had to exceed it), refused by name `RekeyRevisionNotNext` (was `RekeyRevisionNotIncreasing`), so no batch can jump ahead and a both-keys theft is a stalemate, not a takeover. `[CANDIDATE]`; nothing clears I-9. |
| **2026-11-24** | **Story 17.14 (D-829 A2; no §2 value changes, no wire byte).** §5 items 6 and 9 and §11 T18: a cancellation's fee is charged outside `MONTHLY_COMMITMENT_CAP` (R-14 still bounds it); D-205's ruling that the cancel fee counted against the cap (DW-344) is AMENDED. |
| **2026-12-09** | **Story 24.7a, the cutover (D-837, D-848, D-900, D-904, D-909; DW-2132; no §2 value changes, no new constant, no wire byte defined here).** §4 item 3 and its two-input paragraph: a spend publishes `(city, owed)` and no age (the age and `k` are private in the circuit); K-2's acceptance of publishing the holding time is history for the age; the 2026-12-08 notes (Story 24.7c) now describe the running statement. §6.6 item 7 and §8: the release and Foundation-note linkability through the `(owed, age)` join runs on `owed` alone, weaker and not removed (derived; not measured on real traffic). `[CANDIDATE]`; nothing clears I-9. |
