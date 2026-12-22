# How recipients find their notes (Q-C24)

> ⛔ **D-234 (founder, 2026-11-06) rules the format for the PLONK cutover: one shared `epk` per transaction, no AEAD tag (a 40 B ciphertext), a 1-byte view tag, and each output's digest binds `epk || ciphertext || tag`. This page still describes the code running today, until Stories 14.6 and 14.8.**

> ⭐ **Story 14.6 (2026-11-07): the D-234 format is now BUILT in the wallet, beside the running one and not as its default (§ "The D-234 format", the last section before "Sources").** `wallet/src/plonk.rs` (with `plonk_enc.rs`, `plonk_pay.rs`, `plonk_prover.rs`) builds, scans and recovers it; the default send path, the node and every section below the D-234 one still describe the code that runs (UltraHonk, 6,920 B, AEAD tag, 32 B tag field) until the cutover (Story 14.8). `[CANDIDATE]`: Heiko has not read it; nothing clears I-9.

> ✅ **DECIDED 2026-09-22 → [D-17](decisions/decision-record.md), which closes Q-C24.** The founder: *"reserve wider,
> accept griefing."* This document is the research and reasoning behind that decision; **D-17 is the
> decision of record.** Heiko reviewed the construction on paper, found no flaw, and **did not
> certify** — the external audit under **I-9** still stands, and **H-4** re-audits any circuit changed
> after it begins.
>
> 📐 **Measured 2026-09-27 (Story 1.6) → [D-32](decisions/decision-record.md), section "Measured for AGC" below.** The bytes are
> confirmed and exact: **120 bytes an output for the note encryption, 152 with its commitment.**
> ⚠️ **The scan figures this document derived do not reproduce.** The view tag is a hash of the ECDH shared secret, so
> the elliptic-curve work it was meant to skip has already been done: it saves **~1% of the CPU** of a scan, not 256× (what it does save is download, 2.6×), and a wallet
> at 1B wallets spends **2.3–3.4 core-hours and downloads 2.2 GB a day**, not ~2 minutes and ~96 MB. D-17's format is
> untouched; what changes is how much weight the reserved tag field carries.
>
> 📐 **Dated note, 2026-11-28 (Story 22.6, D-836) `[CANDIDATE]`:** **every sentence on this page that says the view tag saves download (*"2.6×"*, 33 B
> against 88 B an output, 2.21 GB against 5.87 GB a day) no longer holds.** Since Story 16.9 the wallet fetches the
> ciphertext of every encrypted output of every scanned block that has one, whatever the tags say
> (`wallet/src/grpc.rs`, `fetch_whole_block`), so that its pass-2 requests do not show which outputs may be its own. The
> tag still skips work on the wallet's own device for most outputs; it saves no download. Measured on the wire: about
> three times the download of before ([`design.md`](design.md) §9, "What a wallet asks a node"). The old figures stay
> below as the record of what was measured and decided in September, for a wallet that fetches only the survivors.

`[CANDIDATE where marked — the scheme is decided (D-17). Its measurements for AGC are made (below) and they correct the scan estimate in this section.]`
**Story 1.6.** Written by Ege at the founder's request: *"Do research on both A and C. The payments have to
be private. The goal is processing time fast, and privacy ensured."*

## The problem, in one paragraph

AGC stores every payment as a commitment — a hash. That is what makes it private, and it is why a
recipient cannot see that they have been paid. **The chain will not tell them, by construction.** So
each output carries a small ciphertext, and the recipient's wallet must work out which ciphertexts are
theirs. This is called **note discovery**, and it is a cost AGC pays for privacy and for nothing else:
if AGC were a transparent ledger the problem would not exist. It was invisible on the test chain
because the harness knew every key.

⛔ **This is not a demurrage problem.** Demurrage is settled: flat 0.5%/month (D-7), the exact integer
rule, the frozen `k` table (D-6), 20 tests. Note discovery sits entirely inside the privacy decision
(D-8) and would exist even if AGC charged no demurrage at all.

## What AGC's own numbers do to the problem

`[DERIVED — from design.md §9 and NFR1; assumptions stated]`

| Quantity | Value | Source |
|---|---|---|
| Sustained payments | 381/s | NFR1, design §9 (1B wallets × 1 payment/month) |
| Payments per day | ~32.9M | 381 × 86,400 |
| Outputs per day | **~65.9M** | assuming 2 outputs per payment (recipient + change) |
| Full block data per day | ~500 GB | 347 MB per 60 s block × 1,440 blocks (695 MB × 720 at 120 s) |

**The first useful finding: ciphertext size is not AGC's problem.** An AGC transaction is ~15 KB,
almost all proof. Zcash's compact output — the 52 bytes needed to detect and spend, plus a 32-byte
ephemeral key and a 32-byte commitment — is ~116 bytes. On a 15 KB transaction that is under 1%.
**Adding the ciphertext costs almost nothing.**

**The second finding is the whole problem: what the *recipient* must download and test.**

| Approach | Recipient downloads/day | Recipient CPU/day |
|---|---|---|
| Trial-decrypt every output | 65.9M × ~116 B = **~7.6 GB** | 65.9M ÷ 5,000/s = **~3.7 hours** |
| + 1-byte view tag | tags 65.9 MB, then ~257k matches × 116 B ≈ **~96 MB** | ~66 s tag hashing + ~51 s decryption ≈ **~2 min** |
| Tag lookup (know what to ask for) | **only your own notes** | **~0** |

The 5,000 outputs/s figure is measured, in a browser, by ChainSafe against Zcash mainnet. The view-tag
pass rate is 1/256 by construction (Monero). ⚠️ These are other chains' measurements applied to AGC's
volumes — `[DERIVED]`, not `[MEASURED]` for AGC.

**Conclusion of the arithmetic: naive trial decryption is dead at AGC's target scale**, and one byte
per output turns it into about two minutes a day. Knowing what to look for turns it into nothing.

⚠️ **Corrected 2026-09-27 by measurement (D-32).** The middle row above assumed the tag lets a wallet skip the
elliptic-curve work. It cannot: the tag is derived from the ECDH shared secret, which needs one scalar
multiplication per output before it exists, and the wallet must download every output's 32-byte ephemeral key to
do it. Measured: **~126–185 µs an output**, so **2.3–3.4 core-hours a day at 1B wallets with the tag and 2.3–3.5 without it: the tag saves ~1% of the CPU.** What it
saves is **download**: 33 bytes an output, **2.2 GB a day, against 88 bytes and 5.9 GB without it** (2.6× less). The first row stands to within measurement (3.7 h derived,
2.3–3.5 h measured; 7.6 GB derived at an assumed 116 B an output, 5.9 GB at the measured 88 B of `epk` and ciphertext). The third (tag lookup) is not measured. See "Measured for AGC".
📐 *2026-11-28: the download saving of this paragraph ended with Story 16.9 (the dated note at the top of the page).*

## Option A — scan everything

The recipient tries every ciphertext on the chain. Proven: **Monero and Zcash both ship this.**

- **Monero:** a per-transaction key `R = rG`; the shared secret `H(rA)` with the recipient's view key;
  a one-time output key. Since 2022, a **1-byte view tag** derived from the same shared secret lets the
  wallet discard ~255 of every 256 outputs after one hash, before any elliptic-curve work. Monero
  measured **30–40%+ wallet-scan reductions** in practice.
- **Zcash Sapling:** a 580-byte output ciphertext (52-byte note plaintext + 512-byte memo + 16-byte
  tag), plus a 32-byte ephemeral key. Light clients under **ZIP 307** receive only the first 52 bytes
  — everything needed to detect and spend — which is why the compact form is ~116 bytes per output.

**What it costs AGC:** ~116 bytes per output on-chain (negligible), ~96 MB/day and ~2 minutes/day of
phone work **with view tags**, ~7.6 GB/day and 3.7 hours/day without them. ⛔ **View tags are not
optional at AGC's scale.**
⚠️ *Corrected 2026-09-27 (measured): 152 bytes an output with its commitment. At 1B wallets **2.3–3.4 core-hours a day with the tag and 2.3–3.5 without it** (the tag changes
the CPU by ~1%), but **2.2 GB a day to download with it and 5.9 GB without**: the tag's benefit is download, not CPU. Nothing in Option A removes the per-output scalar multiplication.*
📐 *2026-11-28: that download benefit ended with Story 16.9 (the dated note at the top of the page).*

**What it buys:** anyone can pay anyone, with no prior contact, from a static address. Nobody but the
recipient ever learns which notes are theirs.

📐 **Dated note, 2026-11-28 (Story 22.6, D-836) `[CANDIDATE]`:** that last sentence claims too much. What local scanning gives is that no server is
asked to find the wallet's notes. Others can still learn which notes are whose: the sender of a payment knows the
recipient's note, and can hand it on (below, "The other direction: deliberate disclosure"); a public note (a coinbase, a
Foundation payment) carries its recipient's `pk`, which an address also carries; and a spend's public `(owed, age)` (since the cutover, Story 24.7a, 2026-12-09, `owed` alone: the age is private) can
join a note to its later spend (`design.md` §7, K-2). What a wallet's node learns from heights and requests is listed in
`design.md` §9. The same note applies to *"nobody ever learns which notes are whose"* under "Recommendation".

## Option C — tags from a shared secret

The sender marks each note with a **tag** the recipient can predict. The recipient asks the node for
exactly those tags. No scanning.

**Aztec ships this today**, and their taxonomy is the useful part — "option C" is really four options,
which differ only in how the shared secret is established. The tag itself is always
`poseidon2(secret, index)`, where `index` is a counter the sender increments per note.

| Variant | Prior contact needed? | What it costs |
|---|---|---|
| **Arbitrary secret** | yes, out-of-band | simplest; useless for a stranger |
| **Address-derived** (Diffie–Hellman between the two addresses) | **no** | recipient must know *whose* tags to compute — i.e. who might pay them |
| **Non-interactive handshake** (sender publishes an ephemeral key encrypted to the recipient) | no | the handshake itself must still be found by scanning — **but once per sender, not per payment** |
| **Interactive handshake** (recipient signs at send time) | yes, at send time | nothing leaks on-chain |

⚠️ **Aztec states the limitation plainly:** a recipient *cannot* discover a note from an unregistered
sender without brute-force scanning, a handshake, or advance registration. **Option C does not remove
scanning; it removes scanning from the repeat case.**

## The hybrid this points to

`[CANDIDATE — my recommendation to research further, not a proposal to build]`

**Scan only for first contact; use tags for everything after.**

- A payment from a **new** sender carries a handshake, found by Option A's cheap view-tag scan.
- Every subsequent payment from that sender is found by **tag lookup** — no scanning at all.

Because most payments are repeat relationships — you pay the same shop, the same landlord, the same
people — the volume that must be scanned collapses to first contacts only, while a stranger can still
pay you unprompted. **You keep Option A's property that anyone can pay anyone, at close to Option C's
cost.** This is the direction I think is worth the remaining research.

## Ruled out, with reasons

- **Oblivious Message Retrieval** (Liu & Tromer, CRYPTO 2022; PerfOMR, USENIX Sec 2024). A server
  detects your messages *without learning anything* — cryptographically exactly what AGC wants. ⛔ **The
  scale kills it.** It adds a **956-byte clue per transaction** (~31 GB/day of clues in AGC's blocks,
  against a design where bytes are already the wall), and server detection costs ~0.00035 s per message
  **per recipient** — about 6.4 server-hours a day for *one* recipient at AGC's volume. At a billion
  recipients it is not a large number, it is an impossible one.
- **Fuzzy Message Detection** (Beck et al., CCS 2021). A detection key lets a server filter your
  messages with a tunable false-positive rate — cheap, and good for phones. ⛔ **It trades exactly the
  privacy the founder said is non-negotiable**: the server learns a fuzzy set containing your notes, and the
  literature is candid that its security notion is "relatively weak" and decoy-based.

## Which is fastest to build? (founder, 2026-09-22)

⛔ **First, a correction that changes the answer: A and C are not alternatives.** They solve different
halves of the problem.

- **Encryption** — how the note is locked so only the recipient can open it. **Needed in every option.**
- **Detection** — how the recipient works out *which* locked notes are theirs. This is the only place
  A and C differ.

Option C still needs an encryption scheme underneath it. A tag tells you which log to fetch; it does
not open it. So the real question is not "A or C" but **"which encryption, and which detection."**

### Encryption: Zcash, clearly

`zcash_note_encryption` is a standalone Rust crate, **generic over the curve** via a `Domain` trait —
the Sapling and Orchard implementations live in separate crates, and a new chain implements the trait
for its own curve, KDF and note format. It has been in production since 2018. AGC's node is Rust, so
this is a library to implement a trait against rather than a scheme to build from a paper.

📐 **And AGC's ciphertext is much smaller than Zcash's.** Of Sapling's 580 bytes, **512 are the memo
field**, which AGC has no requirement for. Without it, the note plaintext is ~52 bytes plus a 16-byte
tag — well under 100 bytes per output.

Monero's construction is equally sound but is a C++ codebase to port rather than a Rust crate to
extend, and its Ed25519 assumptions do not line up with AGC's BN254 proving stack.

### Detection: Monero's view tag, now; tag lookup, later

**A 1-byte view tag is the single cheapest thing in this entire document.** One byte per output, one
hash to check it, ~255 of 256 candidates discarded before any elliptic-curve work. It is the
difference between 3.7 hours a day and two minutes a day at AGC's scale, and it is perhaps a day's work.

**Option C's tag lookup is faster at runtime and slower to build.** It needs a per-sender counter kept
in sync between two wallets, a node query API for tags, a sliding window over indices, handshake
discovery for first contact, and a recovery path when counters desynchronise. ⚠️ Aztec's own
documentation says the current solution "is not ideal", notes "a practical limit on how many logs a
single sender can emit to the same recipient in a short period", and does not address desynchronisation.

### Recommendation

**Build A: Zcash-style encryption plus a Monero-style view tag.** It compromises neither privacy nor
security — the wallet scans locally, so nobody ever learns which notes are whose — and both halves are
proven in production. Cost at AGC's scale: ~96 MB and ~2 minutes of phone work per day.
*(⚠️ Corrected 2026-09-27: measured 2.2 GB and 2.3–3.4 core-hours a day at 1B wallets; 222 MB and 14–21 core-minutes at 100M.)*
📐 *2026-11-28: "nobody ever learns which notes are whose" claims too much (the dated note under "Option A"), and the download figures of these two lines assume a wallet that fetches only the tag matches, which ended with Story 16.9 (the dated note at the top of the page).*

⚠️ **One thing must be decided at genesis anyway: the tag field's size.** A 1-byte view tag and a
32-byte lookup tag are different output formats, and changing an output format after launch is a hard
fork. **Reserve the field now** — then Option C's tag lookup can be added later as a pure speed
improvement, without touching the encryption or the circuit.

## The two open questions, worked through (Heiko, 2026-09-22)

`[CANDIDATE — reviewed on paper by Heiko, not certified. External audit under I-9 still stands.]`

### 1. Which curve carries the key exchange → **Grumpkin. Already decided, in the pins.**

`design.md` §3 already pins the **BN254/Grumpkin reference strings** by sha256
(`toolchain/pins.env`, H-4). **Grumpkin forms a cycle with BN254** — its scalar field is BN254's base
field and vice versa — which is precisely why Aztec built it. **Grumpkin group operations are
native-field arithmetic inside a BN254 circuit.** A key exchange on X25519 or Ed25519 would be
non-native and expensive to prove.

⇒ **This was never an open question. The curve is Grumpkin and it is already in the toolchain.**

### 2. How much does the circuit check → **Bind a hash. Do not prove the encryption.**

**Settled by arithmetic, not preference.** `[MEASURED — published figures, not measured here]`

| Approach | Constraints | Against AGC's circuit |
|---|---|---|
| AGC's test `pay` circuit today | **8,979 gates** | baseline (`archive/experiments/money-flow/noir/pay`) |
| Prove AES-128 encryption in-circuit | **~380,000** | **~42× the entire circuit** |
| Prove a ZK-friendly cipher (GMiMC, Hydra) | ~4,000–6,000 | roughly doubles the circuit |

⛔ Story 2.4's own boundary makes any increase above **2× the test circuit** an `Ask First`. Proving
AES encryption is two orders of magnitude past that, on the axis the founder asked to optimise.

### 3. What binding-by-hash actually costs — **griefing, never theft**

The attack, traced: a sender binds `H(ciphertext)`, commits to 100 AGC, and encrypts "5".
The recipient decrypts, **recomputes the note commitment from the plaintext, and finds it does not
match** — this check is the recipient's, as in Zcash, not the circuit's. They know at once. What they
cannot do is spend the note.

📐 **So the worst case is unspendable funds. It is never wrong funds.** There is no path by which a
sender takes value from the recipient or creates value from nothing. **Binding by hash buys no theft
vector**; it costs griefing only. And the griefing is economically self-defeating — the sender burns
their own money to do it, and nobody, including them, can ever spend it again.

⚠️ **This corrects a claim earlier in this document.** "A sender could commit to one amount and encrypt
another" is true, but it is a bonfire, not a theft. The distinction is the reason the cheap binding is
the right one.

### The other direction: deliberate disclosure

📐 **Dated note, 2026-11-28 (Story 22.6, D-836) `[CANDIDATE]`:** the section above asks what an unproved encryption lets a sender **break**. It also
lets a sender **tell** (finding L9 of
an internal security record (not published); derived by reading the code, not built and not tested). In the D-234 format the
circuit binds only a digest of each output's `epk || ciphertext || tag`; it does not prove that the ciphertext encrypts
anything (`circuits/plonk/payment/circuit.go`), and a node checks only that digest. So the sender chooses those bytes.

- **A sender can hand a third party the recipient's opening on chain.** An output's 40-byte plaintext is `value` and
  `rseed`. The sender can place the recipient's pair there in clear, or encrypted to a third party instead of its
  rightful reader. With the recipient's `pk` (from the address) and the transaction's epoch, the third party checks the
  opening against the public commitment.
- **What the third party then has:** the amount and the epoch of that note, exactly. It cannot compute the nullifier
  (that needs `sk`). It can watch for the `(owed, age)` that this amount gives at each age, so a later spend at age ≥ 1
  is matched through the public tuple (another note of the same epoch with an amount within the width would match too).
  A spend at age 0 publishes nothing to match; what it sends on may still be followed when its amount can be worked out
  (finding L2).
- **Using the recipient's own slot** means the recipient's scan does not find the payment, which is griefing as well:
  without the opening from elsewhere the note is lost to them, and the stock wallet has no command to import an opening
  (Story 22.15).
- **Using the change slot instead** can leave the recipient's output honest `[INFERRED]`: the recipient then finds the
  payment as usual and has no way to read the other slot. Where the change is above 0, the price falls on the sender,
  whose own wallet can no longer recover that change from the chain; where it is 0 (an exact payment), nothing is lost.
- **What it adds:** the sender knows the opening anyway and could tell somebody off chain. On chain it needs no other
  channel, stays for ever, and comes with a commitment to check it against. No wallet rule on the recipient's side
  prevents it, and the stock wallet does not do it.

### A two-input payment says that no single note covered it (DW-1022)

📐 **Dated note, 2026-11-28 (Story 22.6, D-836) `[CANDIDATE]`:** a two-input payment (822 B, two `(city, owed, age)` tuples) tells an observer more
than that two notes were spent together. **The stock wallet builds it only when no single note it may use covers
`amount + owed + fee`** (`wallet/src/plonk_pay.rs`, `build_payment_plonk`; it never pads). Write `f1` and `f2` for the
stock fees of the one-input and two-input shapes (`f2 > f1`), `A' = amount_a − owed_a` and `B'` likewise, `v` for the
amount paid and `c` for the change. Neither spent note covered the payment alone, so `A' < v + f1` and `B' < v + f1`;
conservation gives `A' + B' = v + c + f2`. Therefore:

- **`v > max(A', B') − f1`**: the hidden payment is bounded from below;
- **`c < min(A', B') − (f2 − f1)`**, so also `c < min(A', B')`: the hidden change is bounded from above.

An observer has a note's amount when that note's age is 1 or more, through `owed` and the public `k(age)`, to within a
width that grows as the age falls (K-2; `bench/owed_age_pinning/`). A note spent at age 0 publishes `owed = 0` and so
gives no figure. With one such input, both bounds still follow from the other input's figure alone (`v > A' − f1` and
`c < A' − (f2 − f1)`, if `A'` is the one known); with two, there is no figure. The bounds assume the stock wallet: no consensus rule makes a wallet choose its notes this way.
Padding (always two inputs) would hide the mark at a cost in bytes and proving time; that choice is the founder's, and by his
order the small transaction comes first. This is about the statement as it is today; D-837's change to the statement
(Stories 17.26, 17.27) is not built.

📐 **Dated note, 2026-12-08 (Story 24.7a, P2; D-837, D-904, D-909) `[CANDIDATE]`; updated 2026-12-09: THE CUTOVER HAS LANDED (merge 27bd6c93), so the node, the keys and the wallet run D-837's statement now and everything on this page about what `(owed, age)` shows describes the statement BEFORE it (DW-2132).** The circuits (`circuits/plonk/payment/`, `payment2/`) have D-837's statement: the age and `k` are private and each spend publishes `(city, owed)` and no age. It read: "the node, the verification keys and the wallet still run the statement above until the later phases land, so everything on this page about what `(owed, age)` shows is true of the chain today. When they land, a spend shows **fewer links as its traffic grows, not none**: `owed` alone still falls in a width of amounts, the lower and upper bounds of the paragraph above still follow for a two-input payment from `owed` and the fee, and the epoch, the fee and the sizes are still public. Nothing here claims the linkage removed (`circuits/plonk/REGISTRY.md` §9; `docs/design.md` §3.3a).

### Accepted properties, written down rather than discovered later

- **The view tag cuts both ways.** It speeds an honest wallet's scan by 256×, and it speeds an
  adversary testing a candidate key by the same 256×. Monero accepted this knowingly. `[ACCEPTED]`
  ⚠️ *Measured 2026-09-27: the tag saves ~1% of the CPU of a scan, not 256×, because the ECDH precedes it (its saving is download, 2.6×); an adversary testing
  a candidate key pays the same ECDH, so it saves them ~1% of CPU too. The property is real and small. Heiko to re-read.*
  📐 *2026-11-28: the download saving named above ended with Story 16.9 (the dated note at the top of the page).*
- **Griefing is possible and undetectable in advance.** A recipient can prove to themselves that a note
  is malformed; they cannot prove it to anyone else. Zcash accepts the same. `[ACCEPTED — the founder's call]`
- ⛔ **The tag field size is the only irreversible choice here.** Everything else can change after
  launch. The output format cannot: a 1-byte view tag and a 32-byte lookup tag are different formats,
  and changing one post-launch is a hard fork. **Decide it at genesis or decide it by accident.**

### Heiko's statement on this construction

> I have found no flaw in this construction. I will not say it is secure; that is not a claim I am able
> to make. An external audit of the circuit and its binding under **I-9** is still required, and any
> circuit changed after that audit begins is audited again (**H-4**, NFR6).

## Measured for AGC (Story 1.6, 2026-09-27)

`[MEASURED]` on this repo's pinned toolchain (`toolchain/pins.env`, checked by `toolchain/check.sh`) on one shared laptop: Intel i5-1135G7,
4 cores / 8 threads, 15 GB, no GPU, with a VM, a browser and other sessions running. Code, method and the recorded run:
[`../bench/note_encryption/`](../bench/note_encryption/README.md). ⚠️ **`[CANDIDATE]`: built by the developer, not reviewed by Heiko, I-9 stands.**
The construction is D-17's. What D-17 leaves open is chosen here so it could be measured, and those choices are stand-ins for Stories 2.4 and 3.2 to decide
(the README lists them).

### The chosen scheme, named

| part | choice | source |
|---|---|---|
| **Key exchange** | ECDH on **Grumpkin**: `epk = esk·G` (32 B compressed); the shared secret is the x-coordinate of `esk·pk_d = ivk·epk`; `esk` is derived from the note's `rseed` (ZIP 212's shape) | Zcash Protocol Specification §4.20, in-band secret distribution; ZIP 212; parameters as Barretenberg's, via `ark-grumpkin 0.5.0` |
| **Cipher** | **ChaCha20-Poly1305**, an all-zero nonce, a 16 B tag; the key from a **BLAKE2b-256** KDF over the shared secret and `epk`. ⛔ The all-zero nonce is safe **only because the key is fresh per note**: `rseed` (which `esk` comes from) **must be 32 fresh random bytes for every note and never reused**, a wallet requirement for Stories 3.2 and 3.3 `[DERIVED]`. Reuse also repeats the note's commitment randomness (`note_r` comes from `rseed`), so two such notes of one value in one epoch have one commitment: they are linkable, and share one nullifier, so only one can ever be spent. | RFC 8439; RFC 7693; `zcash_note_encryption 0.5.0` (`NoteEncryption`, `try_note_decryption`) |
| **Detection** | a **1-byte view tag**: byte 0 of a 32-byte reserved tag field, the first byte of a BLAKE2b hash of the shared secret | Monero PR #8061 and research-lab issue #73 |
| **Binding** | **Story 2.4's in-circuit, domain-tagged Poseidon2 digest per output** over `epk ‖ ciphertext` (**`CT_LEN` = 88**) then the tag field, published as `ct_recipient` / `ct_change` and recomputed by the node; it does not prove the encryption | D-17; H-1; `circuits/payment/src/hash.nr`; measured below |

The crate has no view tag: the wallet derives the shared secret, compares one byte, and hands only the candidates to `try_note_decryption`.
`zcash_note_encryption` **0.5.0** (2026-09-15) is the first release whose `Domain` carries its byte sizes as associated types, so AGC's memo-free
40-byte plaintext fits; it removed the fixed 580-byte constants (the crate's `CHANGELOG.md`; source: [zcash_note_encryption](https://github.com/zcash/zcash_note_encryption)). It is twelve days old, and nothing here audits it.

### Bytes per output `[MEASURED]`, exact

| | bytes |
|---|---|
| note commitment (already in the transaction) | 32 |
| ephemeral key `epk` | 32 |
| tag field (byte 0 the view tag, 31 reserved) | 32 |
| note ciphertext: 40 B plaintext (`value` 8 + `rseed` 32) + 16 B Poly1305 | **56** |
| **the note encryption an output adds** | **120** |
| **the whole output record** | **152** |

A transaction (a payment and its change) carries 2 × 120 = **240 B** of encryption: **2.9%** of an 8,392 B transaction. D-17's "under 100 bytes an output" counted 88 B of it
(`epk` and ciphertext); the tag field it reserves adds the other 32. `design.md` §9 is recomputed with it: the 1B-wallet block is **388.5 MB** (was 386.7),
72.4% of D-25's 2²⁹ B ceiling.

### Scanning cost `[MEASURED]`, one thread

| stage, per output that is not ours | µs |
|---|---|
| decode `epk` (one square root) | 14.3 |
| **ECDH: one variable-base scalar multiplication** | **114.2** |
| view tag (one BLAKE2b) | 0.16 |
| **the view-tag path** | **128.7** |
| a matching output, whole `try_note_decryption` | 257.4 |

A whole 1B-wallet block (**92,592 outputs**, 8 of them ours), 4 paired reps (`results/2026-09-27.txt`), µs an output: the view-tag path **143.6 / 184.2 / 185.0 / 186.2**, full trial
decryption **190.3 / 186.9 / 187.1 / 186.6**. **The tag saved 0.2–1.4% in the three settled reps, and a true median of ~1.3% over all four** (the recorded run printed 1.1%: its `median()` returned the
upper of the two middle values for an even count, a harness bug since fixed). **Rep 0's 24.5% is the harness, not the tag:** the tag scan runs first in every pair and this machine is fast for its first
~10 s of a scan and then settles slower, so rep 0's tag scan ran in the burst and its full-trial scan after it. That order is a known limitation, stated and not changed. Over **60 pairs**
(`results/2026-09-27-quick-60reps.txt`, a 2,000-output block) the median saving is **−0.9%**, single reps −13.8% to +36.5% (the extremes where the machine changes speed), the tag faster in 23 of 60: **no measurable
saving in CPU, within a few percent either way.**

**Two speeds, and how the figures relate.** Stage costs and short scans: **125–129 µs** an output; a scan that has run ~10 s settles at **~185 µs** (60-rep file: 12 of 60 reps below 140 µs, 45 at or above 170,
median 184.9; best 126.7 tag, 126.0 full trial). The machine, not the code or the block size. The derived figures below use **126.7 µs (best) and 185.0 µs (sustained, the median of the block run's settled reps)**;
a first draft used 127.4 µs from a 60-rep run that was not saved. "13.3 s at best" is the fastest whole-block rep recorded (rep 0, 143.6 µs, between the two speeds); "11.7 s" is 92,592 × 126.7 µs,
the burst rate applied to a whole block, **which no whole-block run reached**; 17.1 s is the settled whole-block median. The measured full-trial cost (~187 µs) is the same order as ChainSafe's 5,000
outputs a second (200 µs) in a browser, the figure D-17's ~3.7 h/day was derived from.

`[DERIVED]` by `bench/note_encryption/throughput.py` from those µs and `design.md` §9's block rate, for a wallet that scans every block. **Two outputs a transaction (a payment and its change); the coinbase and
city-payout outputs of a block are not counted.** Downloads count the 32-byte `epk` and the tag byte of every output (33 B) plus the 56-byte ciphertext of the ~1/256 that pass the tag; without the tag, `epk` and
ciphertext of every output (88 B). Neither counts the 32-byte commitment a wallet needs to keep its own Merkle paths, which both modes need.

| wallets | outputs a block | CPU a block (tag) | core-minutes a day: with the tag (without) | download a day: with the tag (without) |
|---|---|---|---|---|
| 1M | 92 | 0.01–0.02 s | 0.1–0.2 (0.1–0.2) | 2.2 MB (5.8 MB) |
| 10M | 926 | 0.12–0.17 s | 1.4–2.1 (1.4–2.1) | 22 MB (59 MB) |
| 100M | 9,260 | 1.2–1.7 s | 14–21 (14–21) | 222 MB (587 MB) |
| **1B** | **92,592** | **11.7–17.1 s** | **141–206 = 2.3–3.4 h (140–208 = 2.3–3.5 h)** | **2.21 GB (5.87 GB)** |

### What D-17 and this document derived, against what was measured

| derived | measured |
|---|---|
| "under 100 bytes per output" | **88 B** (`epk` + ciphertext) holds; the 32-B tag field D-17 reserves is on top: **120 B**, 152 with the commitment |
| "below 1% of a ~15 KB transaction" | **2.9% of an 8.4 KB one** (240 of 8,392 B). Small, not under 1% |
| ~255 of 256 outputs discarded "before any elliptic-curve work" | **Not possible.** The tag is a hash of the ECDH secret. Decode + ECDH are 99.8% of a non-matching output's cost |
| a scanning wallet "fetches byte 0" | it also needs **`epk`**, to derive the tag: **33 B an output** |
| ~96 MB a day downloaded with the tag, at 1B | **2.21 GB** `[DERIVED]` (92,592 × 33 B × 720 blocks at 120 s, the same a day at 60 s, + 15 MB of ciphertexts for the ~1/256) |
| ~2 minutes a day of CPU with the tag | **2.3–3.4 core-hours** (126.7–185.0 µs) |
| ~3.7 hours and ~7.6 GB a day without the tag | **2.3–3.5 core-hours** (126.0–186.9 µs: agrees with 3.7 h within the machine's two speeds) and **5.87 GB** (88 B an output, not the ~116 B assumed) |
| the tag's value: ~256× less work | **~1% less CPU; 2.6× less download** (5.87 → 2.21 GB a day). Its benefit is download, not CPU |
| "the view tag speeds an adversary 256× too" | ~1% of CPU: an adversary testing a candidate key pays the same ECDH |

📐 *2026-11-28: the "2.6× less download" row above is a measurement of a wallet that fetches only the survivors' ciphertexts. The wallet has fetched every ciphertext since Story 16.9 (the dated note at the top of the page).*

📐 **Why, and why it is not a flaw in D-17's format.** Any scheme that hides the recipient from everyone else needs the recipient to do one
key-agreement per output on first contact: without it there is nothing only they can compute. Monero's view tag helps because it skips a *second*
curve operation (deriving the one-time key); here the only thing after the ECDH is a KDF and an AEAD attempt: about 1–2 µs of ~129 (the KDF alone is 0.18; the rest is the measured difference between the two modes). `zcash_note_encryption`'s own
`BatchDomain::batch_ka_agree_dec` documents it: same-key scalar multiplications *"dominate batched trial decryption"*. **The format decisions all stand:**
the 32-byte field, byte 0 the tag, no memo, Grumpkin, the hash binding. What changes is the reading of *why the field is 32 bytes*: it is where the scan cost
is actually removed, not "later, as pure speed".

### What would move it `[CANDIDATE]` — for the founder; none of it decided. The full analysis, with its arithmetic, is Q-C28 in `open-questions.md`.

- **Nothing, if scanning stays a desktop, always-online activity up to ~100M wallets:** 14–21 core-minutes and 222 MB a day. That is a desktop statement, not a phone one (222 MB a day is ~6.6 GB a month of mobile
  data; no phone was measured), and it is for a wallet that never falls behind: **catching up on one year of blocks at 100M wallets is 86–125 core-hours and 81 GB.** The wall is at 1B (2.3–3.4 h and 2.2 GB a day).
- **⚠️ D-26 / I-10:** at D-25's 2²⁹ B ceiling a single party could impose **3.2–4.7 core-hours and 3.1 GB a day on every wallet with no real usage** (127,948 outputs a block). D-25's median rule means only a sustained
  >50% miner can get there (~2 years, D-30 item 4); a minority party is bounded by the working width. I-10 is written about node cost; whether it extends to wallets is the founder's call (Q-C28).
- **Tag lookup** (Option C, the hybrid above): scans only first contacts. It is the only lever that removes the per-output multiplication for repeat
  senders, and the reserved 31 bytes exist for it. It has no specification yet, and `[DERIVED]` a node that serves it learns which tags a wallet asks for.
- **A cheaper key exchange.** A control, **not AGC**: X25519 (`curve25519-dalek`) does the ECDH in **47.5 µs against Grumpkin's 128.7 for decode + ECDH: 2.7×.** ⚠️ **That compares hand-optimised,
  constant-time `curve25519-dalek` with generic, variable-time `ark-ec`, so implementation quality is part of the ratio.**
  D-17 chose Grumpkin because its group operations are native inside a BN254 circuit; **D-17 also binds only a hash, so the circuit never touches the exchange**, and that
  reason may not apply to it as written. `[DERIVED]` Consensus never parses `epk` or the ciphertext either (a node checks lengths and recomputes the hash). Whether that makes the curve
  a wallet convention rather than a genesis constant is `[CANDIDATE]`, not established: it holds only if no in-circuit use of the exchange is ever intended, and even then the curve is part of
  every address, so every sender's wallet must share it and changing it is a coordinated migration of every wallet, not a free tuning. **D-17 (the founder's) stands until the founder reopens it.**
  ✅ **Heiko (D-33 item 7): no in-circuit use of the exchange is intended.** D-17 binds only a hash; a circuit that proved the encryption would have a new vk.
- **Tuning.** ark-ff's x86-64 assembly ran at 0.75–0.81× the time in paired runs. **Unmeasured cheap levers:** an **uncompressed `epk`** (removes the ~14 µs square root, 11% of a scan, for +32 B an output) and **batch
  inversion** of the ~5 µs affine normalisation (the crate's `BatchDomain` is the hook); GLV and lock-step ladders too. ⚠️ **The uncompressed `epk` is a wire-format change, not tuning** `[DERIVED]`
  (152 → 184 B an output, `CT_LEN` 88 → 120). ✅ **Decided by D-33 item 7: rejected, `CT_LEN` is 88**; D-33 item 8 lets Story 2.6's endpoint serve `epk`
  uncompressed as an option, the wallet checking the served `y` against the `x` on chain. Batch inversion changes no byte.
- ⛔ **Not an option: giving a scanning server the `ivk`.** It would show that server every payment the wallet receives, and this story's `Never` forbids a scheme that makes the recipient trust a server to find payments.

### Binding the ciphertext in the payment circuit `[MEASURED on circuits/payment, pinned nargo and bb]`

**The binding is Story 2.4's**, in `circuits/payment/`: for each output, an **in-circuit, domain-tagged Poseidon2 digest** (`hash_ciphertext` under `TAG_CIPHERTEXT`, H-1, D-22) over
`CT_LEN` ciphertext bytes followed by the 32-byte tag field, checked against the public inputs `ct_recipient` / `ct_change`. **The circuit's input is Story 2.4's; the node recomputes
each digest natively from the transaction's bytes and rejects on a failed proof, which is Story 2.6's** (with Story 2.5's library). This story hands Story 2.4 what it was blocked on (D-32 item 3):

- **`CT_LEN` = 88** `[DERIVED from the measured layout]`: **`epk` (32) ‖ the AEAD ciphertext (56)**, then the tag field. **`epk` must be inside the bound bytes:** nothing else in a
  transaction binds it, so outside them any relay could replace it and the recipient could neither detect nor decrypt the note, which is griefing by a third party and not the
  sender-burns-their-own-money griefing D-17 accepted.
- Story 2.4's non-proof formula, `216 + 2 × CT_LEN`, gives **392 B**, which **agrees exactly** with this story's itemisation (nullifier 32, root 32, epoch 4, accounting 12, fee 8, 2 × 152).

Measured in a **scratch copy** of `circuits/payment` with `CT_LEN` set to 88 (`bench/note_encryption/bind/payment.sh`, `results/2026-09-27-payment-ct88.txt`; the tree itself is not
edited, since its vk and known answers move with `CT_LEN` and it awaits its operator): **Story 2.4's own `spends.rs` passes 15 of 15**, among them a ciphertext or tag field swapped after
proving is rejected, a valid spend verifies under D-22, and the accepted case (a ciphertext that does not decrypt) still verifies; **6,682 gates (6,866 at the placeholder 100),
`log_circuit_size` 13, a 7,616 B proof**, so **8,008 B a transaction uncompressed (8 B over D-18's 8,000 B)**. ✅ **D-33 (2026-09-27) set `CT_LEN` = 88 in `circuits/payment` itself,
and its wire form (points compressed, pairing object not sent) makes it a 6,528 B proof and 6,920 B a transaction** `[MEASURED]`; "8 KB" is 8,000 B. Every digest is computed by Story 2.4's harness, never by a copy of its Poseidon2. **The binding does not make the
ciphertext correct**, only unalterable: a sender who encrypts the wrong amount still burns their own note (D-17's accepted griefing).

*A labelled alternative, not AGC's binding:* one node-supplied, transaction-wide BLAKE2b `ct_binding: pub Field` on the superseded `archive/experiments/money-flow/noir/pay` (`bind/bind.sh`: 9,025 → 9,026
gates, `log_circuit_size` 14 and the 8,000 B proof unchanged; one ciphertext bit flipped fails verification). It is recorded only as an input to Story 2.4's pending operator action on
the shape of the digests. It would itself be **a new public input** (Story 2.4's `Ask First`), and a consensus hash is never "any hash": it must be collision-resistant, domain-tagged
and frozen byte for byte.

### The tests, run `[MEASURED]`

`cargo test --release --locked` in `bench/note_encryption/`: **46 tests** (36 before review pass 2 added the harness's argument and block-bound tests; review pass 3 added the 88-byte layout test and the repeated-position test; a follow-up review the test that ties `throughput.py`'s sizes to the crate). Each row of the story's edge-case matrix: a recipient scanning a block of others' notes finds **exactly their own**, in both modes, with
the amounts back exactly; a wrong key gets nothing and the **AEAD itself** refuses it; bytes that do not parse are skipped, never a panic (empty, short, long, the identity, `x = p` and above with the flag bits clear,
an `x` with no square root, a flipped ciphertext bit), with **exact** counts per mode. `ScanStats.malformed` means different things in the two modes, on purpose: the view-tag scan decodes `epk` and counts a bad one as
malformed; full trial decryption hands it to the crate, which returns `None`, and counts it as a decrypt attempt (a pre-decode there would change the cost it measures). ZIP 212's check (a note must reproduce its own `epk`)
is tested with an output built by hand that passes every other check. D-17's griefing case (a commitment to 100, a ciphertext saying 5) is caught by the recipient's commitment check and credits nothing. `ct_binding()` (the labelled alternative above) has
its own tests: any single bound byte of either output changes it, a swap or a dropped output changes it, its top byte is 0, and it matches a **known-answer vector from an independent BLAKE2b (Python's `hashlib`)**.
Keys that are the identity or zero cannot be built.

**Mutation checks, `[MEASURED]`, recorded (`mutants.sh`, `results/2026-09-27-after-review.txt`):** 13 deliberate breakages of the code, each in a scratch copy: 12 are caught by a test, and one survives because
it is equivalent (a record parser that accepts a longer record; the fixed-size conversion refuses it anyway). They include the crate's own ZIP 212 check switched off. An earlier claim that "six breakages are each caught"
was made from by-hand runs that were not recorded; the script supersedes it.

### What was not measured, and what is owed

- **A phone.** Everything is one x86-64 laptop with two speeds (Q-C6's twin). **Constant-time Grumpkin** (a wallet's `ivk` is secret; `ark-ec`'s multiplication is not constant-time and a safe one is slower).
- **The real note commitment** (Poseidon2 in Noir; a BLAKE2b stand-in here), which runs only on candidates. **The real transaction format** (Story 2.6): the ~88 B of non-output fields behind the 8,392 B are `[DERIVED]`.
- **Heiko** has not seen the concrete choices (the KDF and tag derivations, the plaintext layout, `rseed`) or the two corrections above. **His 2026-09-22 paper review stands as written: no flaw found, not certified.** Nothing here claims a soundness flaw.

## What is still needed before this is a decision


- [x] ~~Heiko's soundness review of the chosen scheme and its circuit binding~~ — done on paper,
      2026-09-22: no flaw found, not certified. External audit (I-9) still required.
- [x] ~~**the founder: the tag field size at genesis**~~ — 32 bytes reserved, byte 0 the view tag (D-17, 2026-09-22).
- [x] ~~**the founder: accept griefing**~~ — accepted (D-17).
- [x] ~~**Measured** bytes per output and scan cost for AGC~~ — 2026-09-27, `bench/note_encryption/`, D-32: 120 B an output; 126.7–185.0 µs to scan one.
- [x] ~~`design.md` §9's 1B-user throughput table recomputed~~ — 2026-09-27: 8,392 B a transaction, 388.5 MB a block.
- [ ] **Heiko: the concrete choices the measurement needed** (KDF, tag derivation, plaintext layout, `rseed` derivation) and the two
      corrections above (the tag's "256×"; the curve's in-circuit reason). No soundness flaw is claimed; these were not reviewed.
- [ ] **the founder: what to do about the scan cost at 1B wallets** (D-32, Q-C28): ordinary for an always-online desktop wallet through ~100M, not for catching up, a phone, or a party filling blocks (D-26); a decision, not a defect.

## The D-234 format (Story 14.6, written BEFORE the code, for Heiko to read)

`[CANDIDATE]`. D-234 section 1 and 2 rule WHAT is on the wire; this section chooses what D-234 does not spell out (the cipher, every input to the KDF, the view tag's inputs, where `esk` comes from). **Nothing here is live**: the node takes 6,920 B payments until Story 14.8. The code is `wallet/src/plonk_enc.rs`.

**What is on the wire (D-234 section 2, unchanged by this story):** one `epk` (32 B) per transaction; per output a 40 B ciphertext (`value` 8 LE + `rseed` 32) and a 1-byte view tag; each output's digest binds `epk || ciphertext || tag`, 73 B. Output 0 is the recipient's, output 1 the change.

| part | choice |
|---|---|
| ephemeral key | **one `esk` per transaction, drawn fresh from the operating system's CSPRNG, never derived from an `rseed`** (the old format derived `esk` from the note's `rseed`, ZIP 212's shape; two outputs now share one `esk`, so it cannot come from either `rseed`). `epk = esk * G` on Grumpkin, 32 B compressed (arkworks' form, as `enc.rs`). A repeated `esk` repeats the shared secret for every recipient it was used with, so it (a) links the transactions publicly by equal `epk`, (b) repeats the view tag of any output with the same recipient and the same index, a second public link, and (c) turns one leak of `esk` into a test of any candidate recipient address against every transaction that reused it, with a full read of the outputs of the addresses that match (a leaked `ss` opens that one recipient's outputs in every such transaction; with a fresh `esk` each, a leak is confined to one transaction). It does not repeat a keystream (the key binds the output's commitment, which differs between outputs) and it does not weaken the authentication, which is the commitment comparison alone (DW-822, corrected by Story 16.2: `docs/security/zk-and-encryption-arguments.md` B.4). It is still a wallet requirement, tested by the builder drawing it from `OsRng` and by a test that two builds never share an `epk`. |
| shared secret | `ss_i = x(esk * pk_d_i)` for output `i`'s recipient key, the x-coordinate as 32 B little-endian, as the old format. The format allows the recipient to compute `x(ivk * epk)` once per transaction (one scalar multiplication), whatever the number of outputs: the saving D-234 section 1 counts. The scanner today does one per output, so two a payment, and a second one for each tag survivor (`wallet/src/scan.rs`, `pass_one`): the saving is not yet realised there, and no byte of the wire changes if it is (`docs/security/zk-and-encryption-arguments.md` B.5). A payment to oneself has `ss_0 == ss_1`, which is exactly why the next two rows bind the index. |
| KDF | `key_i = BLAKE2b-256(personal "AGC_note_kdf2", ss_i || epk || index_i || cm_i)`, where `index_i` is ONE byte (0 recipient, 1 change) and `cm_i` is the output's 32 B commitment as the wire carries it (big-endian field element). **Every input is bound: the shared secret, `epk`, the output index and the commitment** (D-234 section 1's condition). |
| cipher | `ciphertext_i = plaintext_i XOR first 40 bytes of BLAKE2b-512(key = key_i, personal "AGC_note_ks2", empty message)`. A keyed BLAKE2b is a PRF; one 64 B block is more than the 40 B needed; there is no nonce because `key_i` is unique per (transaction, output, commitment) by construction. **No authentication tag**: the plaintext is authenticated by the commitment check below. |
| view tag | `tag_i = BLAKE2b-256(personal "AGC_vtag2", ss_i || epk || index_i)[0]`. It binds the index so that two outputs of ONE transaction to the SAME recipient (a payment to oneself) carry different tags (1 in 256 collide by chance), instead of equal tags that would link them on the public record. It does not bind the commitment: the wallet filters on it BEFORE it needs the commitment's bytes (a recipient-side saving of nothing today, kept so a compact-block format can drop the commitment from the filter pass). |
| authentication | **the recipient recomputes `cm = Poseidon2(TAG_NOTE, pk, value, note_r(rseed), epoch)` from the decrypted plaintext and its own `pk`, and compares it with the output's commitment; a mismatch DROPS the note.** This is the whole authentication (the AEAD tag is gone). A flipped ciphertext bit decrypts to a different plaintext, hence a different commitment, hence a drop; a wrong index or a wrong commitment changes `key_i` and decrypts to garbage, hence a drop. Never accepted as a different note: the accepted note is the one whose commitment the chain holds. |
| `r`, `rseed` | `note_r(rseed)` exactly as `enc.rs` (BLAKE2b, top 3 bits cleared). `rseed` is 32 fresh random bytes per output, as before. |

**What an observer can link (the stop rule's question).** Per transaction an observer sees one `epk` shared by both outputs (D-234 accepted that: Monero does the same), two 40 B ciphertexts that are pseudo-random bytes, and two 1-byte tags that are 8 bits of a hash of a secret. Binding the index in the tag and the KDF adds no linkage; leaving it out WOULD (equal tags for a self-payment). The commitment is public already. No choice here lets an observer without `ivk` test a candidate recipient better than the 1-in-256 view-tag filter does (the same ECDH precedes it, `docs/note-encryption.md` D-32).

**Failure classes, named so the tests can answer them.** (1) Two ciphertexts under one keystream: `key_i` repeats iff `(ss, epk, index, cm)` repeats; the index separates the two outputs of a transaction (a self-payment), `epk` separates transactions, and `cm` is the only separator if an `esk` were ever repeated. (2) A note accepted as a different note once the tag is gone: only if a different plaintext hashes to the output's commitment, a Poseidon2 collision. (3) A recipient that is griefed: a sender can still encrypt a wrong amount under a right commitment, which the recipient drops (D-17's accepted griefing; unchanged). `ark-ec`'s scalar multiplication is variable-time and `ivk` is secret (Heiko's DW-814 on the verifier says the same of arkworks): stated, not fixed.

**Recovery from seed.** Everything needed is `ivk` and the address key `pk`, both derived from the seed (`keys.rs`); `esk` is not needed by a recipient. A wallet rebuilt from the seed scans the chain, finds its notes by the tag, and recovers every note's `value`, `rseed` (hence `r`) and the epoch from the transaction. Its own change notes are found the same way: the change is encrypted to its own `pk_d`.

## The pair-key format (D-848) (Story 24.7, written BEFORE the code)

`[CANDIDATE]`. D-848 item 2 rules the construction, D-901 amends it (the proof binds the trailer, handshake randomness is fresh, the tag rules), D-902 gives each network its own keys, D-904 item 4 and D-907 item 1 make both tags 4 bytes. This section chooses what those records do not spell out: the labels and personalisations, the cipher, the depths, the window and the bound.

**Status. Nothing here is on a live path.** It is a library (`wallet/src/pair.rs`, `wallet/src/pair_state.rs`) beside the running wallet; no `agc-wallet` command reaches it and no node reads it. **AGC payments are not protected by it today:** the running format is the D-234 format above, and D-804's accepted limit (record now, decrypt later) stays true until Story 24.7a lands. (Story 24.7a's circuits phase has moved the proving circuits to the new statement, with the trailer hash in slot 0's digest; the keys, the node and the wallet follow in this story, so this paragraph is unchanged until they do.) **The handshake trailer is bound by the payment proof only from Story 24.7a** (D-901 item 1); until then nothing stops a relay from stripping or replacing it. AGC is not called quantum-safe (D-844), and nothing here has had external review (I-9).

### Keys

Every long-term secret derives from the BIP-39 seed (`seed = to_seed("")`, 64 B) by `HMAC-SHA512(key = label, message = seed)`. The label is chosen by one function of `(network, role)`, exhaustive and with no default (D-902): `AGC/v1/wallet/<net>/<role>`, `<net>` one of `main`, `test`, `local`, `<role>` one of `spend`, `view`, `award`, `kem`, `change`. The genesis id is not absorbed. MainNet's labels are new too, so no key used before D-902 is a MainNet key.

| role | secret | from the HMAC output |
|---|---|---|
| `spend` | `sk` | bytes 0..31, a 248-bit big-endian field element (unchanged rule) |
| `view` | `ivk` | all 64 B, reduced mod Grumpkin's scalar field (unchanged rule) |
| `award` | `sk_C` | bytes 0..31; the message is `seed ‖ C` (unchanged rule) |
| `kem` | the ML-KEM-512 seed `d ‖ z` | all 64 B (FIPS 203 `ML-KEM.KeyGen_internal(d, z)`) |
| `change` | the change secret | bytes 0..32 |

**Key separation (D-900 item 3, as D-901 item 3 reads it).** The `kem` and `change` secrets are HMACs of the seed under their own labels. No function that derives them, or `ivk`, takes `sk` or `sk_C`. A holder of `sk` and every `sk_C`, with the whole chain, opens no ciphertext of this format. 📐 **Dated note, 2026-12-09 (Story 24.7a, P7b; Heiko's read) `[CANDIDATE]`:** "`sk` alone names no spend" holds for **encrypted notes only**. A coinbase, a Foundation payment and a stage release are not encrypted: their opening `(pk, amount, r, stamp)` is derivable from public block data (`wallet/src/scan.rs`, "Public notes"; `node/base_layer/core/src/blocks/agc_block/notes.rs`), so `r` is public for them, and a holder of `sk` computes `H(TAG_NULLIFIER, sk, commitment, r)` for each of their commitments and finds their spends in the nullifier set. A revealed `sk` therefore still names the spends of every public note under that key (and a release note sits under its award's own key, `sk_C`, which names its spend when revealed).

### The pair address

`base58( version 1 ‖ pk 32 ‖ pk_d 32 ‖ ek 800 ‖ checksum 4 )`, 869 B before base58. `version` is the address version byte already defined (`keys::address_version`); `checksum` is the first 4 bytes of `SHA-256(SHA-256(the 865 bytes before it))`. `ek` is the ML-KEM-512 encapsulation key. A reader refuses: another length, an unknown version, a bad checksum, a `pk` that is not a canonical field element, a `pk_d` that is not a usable Grumpkin point, and an `ek` that fails FIPS 203's encapsulation-key check (section 7.2). The 69 B address of the running wallet is unchanged.

### Sizes (FIPS 203, ML-KEM-512)

| thing | bytes |
|---|---|
| encapsulation key `ek` | 800 |
| decapsulation key (expanded form; the wallet stores only the 64 B seed) | 1,632 |
| ciphertext `kem_ct` | 768 |
| shared secret `ss_kem` | 32 |
| handshake trailer `epk ‖ kem_ct` | 800 |
| an output: ciphertext + tag | 40 + 4 |

### The handshake (once per payer and payee)

The payer, with the payee's pair address:

```text
esk     = 64 FRESH bytes from the operating system's CSPRNG, mod r (never zero, never from the seed)
epk     = esk * G                                  (Grumpkin, 32 B compressed, as D-234)
ss_dh   = x(esk * pk_d)                            (32 B little-endian)
kem_ct, ss_kem = ML-KEM-512.Encaps(ek)             (FRESH randomness, the crate's ordinary encapsulation)
trailer = epk ‖ kem_ct                             (800 B)
pair_key = BLAKE2b-256(personal "AGC_pair_v1", ss_kem ‖ ss_dh ‖ kem_ct ‖ epk ‖ pk ‖ pk_d ‖ ek)
```

The combiner has X-Wing's shape: both shared secrets and the transcript (the ML-KEM ciphertext, the Grumpkin `epk`, the recipient's three public keys). Every input has a fixed length, so the concatenation parses one way. The payee computes `ss_dh = x(ivk * epk)` and `ss_kem = Decaps(dk, kem_ct)`, then the same hash.

**Nothing per handshake derives from the seed.** Receiving needs only the seed. **ML-KEM's decapsulation never fails** (implicit rejection): a ciphertext made for someone else gives a pseudo-random secret. It is never treated as success: only the commitment check below accepts a note, and a pair is recorded only after such a match.

### Per output

The note plaintext, `r = note_r(rseed)`, the commitment and the authentication are D-234's, unchanged: `plaintext = value u64 LE ‖ rseed 32`; `ciphertext = plaintext XOR` the first 40 bytes of `BLAKE2b-512(key = key, personal "AGC_note_ks2")`; a note is accepted only if `Poseidon2(TAG_NOTE, pk, value, note_r(rseed), epoch) == cm`.

```text
recipient output, counter n (u64; 0 is the handshake's own payment):
  key = BLAKE2b-256(personal "AGC_pair_key", pair_key ‖ n u64 LE ‖ cm)
  tag = BLAKE2b-256(personal "AGC_pair_tag", pair_key ‖ n u64 LE)[0..4]

change output (no handshake, no counter):
  key = BLAKE2b-256(key = change secret, personal "AGC_chg_key", cm)
  tag = BLAKE2b-256(key = change secret, personal "AGC_chg_tag", cm)[0..4]
```

- The wallet also indexes a pair by `BLAKE2b-256(personal "AGC_pair_id", pair_key)`; it is never sent or stored on the chain.
- **The key binds the commitment `cm`.** A repeated counter repeats the tag (it links) and never repeats a keystream.
- **Both tags are 4 bytes** (D-904 item 4, D-907 item 1): tags of two widths would say which output is the change.
- **Nothing depends on the output's slot** (Story 22.3, D-837 item 2). A wallet tests every output against its change tag and its pair tags, and the wallet that builds a payment draws the slot of the change with the operating system's random generator, one unbiased bit for each payment (`wallet/src/pair_pay.rs::choose_slot`), so neither the slot, nor a width (both tags are 4 bytes), nor a length says which output is the change. The change is still committed to the spent note's own key, in whichever slot (D-907 item 2). The handshake trailer belongs to the payment: slot 0's digest absorbs its hash whichever role slot 0 holds, so with the change in slot 0 the recipient, in slot 1, still finds the handshake and its note (`Payee::read_handshake` reads the counter-0 tag among ALL the payment's outputs). **One mark remains:** a recipient tag repeats if a counter repeats (two live copies of one store) and a change tag never does (it hashes `cm`), so in that already linked case the repeating output is the recipient's (D-907 item 1). This says the slot no longer labels the change; it does not say payments cannot be linked.
- A sweep's zero change is sealed under a change secret drawn fresh and thrown away: nobody holds it.
- There is no `epk` per output and no view key exchange for a repeat payment: a repeat is two keyed hashes.

### What the wallet keeps, and its rules (D-901 item 4)

| choice | value | why |
|---|---|---|
| window `W` | 32 tags past the highest matched counter | the payer may have `W − 1` payments outstanding |
| confirmation depth | 10 blocks | a pair key is used for a repeat only once its handshake is this deep |
| look-back for a new pair | 1,440 blocks | a day at the 60 s target; the node refuses a deeper rewind |
| idle pairs kept | 10,000 | a pair is idle until a payment past the handshake's own is found on it |

**Payer.** Per payee: the pair key and the next counter. A repeat payment is made only if the handshake is confirmed and the next counter is at most `W − 1` above the highest confirmed one; otherwise the payment is a new first payment with a new handshake. **After any restore, from an old file or from the seed, or on a new device, the payer discards every pair key and counter and handshakes anew** (D-901 item 3). No counter is resynchronised from the chain.

**Payee.** Per pair: the pair key and the highest matched counter; it watches every tag from counter 0 to the highest plus `W`.

- A counter advances only on a commitment match, never on a tag alone.
- A handshake seen again changes nothing.
- Past counters stay matched; a repeated counter is accepted and its note kept.
- One tag may belong to several pairs; each is tried.
- A trailer that does not parse is skipped and counted, one that is not for this wallet matches no commitment; either way the scan goes on.
- Idle pairs are bounded. Beyond the bound the idle pair whose handshake note is worth least (the oldest among equals) is forgotten: its note stays, the wallet counts what it forgot, and a scan from the start with a larger bound finds that pair's later payments. A pair for which a repeat has been found is never forgotten. ⚠️ The bound is applied after each block and the look-back runs after the scan, so over the bound a pair whose only repeat was mined before its handshake can be forgotten before that repeat is seen; a scan with a larger bound finds it.
- A reorganisation can mine a repeat before its handshake, so each new pair is also looked for backwards, 1,440 blocks before its handshake.

**A restore from the seed** scans the chain from the start: it finds every handshake made to it, then follows each pair's window until no window holds a further payment, and finds every change output by its tag. The idle bound above applies during a restore too: if the wallet counts a forgotten pair, scan again from the start with a larger bound.

### What an observer can link, and the limits

- A first payment carries a trailer, so it is visibly a first payment between some pair. Whose, the trailer does not say, on the assumption that ML-KEM-512 and the Grumpkin point hide the recipient.
- A recipient tag repeats only if a counter repeats. **Two live copies of one wallet file (or a copied pair state) link their payments**: both use the same pair key and counters, so equal tags appear on the chain. The keystreams still differ.
- In that linked case the repeating output is the recipient's: a change tag hashes `cm` and never repeats (D-907 item 1).
- A leaked pair key opens every recipient output of that pair, past and future: there is no ratchet. A leaked `ivk` together with the ML-KEM seed (or the BIP-39 seed) opens everything received. A leaked change secret opens every change output of the wallet, past and future.
- `ss_dh` falls to a quantum computer; the pair key then rests on `ss_kem` alone. Published history is protected only if ML-KEM-512 holds.
- Anyone who pays the fee can make a payee keep a pair. The bound covers idle pairs only; a second payment makes a pair permanent.
- A counter reordered by a reorganisation deeper than the confirmation depth can fall outside a known pair's window; a scan from the start looks again only around each handshake.
- **Constant time is not claimed** (DW-814, extended to this format): `ark-ec`'s scalar multiplication is variable-time on `ivk` and `esk`, and the ML-KEM crate's own constant-time intent was not checked here.

## Sources

- [Monero research-lab issue #73 — view tags](https://github.com/monero-project/research-lab/issues/73)
- [Monero PR #8061 — add view tags to outputs](https://github.com/monero-project/monero/pull/8061)
- [View tags: how one byte reduces sync times 40%+](https://localmonero.co/knowledge/view-tags-reduce-monero-sync-time?language=en)
- [ZIP 307 — Light Client Protocol for Payment Detection](https://zips.z.cash/zip-0307)
- [zcash_note_encryption](https://github.com/zcash/zcash_note_encryption)
- [ChainSafe — Zcash web wallet feasibility (5,000 outputs/s trial decryption)](https://research.chainsafe.io/featured/Publications/Zcash-web-feasibility/)
- [Aztec — Note Discovery](https://docs.aztec.network/developers/docs/foundational-topics/advanced/storage/note_discovery)
- [Aztec — Note discovery summary](https://hackmd.io/@aztec-network/B1jIE330h)
- [Liu & Tromer — Oblivious Message Retrieval](https://eprint.iacr.org/2021/1256.pdf)
- [PerfOMR (USENIX Security 2024)](https://www.usenix.org/system/files/sec24fall-prepub-824-liu-zeyu.pdf)
- [Beck et al. — Fuzzy Message Detection (CCS 2021)](https://www.cs.umd.edu/~imiers/pdf/fuzzy.pdf)
- [Grumpkin — cycle with BN254 (ark-grumpkin)](https://docs.rs/ark-grumpkin/)
- [Grumpkin in gnark-crypto](https://pkg.go.dev/github.com/consensys/gnark-crypto/ecc/grumpkin)
- [noir-aes — AES-128 ~380k constraints vs 4–6k for GMiMC/Hydra](https://github.com/TaceoLabs/noir-aes/blob/main/README.md)
- [Zcash Protocol Specification — §4.20 in-band secret distribution (Sapling and Orchard)](https://zips.z.cash/protocol/protocol.pdf)
- [ZIP 212 — derive the Sapling ephemeral secret from the note plaintext](https://zips.z.cash/zip-0212)
- [RFC 8439 — ChaCha20 and Poly1305 for IETF protocols](https://www.rfc-editor.org/rfc/rfc8439)
- [RFC 7693 — the BLAKE2 cryptographic hash and MAC](https://www.rfc-editor.org/rfc/rfc7693)
- [Story 1.6's measurements — `bench/note_encryption/`](../bench/note_encryption/README.md)
- [FIPS 203 — Module-Lattice-Based Key-Encapsulation Mechanism](https://csrc.nist.gov/pubs/fips/203/final)
- [X-Wing — a general-purpose hybrid post-quantum KEM](https://datatracker.ietf.org/doc/draft-connolly-cfrg-xwing-kem/)
