# The AGC wallet — behavioural UX specification

> **Story 3.0.** Consumed by Stories 3.1 (form and layout), 3.3 (send flow), 3.4 (true value and preview) and
> 3.5 (city picker). **It specifies what the user is told and what the wallet does, never how it is styled.**
> ⛔ No colour, typography, layout, icon or widget commitment is made here, and none may be inferred. Every
> flow below must be buildable as plain lines of text in a terminal and equally as a GUI.
>
> **Decided inputs this document applies, and does not reopen:**
> - **D-18 (founder, 2026-09-22):** CLI first. Flows are behavioural so a GUI can follow without reopening them.
> - **D-49 (founder, 2026-10-04):** Q-C7 closed: **a wallet-level default city, overridable per spend.**
> - **D-52 (founder, 2026-10-05):** (a) epochs are shown as **a duration plus a calendar date, never an epoch number
>   in the primary UI**; (b) demurrage language is **civic: lead with where the value went, and name the chosen
>   city in the same view as the amount.**
> - **D-7:** flat 0.5% a month, no refresh. **D-16:** a zone is fixed forever. **D-45:** a city's funds never decay.
> - `docs/design.md` §4.5, §4.6, §3.1, §7; `docs/economy.md`.

> ⛔ **EPISTEMIC STATUS (D-58, Ege).** This file previously carried **no** markers while eleven other
> files in `docs/` use the corpus convention — so the founder's ratified framing and one dev session's opinion
> were typographically indistinguishable. ⭐ *"Uniform appearance over non-uniform evidence"* — the same
> harm as a green suite with four deletable rules. **It binds as a DEFAULT, never as an AUTHORITY:** a
> downstream dev must follow it rather than reinvent it, and must be able to see what it may not rely on.
> `[DECIDED — D-52]` is the founder's. `[CANDIDATE]` is this file's own choice and is **reversible by
> construction**; a dev may proceed on it. ⛔ **A `[CANDIDATE]` that would become IRREVERSIBLE — a
> persisted format, a seed or backup format, or on-chain bytes — waits for the founder's sitting.**
> ⭐ **And the rule this file taught us: a compliance gate certifies compliance, not completeness.**
> D-52 was the gate and it passed; verifying the four framing choices the founder decided says nothing about
> the forty he did not. (DW-132 stays open so the machinery sweeps it.)

## 0. Rules that hold in every flow

1. **The balance is `a − owed` at today's epoch, never the face value.** It is the same integer the chain will
   charge. Every figure comes from `reference/phase1-math` (`KTable::frozen()`, `owed`, `spendable`), called, never
   re-implemented (NFR4). The wallet has no second copy of the rule and no float anywhere.
2. **Amounts are exact integers.** Atomic units are the truth (`COIN` = 10⁹, so 9 decimal places). The wallet shows
   every amount to all 9 decimals wherever it is a figure the user will act on (send preview, contribution, fee), and
   it never rounds a figure the chain will charge. A shorter display is allowed only in a summary line, and only
   when the exact figure is one step away.
3. **Nothing leaves the device but a signed, proven transaction and read-only chain queries.** No balance, address
   list, city choice or note inventory is ever sent to a server. Keys and secrets are never transmitted.
   📐 **Dated note, 2026-11-28 (Story 22.6, D-836) `[CANDIDATE]`:** **the wallet does not yet keep this rule for the city, and it will not until Story
   21.5 lands.** Before it builds a payment, `send` asks the node about the one city the payment will name, even when no
   payment follows; `city show --node` asks about the default city (`wallet/src/main.rs`, `check_term`;
   `wallet/src/grpc.rs`, `term(Some(city))`). So the node learns the city beside the wallet's network address. The rule
   above stays as the requirement. A node also learns more than "read-only chain queries" suggests: the height a scan
   starts from, to within a bucket (Story 22.9: the wallet's own, or the one the user names with `rescan --from`; the bucket is 16 blocks, about sixteen minutes at
   the 60 s block, and `--scan-bucket BLOCKS` widens it at a cost in download; finding L12), and, on `status`, the bytes and nullifier of
   one undecided payment of the outbox a run (finding L14, Story 22.11: see the dated note below); a second node is told nothing about any payment. This is not a complete list; finding numbers are those of
   an internal security record (not published).
   📐 **Dated note, 2026-12-09 (Story 22.9, D-836) `[CANDIDATE]`:** **where a scan starts is now said to a node only to within a bucket, and the wallet makes no claim that the height is concealed.**
   Every window a scan asks for (public notes, encrypted outputs, headers) starts at a multiple of its span counted from block 1, and a scan that resumes inside a bucket
   first reads the blocks of that bucket below its resume height again and discards them (the cover read), so two wallets that stopped in one bucket send the same requests.
   What remains, plainly: the node learns the resume height to within 16 blocks by default (the public-note and header windows are 128 blocks, the pass-1 window 16); a
   first scan or a restore starts at block 1 and is told apart from a routine one; `rescan --from H` names H to within a bucket; a scan that must go back (a look-back, or a
   reorganisation) re-reads from a lower start and shows that it did; and while few wallets use a node, a bucket of sixteen minutes can still hold one wallet. `--scan-bucket BLOCKS`
   (a multiple of 16, from 16 to 8,192, given to `scan`, `rescan`, `send` or `sweep`, never stored) widens the bucket to that many blocks and costs up to `BLOCKS - 1` blocks of
   download a scan; the epic's estimate for 1,000 at the design load is on the order of a gigabyte a session `[INFERRED]`, so it is off by default. A payment offered to a node is offered
   again as the same bytes (Story 18.3) until its root leaves the 200-block window; its root names the wallet's own tip when it was built, so an offer repeated later shows its age by
   its root until the window passes. When the wallet lets such a payment go it says the next payment of that coin is proved afresh against the tree it has then.
   📐 **Dated note, 2026-12-09 (Story 22.11, D-836, finding L14) `[CANDIDATE]`:** **`status` no longer hands a node the outbox as a set, and a second node is asked nothing about any payment.** The wallet first settles each outbox
   file from its own scan with no node asked: a checked record deep enough archives the payment, a shallower one waits, and `scan` is what finds a payment in a block. Of the payments the scan cannot decide, `status` sends
   the first node the bytes and nullifier of **one undecided payment a run**, drawn at random (not the first by name, which would leave a payment that stays undecided for a day in front of every later one), on its own connection,
   and says of each other one that it was not asked in this run. **What remains, plainly:** a user whose payment is undecided tells their node that payment once a run, from their address, and a node that sees several runs
   learns the undecided payments one by one; within one run the outbox is not handed over as a set, and across runs the wallet claims nothing. A first node that is dishonest still learns whatever payment it is asked about. And **until Story 21.23 is built `status --second-node` is no
   cross-check** (it is named once and called about nothing), so a first node that served an invented chain can have a payment archived on the wallet's scan of it. Stated, not accepted.
   📐 **Dated note, 2026-12-09 (Story 22.10, D-836, finding L15) `[CANDIDATE]`:** **what a node can learn from the timing of a scan is now said; the probe now shows at burst granularity instead of block granularity, nobody has measured the signal before or after, and it is not zero; no delay is added.** A scan used to ask for the
   ciphertexts of block `h + 1` only after block `h` was processed, and that work differs with what the block holds for this wallet, so a node that sent a block sealed to a candidate address and timed the next request could
   test whether the wallet held it. Now the requests of a window are sent as a burst, then its blocks are processed: the run is the blocks of a 16-block pass-1 window from the first, cut before the block that would pass 262,144
   encrypted outputs, and every request of it is sent back to back, in the order a scan always asked for them (the bytes and the order of every request are unchanged; only the later blocks' ciphertext requests are sent earlier).
   Inside a burst the gaps between requests are the network's. **The residual, plainly: between bursts the gap holds the work of the whole run (up to 16 blocks), which grows with the matches in it**, so a node that times the gap
   before the next window still learns how much work the run took; with no match in the run the run's work does not depend on a match, though it still differs with the wallet's size and store. A match costs microseconds to milliseconds (`[INFERRED]`: `wallet/benches/scan_cost.rs` measures the per-output
   figures; no wall-clock figure is claimed here, and Story 22.21 measures the requests against a recording node), and the signal is not zero. A look-back restart (DW-2146), a `rescan` and a reorganisation re-read show themselves
   by their requests, not by timing. Two more facts of the same story: a block's leaves are held to its header's note root BEFORE any output of it is tried, which stops the trial of outputs the leaves do not account for
   when the header is one this wallet would accept (a node that invents its header too passes it: no proof of work is checked, D-803), and the encrypted outputs a block may list are bounded by the block byte cap (89,358), not by a flat 300,000.
   **Memory:** a burst holds the ciphertexts of its run, about 19 MB at the budget and a few MB at the design load `[INFERRED]`; there is no setting for it. **No padding delay was added**, because a delay costs the second priority (speed)
   for a residual nobody has measured; the room may rule on one after Story 22.21's figure. Stated, not accepted.
4. **Demurrage is never a fee, a tax, a penalty, a service charge or a "loss".** Section 7 is the only vocabulary.
5. **The wallet never implies demurrage can be avoided by not spending.** It accrues the same either way (D-7).
6. **No server holds anything in any flow**, recovery included.
7. **An epoch number never appears in the primary UI** (D-52). It may appear only in the diagnostic view (section 10).
8. **Every refusal says what is true about the user's funds** ("nothing was spent", "your store is intact").
9. **The wallet's own documentation states the two limits AGC cannot promise, in plain words, before a holder relies on it** (D-804 item 5): `wallet/README.md`, section "What AGC cannot promise"; the security target is `docs/security/crypto-assumptions.md`.
10. **No word the wallet says claims more privacy than `docs/design.md` §7, "The privacy statement" (Story 22.29a, `[CANDIDATE]`).** That is the one place that says, for each party, what it learns and which decision accepts it, or that none does yet. `wallet/README.md` points there. 📐 **Story 22.8 (2026-12-09): the strings that did not meet this rule now do.** `AGE_ZERO_WARNING` (it had age 0 the wrong way round and said waiting "avoids" a leak), the age-0 sweep message of `plan_sweep` ("Every spend that owes nothing looks alike") and `LINKABILITY_WARNING` (it said the holding time is public) were rewritten from what a spend publishes since Story 24.7a: `(city, owed)` per input, and nothing of the age. A wallet string never says that the age, the holding time or the creation epoch is public, and never that waiting avoids or protects anything about where a note came from. The wallet may still show its own user the age of their own notes (section 10): that publishes nothing. Accepted residual (1) of section 9, below, is read with the same limit.

## 1. Wallet form (settled)

CLI first (D-18). A GUI is a later presentation of the same flows. Story 3.1 may choose commands and layout, but
each flow below must remain a sequence the user can complete without ambiguity, and every state in sections 2-9
must be reachable and distinguishable in a non-graphical interface. Presentation stays minimal and replaceable.

## 2. Flow inventory

| # | Flow | Section | Built by |
|---|---|---|---|
| F1 | Create a wallet, back up the seed | 3 | 3.1 |
| F2 | Unlock / wrong passphrase | 3.3 | 3.1 |
| F3 | Recover from the seed | 3.4 | 3.1, 3.2 |
| F4 | Balance (including the falling-balance moment) | 4 | 3.4 |
| F5 | Choose a city (default and per-spend override) | 5 | 3.5 |
| F6 | Send: preview, confirm, prove, submit | 6 | 3.3, 3.4 |
| F7 | Error and empty states | 8 | all |

## 3. Key creation, seed backup and recovery (F1-F3)

### 3.1 New wallet

1. Keys are generated locally. The wallet says, before anything else: *"Your keys are created on this device and
   never leave it. No one, including AGC, can recover them for you."*
2. The wallet asks for a passphrase (entered twice) that encrypts the local store. It states plainly: *"The
   passphrase protects the files on this device. It is not your recovery. Your seed is."* The passphrase of a new
   wallet file has at least 12 bytes; a file made with a shorter one still opens. A passphrase can be
   changed later; it cannot be recovered.
3. **The seed is shown once.** It is displayed in full, one time, with the instruction to write it down on paper
   and keep it off the device. It is **never** shown again by any command, never copied to a log, never sent.
4. **Confirmation, not trust.** The wallet asks the user to re-enter a few positions of the seed (the specific
   positions chosen at random) before the wallet is usable. A wrong answer says the backup was not confirmed and
   asks again with freshly chosen positions. **Nothing is written to disk until the seed has been displayed and
   confirmed (or the skip acknowledged)**, so a crash or closed terminal mid-creation leaves no wallet with an
   unseen seed. The seed stays on screen only for that one creation session. A user may skip confirmation only by typing an
   explicit acknowledgement that losing the seed means losing the coins permanently; the wallet then marks the
   backup as **unconfirmed** and says so in the balance view (section 4.5) until confirmed.
5. The wallet then asks for the default city (flow F5) or lets the user skip it; see 5.2 for what skipping means.

⛔ There is **no "email me my seed", no cloud backup, no support-assisted recovery, no account**. Any proposal that
involves a server holding a secret, a seed, a hint or an encrypted copy of either is out of scope and refused.

### 3.2 What the wallet says about recovery

*"If you lose this device and your seed, your coins are gone. AGC cannot help, because AGC never had your keys."*
This sentence is shown at creation and in the unconfirmed-backup notice. It is not softened.

### 3.3 Unlock and wrong passphrase (F2)

| Situation | The wallet says | Guarantee stated |
|---|---|---|
| Wrong passphrase | *"That passphrase is wrong. Nothing was changed; your wallet files are intact."* | the store is untouched |
| Repeated wrong attempts | the same message; the wallet may add a delay. It never wipes the store and never offers to reset it without the seed | no destructive "too many tries" path |
| Store file missing or unreadable | *"The wallet file could not be read. Your coins are not affected; they are on the chain. Recover from your seed."* | coins live on-chain, recoverable |

Unlocking works **offline** (section 8, E3).

### 3.4 Recovery from the seed (F3)

1. The user enters the seed. A malformed seed is refused with the reason (wrong length, an unknown word) and nothing
   is created.
2. The wallet rebuilds its keys and **rescans the chain** with Story 3.2's scan to find its notes. It says
   *"Looking for your coins on the chain. This can take a while."* and shows progress as a position and a
   fraction, with no promise of a finish time.
3. While scanning, the balance view shows *"Still scanning; this balance may be incomplete"* and never a final
   figure. A partial total is never presented as the balance.
4. **What a restore brings back, and what it does not** (Story 21.19, D-835). It brings back the keys and, once the
   wallet has scanned, the coins paid to its address, **less the ones the scanned blocks show spent**, on this device or
   any other (section 6.6; that is the scanned node's word). It does **not** bring back the wallet's settings that live
   only on the device, notably the default city (5.2): the wallet asks for them again and does not infer them from the
   chain, because that would mean deriving the user's identity from public spends. Nor the outbox or the archive: the
   seed rebuilds neither. Payment files already beside the wallet file stay there (a restore over the same directory),
   and those of another device or wallet directory are not there (section 6.5). Nor the awards (the keys the wallet
   bound for them): an award's coins come back only when its code is given again (`award-pk --c`) and the wallet runs
   `rescan` (DW-390). Nor the record of payments, to whom and how much (section 6.8): it is kept only inside the
   encrypted wallet file that built them, so it does not come back even in the same directory. `restore` prints this
   (`wallet/src/words.rs`, `WHAT_A_RESTORE_BRINGS_BACK`).
   ⭐ **The payment keys (Story 24.7b, D-848, D-901 items 3 and 4).** A wallet keeps, for each person it has paid, a **pair key** and a counter (they make the 4-byte tag of a
   repeat payment), and for each person who has paid it the same: they live in the encrypted wallet file (store version 4), saved with the payment's record BEFORE the payment is
   offered, and are never printed or logged. **A restore from the seed starts with none**, so the next payment to each person is a first payment again: a new 800 B handshake,
   1,551 B (1,593 B for two notes) against a repeat's 751 B (793 B), and a first payment is visible as one. **What it protects:** no tag of this wallet's own pairs is used a second time
   by a restore from the seed (two unrelated pairs may share a 4-byte tag by chance), and none by a wallet file copied back from an old backup *if* its next scan meets a payment of its own that this file did not build; the scan
   then discards the pair keys and says so (`words::PAIRS_DISCARDED`). A repeated counter never repeats a keystream either, because each output's key binds its own commitment.
   **What it does not:** (a) **two copies of one wallet file in use at the same time link their payments to each other**: they give equal tags, so a watcher sees both as one
   payer. Use one copy. (b) A file copied back is recognised only by a payment of its own that it did not build; a copy taken before any payment, a copy whose later payments
   were all unmined or without change, and a copy whose scan has not yet run, are not recognised, and a payment made from such a file BEFORE its first scan may repeat a tag.
   Run `scan` after restoring a file. (c) Over 10,000 payers who have paid you once and not since, the wallet forgets the pair worth least and says so in the scan that did it (`words::pairs_forgotten`); a LATER
   payment from that person is not found, and a plain `rescan` does not find it either while the chain is the same (it reads the same blocks in the same order under the same limit). **To keep more of them, run `agc-wallet rescan --node HOST:PORT --max-payers N`** (N from 10,000 to 200,000): it reads the chain again from the start, so it finds the later payments of everyone it now keeps, and the wallet file keeps N for later scans. It does not go with `--from`. A large N costs memory (about 4 KB for each payer) and time for each block that brings a payment, so raise it only as far as needed. A wallet restored from the 24 words starts at 10,000 again. If blocks are later undone, what pushed that person out may be gone: the scan that undid them says so (`words::pairs_forgotten_before_undone_blocks`), and then `rescan` finds them again (DW-2262). (d) A payee that scans a node whose chain a different node later replaces keeps nothing of the reorganised blocks, but a handshake read in a block this scan did not
   itself read is found again only by `rescan`. (e) When a payment to you was mined before the first payment that opened its pair, the scan goes back and asks its node for those blocks again (eight such restarts at most per scan, then it stops and is run again), so the requests a node sees depend on where you were paid. K-2 is unchanged by all of this: `owed` and the city of every spend are public, and the age stays private since Story 24.7a.
   **D-804 is reversed for payments after genesis** (basis: D-848 and D-901: the note key has an ML-KEM-512 half; the combiner has no proof in this repository, I-9). **AGC is not called quantum-safe** (D-844): the keys of its
   authorities and the proofs are not part of that claim.
5. The seed is a secret during recovery as well: it is entered locally and never leaves the device.
6. **A wallet file is for one network** (D-902, Story 24.7). Each network, MainNet included, derives its own keys from
   the seed, so `create` and `restore` take `--network main|test|local` (MainNet when none is given), the file records
   it, and `list`, `address`, `send`, `sweep`, `scan`, `rescan`, `status` and `award-pk` refuse any other, a missing
   `--network` included: *"this wallet file is for LocalNet, and this command is acting on MainNet (pass --network
   local). Nothing was changed."* A file made before this records no network and no key is derived from it: it is
   refused with the way out (restore from the seed into a new file). The keys of such a file are none of the three
   networks' keys, so the new file does not find coins sent to the old address, and an award key (`pk_C`) the old file
   gave out cannot be derived again.

## 4. The balance (F4)

### 4.1 What is shown

For each note, `spendable = a − owed(a, k(age))` at today's epoch. The **balance** is the sum of those figures. The
face value `a` is never offered as a balance, a total, a default sort key or a headline anywhere in the primary UI.

> **Balance: 965.520646809 AGC**
> **Your coins have contributed 34.479353191 AGC to Lagos so far.** *(Lagos is your chosen city. Counted now; credited when a coin next moves.)*

Rules for these two lines, which are one unit:

1. **The contribution line and the chosen city appear in the same view as the amount.** A balance view that names
   the contribution without naming the city is a defect (D-52). If no city is set, see 5.2.
2. **"So far" means since each coin was last moved.** The wallet says, once per session or by a short note under
   the line, that the amount **settles to the city when a coin next moves**; it is computed now and credited then.
3. **The city shown is the wallet default.** A spend may override it (5.3), so the line says the amount routes to that city *"if you spend today"*; the wallet does not claim the value has already reached the city.
4. The contribution shown is the sum of `owed` for the notes, from `reference/phase1-math`, to the unit.

### 4.2 The notes list

Each note shows, in this order: **what it is worth now** (`a − owed`), **how long it has been held with a date**, and
**what it has contributed so far.** Never the face value as the lead.

> **965.520646809 AGC — held 7 months, since 3 Mar 2027. Contributed 34.479353191 AGC to Lagos.**

**Durations and dates (D-52).** The age is shown as a **relative duration plus a calendar date**, and **never an
epoch number**. An epoch is 43,200 blocks (21,600 at 120 s before Story 1.25), about 732 hours (`design.md` §2.5); "7 months" is a rounded reading of
the age in epochs, and the calendar date is the wall-clock time of the block at which the note was created, taken
from that block's header. The duration and date are **presentation only**: every figure is computed from the integer
age and never from the date. If the date for a note is not yet known (for example during a rescan), the wallet shows
the duration alone and omits the date; it does not invent one. The duration in months is the **whole number of epochs, rounded down** (one epoch is one month on screen). A note
under one epoch old is shown as *"held less than a month"*, never "0 months"; one epoch shows "held 1 month".

### 4.3 The falling-balance moment

This is the most misreadable moment in AGC. A user who does nothing sees a number go down. The explanation is
**part of the balance view**, not a help page, and it appears:

- on first run, immediately after the first balance is shown;
- whenever the displayed balance is lower than the last balance the wallet showed this user and no spend of theirs
  explains the difference (the usual case: time passed);
- on request, always, from a command or control the user can find from the balance view (its name is Story 3.1's).

**The one sentence (founder-approved framing, D-52):**

> **"Coins you hold lose a little value each month, whether or not you spend them. That value is not destroyed: it
> goes to the city you chose, Lagos, and the wallet counts it for you here."**

*No-city variant, used only when no default city is set (5.2 step 4):*

> **"Coins you hold lose a little value each month, whether or not you spend them. That value is not destroyed: it
> goes to a city you choose, and you have not chosen one yet."**

The wallet never shows a placeholder or a blank where the city name belongs. **"Lower with no spend explaining it"**
means: the balance now is lower than the last balance shown, minus the user's own spends since, plus payments
received since. After a recovery or store reset there is no last balance, so it is treated as first run.

Constraints on that sentence, which any rewording must keep:

- it says the decay happens **whether or not the user acts**, so it cannot be read as avoidable;
- it says where the value goes and **names the chosen city in the same sentence**;
- it does not use "fee", "tax", "penalty", "charge", "cost", "loss" or "lose money to";
- it does not say spending resets or stops it.

**The follow-up the user can open** (shown on request, never forced):

> "It is 0.5% a month, the same for every coin at every age. It settles to Lagos when the coin next moves. Sending a
> coin settles what has built up so far; it does not stop value building up on the coins you keep. Waiting adds
> nothing extra and spending does not save you anything."

⛔ The wallet never shows *"spend now to avoid more"*, never colours a number as a warning, never offers a
"refresh" or "reset age" action, and never sends a notification about decay. A refresh saves nothing under D-7, and
a wallet that suggests otherwise teaches the wrong model.

### 4.4 A note of age 7,909 or more: true value zero

A note this old has `k = 0`: its true value is **0**, because the whole face value has been contributed. The wallet
**shows it plainly and with why**:

> **0 AGC — held 659 years, since (date). This note has contributed its full face value to Lagos.**

(Reachable only at age ≥ 7,909; `reference/phase1-math::absorbing_epoch()`.) The wallet does not hide it, does not
pretend it can be spent usefully, and, when the user tries to send it, says the spend would route all of it to the
chosen city and pay nothing to the recipient. It is still a legal spend, and the wallet does not forbid it; it
states the figures.

### 4.5 Other balance-view notices

- **Backup unconfirmed** (3.1 step 4): one line, *"Your seed backup is not confirmed. Losing this device would lose
  these coins."*
- **Scanning incomplete** (3.4 step 3).
- **Imported openings not found yet** (Story 22.15, 6.8a): one line, *"N opening(s) you imported have not been found in a block this wallet scanned. Until they are, those notes are neither counted nor spent."*, at the end of `scan` and `rescan` and in `list`; none when there are none.
- **Node unreachable or behind** (8, E4): the balance is shown as of the last known epoch, labelled with how
  stale it is, as a duration plus a date. It is computed at the last known epoch, never extrapolated, and a send is
  not offered from a stale figure.

### 4.6 What is never shown

- the face value as a balance, a total or a headline;
- an epoch number (primary UI);
- decay as a fee, a penalty, a cost or something to be minimised by the user's behaviour;
- a contribution figure with the city missing;
- any estimate, range or rounded figure where an exact integer exists.

### 4.7 What the wallet holds apart, and what it stores (Stories 18.6, 21.22; D-835) `[CANDIDATE]`

A node, or anyone who pays the fees, can send a wallet any number of small notes. The wallet **never deletes a note**; it bounds what each one costs it.

**Two kinds of note are not in the balance, and `list` says each apart.**

| Kind | Which notes | What `list` says | How it is spent |
|---|---|---|---|
| Dust (18.6) | worth less than the fee of one payment when found (dust a scan has seen spent is no longer counted here, Story 21.19) | *"Dust, not counted above: X in N note(s), each worth less than the fee of one payment (F). ..."* | it cannot pay for its own spend at today's fee; if the fee falls, `rescan` finds it again, no longer dust |
| Held without a path (21.22) | worth a fee or more, beyond the **512** notes that have a path | *"Held without a path, not counted above: X in N note(s). A payment needs a note's path, ..."* (the whole sentence: `wallet/src/words.rs`, `held_without_path`) | give it a path, by the three steps below |

**The bound.** A payment needs the note's path in the wallet's own note tree, and a path is the large part of a note: up to 7.2 KB of file (it is saved twice), against at
most 360 B for the note itself. The wallet keeps a path for at most **512 notes** (`store::MAX_PATHED_NOTES`). While paths are free, every note of a fee or more gets one.
When all are taken, a new note gets one **only if it is worth more than the smallest note that has one**, which then loses it; among equal smallest notes, the one found
last. So any number of notes no larger than yours never takes a path from you. Someone who sends notes larger than your smallest does move it out, by paying you more
than it is worth. **A note you already hold gives its path up only when a scan's root check passes** with the larger note in the chain: notes in blocks
that are refused, or that a scan stopped before checking, take no checked note's path (until the check they have 512 paths of their own, so the file can be
larger in the middle of a scan). A scan that leaves a note without a path says so: *"This wallet keeps a path, which a payment needs, for at most 512 notes. N note(s) are held without
one now: ..."*. Every payment is still announced as found. `scan --second-node` compares notes with a path and without.

**To spend a note held without a path** (the paths that come free go to the largest notes first):

1. Spend notes that are counted in the balance. A payment with change uses a path for the change, so to free one, spend two notes into one: send nearly all of what two
   notes hold to your own address (it costs the fee and what is owed to your city), or pay someone an amount that leaves no change worth a fee. `send` picks the notes.
2. When a block holds the payment, run `agc-wallet scan --node HOST:PORT`: the scan sees those notes spent and frees their paths (section 6.6).
3. Run `agc-wallet rescan --node HOST:PORT`, **without `--from`** (a rescan from a later block does not find older notes again). A rescan remembers which notes were
   spent, so that, found again, they are last in line for a path. Where spent notes have already freed paths, this step alone is enough.

**What can still move a path.** A reorganisation does not give a note back the path it lost to a note that the reorganisation then removed: `rescan` does. A
reorganisation that takes back a spend, and keeps the note, gives the note its path back from the tree's journal; where the journal cannot, the note is held without
one until a `rescan`. A note that a rescan or a reorganisation removes **together with** its recorded spend is remembered as once spent: found again it is **last in
line** for a path, and stays so even if the chain then never spends it (DW-1281). A fresh restore starts with no such memory. A note once marked spent on a node's
word that a different payment of it was mined (a wallet file from before Story 21.19), and then returned by `rescan` (DR-19), is yours again and also last in line.

**A wallet restored from its seed** applies the same rule to the same chain. Its scan learns each spend as it passes the block that shows it (Story 21.19, DW-1270):
the spent note's path is freed at once, so a note received **later** takes it. A note received **earlier**, while paths were held by notes spent only afterwards, is
held without one at the end of the first scan; step 3 above (`rescan`) gives it a path, and every unspent note has one if at most 512 are unspent.

**An older wallet file** opens as it is. If it holds more than 512 paths, the next scan that reads a new block and passes its root check takes the paths of the smallest. An older build opening a newer file
still has every note, but may fail to send with *"holds no path for the note"* until it rescans.

**The write per block.** Every save rewrites the whole file. A scan saves every 100 blocks at the soonest, and not before the blocks waiting pay for the file at
**40 KiB each** (`store::WRITE_PER_BLOCK_BOUND`). So, counted over the blocks of a scan, it writes at most about 40 KiB a block however many notes the wallet holds;
each command that scans also writes the file once or twice when it reaches the tip. Up to a file of about 4.1 MB a crash loses at most 100 blocks of scanning, above
that one block for each 40 KiB of file; a rescan of those blocks rebuilds them from the node. A spend a scan learned is saved in the same write as the block that
showed it, never without it. The tree's journal also keeps the path of each note spent in its 2,000 blocks (at most 3.6 KB each), so a reorganisation can give it
back; a busy wallet's file is larger by that, and the write per block still holds. 512 paths come to at most
3.9 MB. **The file itself is not bounded:** each note beyond the 512 still adds at most 360 B, and each of them cost its sender at least one fee. `[ESTIMATE]`: the
rest of the file (about 150 KB of block hashes, and the tree's journal of 2,000 blocks, which grows with the number of leaves in a block) has no figure from a live chain.

**The second scan's copy.** `scan --second-node` works in a copy of the wallet file, `<wallet name>.agcw-second-scan` beside it (the encrypted file, seed included, with
the same passphrase and file mode), and removes it when the command returns, with success or with an error. **A process that is killed (Ctrl-C included), or a power cut, cannot.** The copy, and possibly a
`.lock` and a `.tmp` file with the same name, then stay until the **next command that opens the wallet** with the right passphrase (`list`, `address`, `scan`, `send`,
`status`, `rescan`, `city show` and the others that ask for it; not `submit` or `city search`), which removes them. A running scan holds the copy's lock, and a copy
whose lock is held is never removed. **Only this wallet's own copy is removed or written over** (the same salt in the file's header): another wallet or file
under that name is left as it is, and `scan --second-node` is then refused until it is moved.

### 4.8 Settled and arriving: what `list` says, and whose word it rests on (Story 21.21, D-835) `[CANDIDATE]`

`list` asks no node. It prints what this wallet's own scan found, and it says so.

- **Two classes, apart.** A note found in a block fewer than **1,440 blocks** below the last block this wallet scanned is **arriving**. Deeper is **settled**. The 1,440 is the chain's rewind cap: `docs/mechanisms.md` section 2 defines it, and the wallet quotes it (`grpc::SAFE_DEPTH_FLOOR`), never a number of its own. A reorganisation can still undo an arriving note.
- **An arriving note stays spendable.** A change note arrives in the same block as its payment. Locking it would stop a payer for a day. Its row says *"Arriving (N blocks deep; a reorganisation can still undo it until it is 1440 blocks deep). Spendable."*
- **Each class has its own total, and the list has the total of both.** *"Settled (found 1440 or more blocks below the last block scanned): X in N note(s)."*, *"Arriving (found fewer than 1440 blocks below it; spendable, and a reorganisation can still undo it): Y in M note(s)."*, then *"Total: Z"*.
- **The source is named.** The last line says *"These figures rest on this wallet's own scan, up to block H, of the chain your node (HOST:PORT) served."* plus the sentence that the wallet does not check proof of work. The node is the one the last scan read from; the wallet file records it (`scanned_from`, at most 200 bytes). A file that records none says *"This file does not record which node that scan read from."* A wallet that scanned nothing says that.
- **A note whose block was never recorded** (a file from before the scan recorded blocks) is shown as settled. The wallet makes nothing up for it.
- **A change note is labelled** *"Your own change, from a payment this wallet built."* The label comes from the wallet's own record of what it built (section 6.8), not from a node.
- **Coin selection prefers settled notes** (`route::prefer_settled`). It tries the settled notes first and takes the arriving ones only if the settled ones cannot pay, alone or as a pair. It prefers; it never excludes. The preview names the same note, and its "you own" counts every note.
- **A payment built on an arriving note that a reorganisation removes** is let go by the window rule of section 6.9 (Story 21.10). Nothing new is done here.

## 5. Choosing a city (F5)

### 5.1 The decided rule (D-49, Q-C7 closed)

The wallet holds **one default city**. Every spend uses the default **unless the user overrides it for that spend.**
The choice is free and revisable, and it is a wallet setting, **not a claim about where anyone lives**: nothing about
location is proved (`design.md` §4.5). The city must be on the frozen roster of 28,414 cities (D-808, `CITY_COUNT` in `mechanisms.md` §2); the wallet does not
accept anything else.

**Coverage of both Q-C7 outcomes (so Story 3.5 is unblocked whichever way a reader asks).** The question is closed,
and the decided rule contains both of the original alternatives as special cases:

| Original alternative | How the decided rule delivers it |
|---|---|
| Once per wallet | The user sets a default and never overrides. Every spend uses it. |
| Per spend | The user overrides on every spend. The send flow (6.2) always shows the city that will be used and offers the change as one step. |

The wallet therefore needs no mode switch. If Q-C7 were ever reopened, only 5.2-5.3 change; sections 4 and 6 already
name "the city" without assuming where it came from.

### 5.2 Setting the default

1. The user searches the roster (by name; the roster is local data, checked against its frozen hash, Story 1.17),
   picks one city, and the wallet shows it with its zone.
2. **What the wallet must say, every time a default is set or changed (D-49, `design.md` §7):**

> "The city you choose is public on every payment you make that owes something, and so is the amount you contribute. That amount depends on the coin's value and its age, so it narrows both, though the age itself is not published. Anyone can see that those payments chose the same city, and so can link them. If you always choose the same city, you can be followed by that choice. Choosing a different city for some payments protects you more, and gives less to the city you care about. It is your choice, and you can change it at any time."

3. **A small city.** The wallet cannot know how many people pay a city (counters are totals, not payer counts), so it
   makes no claim about payer numbers. It uses what it does know: **the zone**. For a city in the smallest-population
   zone (Z5: since D-809, landed with Story 1.24, a city whose REGION population is under 100,000, `mechanisms.md` §2) the wallet adds: *"This is a small place, so a payment that names it may stand out. It may be easier to
   link to you."* This is the Story 1.13 / `design.md` §7 linkability consequence, surfaced in the one place the
   user can act on it.
4. **Skipping.** The user may create a wallet without a default. Then the balance view cannot name a city, and it
   says so: *"No city chosen yet. Coins you hold still lose value each month; until you choose, the wallet will
   ask you which city to send it to when you spend."* The wallet **never silently picks a city** for the user, and
   never chooses one on a heuristic (not the nearest, not the largest, not the last-used). A send with no
   default and no explicit choice does not proceed; it is refused with *"Choose a city for this payment first. Nothing
was spent."* This applies to every note, including a note worth 0 (4.4).
5. **No correction affordance for a city's zone exists (D-16).** The picker shows the zone as a fact. It has no "this
   zone is wrong", "report", "request reclassification" or "suggest a change" control, and no text that implies
   such a path. If asked, the wallet says: *"A city's zone was fixed when AGC began and can never change."*
6. Changing the default affects **future spends only.** The wallet says that value already counted toward the old
   city stays with it.

### 5.3 Overriding for one spend

In the send preview (6.2) the city is a visible line with the single action *"use a different city for this
payment"*. Choosing it opens the same picker and repeats the 5.2 warning in short form (*"public, and linkable to
other payments that choose the same city"*). The override does **not** change the default. Both the default and the
override are the user's, local and never sent anywhere except as the public `city` field of the spend.

### 5.3a The city of a payment that owes nothing (Story 22.8, D-836) `[CANDIDATE]`

A spend whose `owed` is 0 (exactly a note received this epoch) credits no city: a city's counter gains nothing. Its city field is therefore free, and the wallet does not spend the user's own city on it. **It publishes a city drawn at random, uniformly, from the roster cities live at the payment's epoch, never one the node lists as removed**, by the operating system's CSPRNG: the same draw `sweep` makes, so a sweep's city and an age-0 payment's city are drawn alike and are indistinguishable inside the age-0 class (the second half of finding L7). A two-input payment draws for each of its tuples that owes nothing **on its own** (two draws, which may coincide with probability 1/28,414), and gives a tuple that owes the chosen city. The draw is made afresh at every build, from the node's current removed list: a payment the node refuses with `CityRemoved` is kept and holds its note (Story 21.10), and the user's next `send` draws again from the new list. `send --publish-my-city` publishes the chosen city on such a tuple anyway, as the wallet did before. A node that cannot be asked leaves the list empty (the wallet says so, with the words it already has), and a refusal then costs the user a retry, never money. These are two command flags, not stored settings: a stored setting would change the wallet file's format.

### 5.4 What a node says of a city, and the way past it (Story 10.6; Story 21.5, D-835) `[CANDIDATE]`

The Foundation may announce and then remove a city at a term boundary (`mechanisms.md` §3). The wallet learns of it only from a node, so **it is that node's claim, and every sentence about it
begins with whose word it is** (*"Your node (HOST:PORT) reports ..."*; the words are in `wallet/src/words.rs`). `send`, `sweep`, `city show --node` and `city set ... --node` run the same check.

- **The question names no city.** The wallet asks for the node's whole term answer and finds its own city in that answer's two lists (the cities the seal names for removal, and the cities removed),
  so the request is the same whatever the user holds (finding L13 of the AGC-17 report). For what the wallet says, nothing is lost: an honest node's list of removed cities holds every city the
  chain has flagged, from every complete decision. The one-city answer also carried that city's yearly rate and its source, which the wallet never showed.
- **Announced, not yet removed:** a warning with the epochs of notice and the Foundation's reason as the node served it. The spend goes on.
- **The node says it is removed:** `send` and `sweep` stop, build nothing and say *"Nothing was spent"* (or *"Nothing was swept"*). The message names the way past, `--despite-node-claim`
  (`send` and `sweep` only). The wallet **never puts another city in its place**: a `sweep` run again draws again, because its city is random.
- **With `--despite-node-claim`** the wallet builds and offers the payment for the same city and says, in one sentence, whose claim it set aside and that the chain may refuse the payment, since it
  refuses one that names a removed city. The flag changes nothing where the node claims no removal.
- **`city set ... --node`** sets the default whatever the node says, and then gives the node's word: a node's claim does not choose the user's city.
- **A node that cannot answer** is said so (*"Could not check this city with the node"*), never read as "fine".
- **What is left.** (1) The flag sets aside the term answer only. A node that also refuses the payment when it is offered still stops it through that node (its reason is shown as it gave it);
  another node can be used. (2) The request names no city, but what the wallet does next can still tell the node something: if it stops after the answer, the node can infer that the city the wallet
  would have published is in the list it served. A node that serves invented removals can learn from repeated stops which cities a user pays; with `--despite-node-claim` the wallet does not stop.
  (3) A sweep refused and run again draws again, so a node's invented list can narrow which cities a user's repeated sweeps end on.

## 6. Sending (F6)

A spend consumes **one note** (or, only when no single note covers the cost, **two**) and produces two outputs: a payment to the recipient and a change note back to the sender
(`circuits/plonk/README.md`); the amount `owed` is computed per note. ⭐ **Story 24.7a:** the circuit binds neither output to a key, so the wallet's own rule keeps the change under the SPENT note's
key (an award-key note's change stays under that award key), checks before it proves that its own scan would find it, and puts a sweep's zero change under a secret nobody holds (DW-2100, DW-2101).
A payment is 751 B (a repeat to a recipient) or 1,551 B (a first payment, which carries the 800 B handshake); the fee is the floor of its own length. ⭐ **Story 24.7b:** the wallet FILE keeps the pair keys, so its second payment to a person is a repeat once the first is 10 blocks deep (`CONFIRM_DEPTH`); after a restore every payment to each person starts again as a first payment (item 4 of the recovery rules above).

### 6.1 Inputs

The user supplies a recipient address and an amount. The wallet selects the note (Story 3.3 owns the selection rule: the smallest covering note, a note received this epoch last, D-33 item 6). The user may see which note was chosen.

📐 **What the selection rule costs in privacy (Story 22.8, D-836, D-911; finding L6) `[CANDIDATE]`.** Since Story 24.7a a spend publishes `(city, owed)` per input and nothing of its age. A spend of a note received this epoch publishes `owed 0` (and a drawn city), the same for every such note, and so says publicly that the note was received this epoch: it cuts that note's anonymity set to one epoch's outputs. A spend of an older note publishes an `owed` above 0, which depends on the note's amount and its age and so narrows the amount. **The default prefers the second, the older note (D-33 item 6, Jean, accepted by the founder), and the wallet says so when it is forced to take the first** (`AGE_ZERO_WARNING`). That is the leakier of the two for the amount, and the less leaky for the age; the two are unmeasured against each other, and `bench/linkage_observer` under both policies is what would settle it (not built; Story 22.8 does not claim the measurement). `send --prefer-age-zero` takes a covering note received this epoch before an older one (then the smallest covering note of that class); every refusal, shortfall and two-input rule is unchanged. A privacy default is a decision, not a correction, so the default stays; whether age 0 should become the default is the room's or the founder's (D-911 kept it). **The smallest-covering-note rule's own cost is unchanged (L6, MVP):** a counterparty learns that the amount paid is at most the spent note's value, and the change is the difference.

### 6.2 The preview (shown before any proving work)

All figures exact, from `reference/phase1-math`, computed locally with no network call:

> **You own 965.520646809 AGC in this coin.**
> **This payment routes 34.479353191 AGC to Lagos** *(your chosen city; change)*.
> **Recipient receives: 100.000000000 AGC.**
> **Fee: 0.000775040 AGC.**
> **You keep (change): 865.519871769 AGC.**
>
> *Held 7 months — since 3 Mar 2027.*
>
> *(All figures in this document are illustrative. The check: 100.000000000 + 0.000775040 + 865.519871769 =
> 965.520646809, the amount owned.)*

Requirements:

1. The form is *"you own X; this routes Y to city C"* (`design.md` §4.6): `X = a − owed`, `Y = owed`, `C` the
   city that will be used, named, with the one-step change action (5.3).
2. The identity the user can check, over the integers: **`you own = recipient + fee + change`**, where `you own =
   a − owed`. Equivalently `a = recipient + fee + change + owed`; the face value `a` appears only in the diagnostic
   view (10), never in the preview. The preview shows all of `you own`, `owed`, the recipient, the fee and the change.
3. The fee is shown in AGC at the node's current per-byte schedule times the transaction's size; the wallet never
   asks the user to choose a "priority".
4. The city and the contribution are public in the transaction; the age is not (📐 *Story 24.7a, 2026-12-09: the age is private since the cutover*), and the wallet **says so in one line** after the city line (`wallet::city::PUBLIC_FIELDS_LINE`, Story 22.8, closing DW-2138):
   *"Public on this payment: the city and the amount routed to it (owed). Not public: who paid whom, the amounts paid, or the exact age of your coin (an owed of 0 does say the coin was received this epoch)."*
   When the note spent owes nothing, the preview does not say that it routes anything to the chosen city: it says that the payment owes nothing, routes nothing to any city, and that a city drawn at random is published with it (or, with `--publish-my-city`, the chosen one); after the build the wallet lists the `(city, owed)` it published.
5. **Nothing is proved or sent until the user confirms.** The wallet does not begin proving as a side effect of
   showing a preview.
   On the command line, `send` and `sweep` show the recipient (the two ends of the address and its fingerprint), the amount, the fee, the
   owed, the city and the change, and then wait for a typed `yes`. There are two exceptions, where the preview is shown
   and the wallet goes on without a question: standard input is not a terminal (a script or a pipe), or the user passed
   `--yes`.
   **The fingerprint** is 20 characters, in groups of four, made from the whole address (`words::address_fingerprint`). It uses no `0`, `O`, `1` or `I`.
   `address`, `create` and `restore` show it for your own address, and `send` for the one you pay. Two addresses can be made to show the same
   ends, so the payer and the receiver compare the fingerprint, by phone or in person. Reading it from the same message that carried the address
   proves nothing.
6. **The fee shown is the fee submitted.** If the node's schedule moves between preview and submission so that the
   shown fee would no longer be accepted, the wallet says so, shows a new preview, and asks again. It never submits a
   different fee than the one the user confirmed.
7. **Input checks come first.** A zero amount, an amount with more than 9 decimals, or a malformed or wrong-network
   recipient address is refused before any preview, with the reason and *"Nothing was spent."* A wrong-network address is refused **by name**
   (Story 17.22, D-829 A7): *"that is a TestNet address; this wallet is acting on MainNet (pass --network test to act on TestNet). Nothing was spent."*
   The wallet's default network stays MainNet, but it never lets that default make an address of another network look right.

### 6.3 Insufficient funds: named with the shortfall, before any proving

The check runs on the preview figures and **precedes any proving work.**

| Case | The wallet says |
|---|---|
| The note cannot cover amount + fee | *"You do not have enough in this coin. This payment needs 100.000775040 AGC and the coin is worth 99.500000000 AGC now, a shortfall of 0.500775040 AGC. Nothing was spent."* |
| The total balance is enough but no single note is | *"You own 120.000000000 AGC in total, but no single coin is large enough for this payment (the largest is worth 80.000000000 AGC). Send a smaller amount, or send in two payments. Nothing was spent."* |
| The balance is zero | the empty state, 8 (E1) |

Because `owed` and the fee are taken from the spent note, the shortfall is computed on `a − owed − fee`, not on face
value. The two integers are shown.

### 6.4 After confirmation

1. **Proving** takes about a third of a second on a laptop; the wallet shows *"Proving on this device"* and that
   nothing is sent while it works. Proving never contacts a server.
2. **Submitting.** The wallet submits and waits for the node's verdict.
3. **Accepted:** *"Sent. 100.000000000 AGC to (recipient). 34.479353191 AGC went to Lagos."* with the fee. The
   change note appears in the balance once it is seen on chain.
4. **Rejected:** E5 (8).

⭐ **Story 3.7: what `agc-wallet send --node HOST:PORT` does and prints.** (`[CANDIDATE]`: the order and the files are as built; the wording of what a node says about a payment is settled by Story 16.6, section 6.5 below.)

- **The order.** The wallet settles the city first (D-49: no city, no request to any node), asks the node for its term answer and checks the city against it (Story 10.6; section 5.4), **scans** the node into the wallet
  and, while a refused payment is still held, stops there (section 6.9)
  (the wallet keeps its OWN note tree and checks it against the node's note root: a node that serves no root is refused as too old to spend against), **selects** one
  note (the same rule the preview uses; never an award note; never a note whose payment is already in the outbox or in `outbox/refused/`, section 6.9), **proves on this device** and builds the payment from the
  wallet's own membership path (**after the preview and the typed yes** of 6.2 rule 5), **records it in the wallet file** (section 6.8), **writes it to the outbox**, **asks the node where the payment is**, and only then **offers** it.
- **The outbox** is a directory named `outbox` beside the wallet file, one file per payment (`<16 hex>.agcpay`, ⭐ **since Story 22.14 a keyed hash of its bytes, and the file is SEALED under a key from the seed**: every command that reads it asks for the passphrase, `submit FILE` too, and a plain file written before is read as it is and never rewritten; the same payment is the
  same file), mode 0600 in a 0700 directory. What a person with the device and no passphrase still sees, and why: `docs/security/wallet-threat-model.md`, "The files beside the wallet". The archive's records are sealed the same way. `send` and `award-pk` take their details from standard input with `--details-stdin` (the passphrase first, then one `KEY VALUE` line each: `to`, `amount`, `city`; `c`), so they are not on the process list; an argument stays visible to other users while the command runs. `send` writes it BEFORE any node hears of the payment and **never deletes from it**; `status` (section 6.5) archives a payment the wallet's own scan has recorded as decided (section 6.7), and
  the wallet never deletes an archived payment either. A note whose payment is in the outbox, or in `outbox/refused/`, is not selected a second time.
- **What it prints.** The city and its D-49 warning; before proving, the recipient, amount, fee, owed, city and change (6.2 rule 5); after it, the preview (*"You own X; this routes Y to city C."*, or, when no single note covers the payment, that it spends two notes
  together); the fee and what is routed (when the answer settles the payment: next bullet); then the node's answer, named, and where the file is kept: *"Your node (HOST:PORT)'s answer: accepted. It holds the payment, pending a block."*, *"Your node (HOST:PORT) already
  holds this payment, pending a block. Nothing was offered again."* or *"... says its chain already holds this payment, in block N. ..."*, and *"The payment is kept at PATH."* Exit status 0.
- **Whose payment the node says it is (Story 21.3).** The two "holds this payment" sentences are said only when the node says THESE bytes are pending (`pending_is`) or spent the coin
  (`spent_by`). A different payment of the coin is its own sentence: *"... holds a different payment of this coin, not this one, pending a block. This one was not submitted."* or *"... says a
  different payment of this coin was mined, in block N, not this one. This one was not submitted."* A node that does not say which (it did not compare, or cannot): *"... reports a payment of
  this coin pending a block, and did not say whether it is this one. Nothing was submitted."* or *"... says this coin was spent in block N, and did not say whether by this payment. Nothing was
  submitted."* In these four cases `send` and `sweep` first say *"Nothing was submitted. The lines below describe the payment that was built."*, `send` says nothing was routed, an offer still marked
  unanswered is followed by *"That answer does not settle this payment: ..."* (`status` only reports; it settles the offer only by archiving the payment), the file stays in the outbox, and an offer still marked unanswered stays so (no other payment is built until the node
  takes these bytes or says it has them, `status` archives the payment, the wallet's own scan lets it go (section 6.9), or the user runs `abandon`; a refusal on `submit` no longer settles it). Exit status 0. `status` is stricter since Story 21.9: *"Paid:"* only
  over the wallet's own record of the payment (section 6.7), never on a node's word.
- **A refusal** is the node's reason verbatim, said as that node's word (Story 21.10, section 6.9): *"Your node (HOST:PORT) refused this payment: {reason}. That is one node's word. That node, or anyone who
  received these bytes, may still put them in a block. The payment is kept at PATH. ..."*, then how long the coin is held, that `send` builds nothing meanwhile, and that the same bytes can be offered to another node. Exit status 1; the
  file stays, in `outbox/refused/`. **A node that did not answer**: *"The AGC node did not answer (...). The payment may already be in the network. It is kept at PATH and nothing else is built until it is
  settled ..."* Exit status 1; the file stays.
- **A retry never double-offers.** `agc-wallet submit FILE --node HOST:PORT` asks the node where the payment is first; a coin the node says is pending or spent is not offered
  again (so a submit that timed out after the node pooled the payment is never a `NullifierConflict`).
- `agc-wallet scan --node HOST:PORT` is the scan on its own (it looks for coins and keeps the tree); `sweep --node` takes the same route for a release note, with the same check of the city it draws (section 5.4).

### 6.5 Whose word it is: status, the archive and the second node (Story 16.6, D-803) `[CANDIDATE]`

**The model (D-803).** The wallet trusts its OWN node, and says so. It does not verify proof of work (header verification on a phone is research, D-803 section 3), so everything it
shows about a payment is a node's claim, checked only for consistency with itself. A second node, chosen by the user and never defaulted, can cross-check it.
**What the scan checks itself, and what is left (Story 21.1).** The scan computes each block's epoch from its height and hashes every public note's opening against its leaf, so a wrong
epoch or another key on a public note under the true note root is a fault of the node.
What is left to a wallet that trusts one node, under the true root: a garbled view tag, ephemeral key or ciphertext still hides an encrypted payment. So does serving a payment's outputs
inside a block of another epoch, since nothing yet ties a leaf to its height. The header check (Story 21.18, below) compares the note root block by block, so such a node has to
invent headers too; that check looks at no proof of work, so it alone does not rule this out. A node can also hide public notes by listing them among the encrypted outputs (DW-1259).
`agc-wallet check-blocks` finds an encrypted payment hidden this way: it reads whole blocks, holds every byte to the block hashes the wallet scanned, and tries each payment again. The user has to run it; `scan` does not. It checks no proof of work (see [the wallet's README](../../wallet/README.md)).
A second node is the defence, if it is really someone else's (Story 21.23: `status` and `scan` compare headers over whole windows at the common tip and name no payment; see the `--second-node` paragraph). How to choose one: [`second-node.md`](../operations/second-node.md) (Story 21.32). `scan --second-node` shows how the two scans differ over the blocks this wallet had not scanned yet, and (Story 21.23) also compares block hashes and note roots at the common tip; to read older blocks again from the other node, run `rescan --node` against it. ⭐ Since Story 22.11 (D-836) `status --second-node` asks the second node nothing about a payment; since Story 21.23 it compares headers at the common tip instead (see the `--second-node` paragraph below).

**How far a node can take the wallet back (Story 21.2, D-835).** A node that names other block hashes is describing a reorganisation, and the chain's nodes never follow one deeper than
1,440 blocks. So on one node's answer the wallet goes back at most 1,440 blocks below the **highest block it has checked** (its tree's root found equal to a node's there). Going back does
not move that block down, so a node cannot take the wallet further in several steps. The cap does not protect blocks above the checked block (their notes were never counted), nor a wallet
that has checked nothing. A store whose position has no recorded block hashes is trusted as it stands, as before. The wallet also stops when the node's tip is below every block it recorded:
it has nothing to compare. Both are ONE stop, which itself changes nothing (what the same scan did before it, if the chain moved while it ran, stays) and says: the likely cause is that *"your node, or the node you used before, followed another branch for more than a
day"*; a node that is only behind can be waited for, or another asked; and **only `agc-wallet rescan --node HOST:PORT` goes further**, run against a node the user trusts. It forgets what was
scanned and scans again, and keeps the seed, the award keys, the outbox and the archive. (A scan cut short far beyond the checked block, or a wallet that has just gone back to its saved
copy of the checked tree, may no longer hold what it needs to follow a reorganisation, even one above the checked block after a very long cut-short scan: it stops in the same words
rather than go back further.) A node's note root is held to the same cap. So an older wallet file with no saved copy of its checked tree, whose root disagrees further on than it can
undo, gets this stop too. If the wrong leaf is among the blocks it keeps, every node's root will disagree with them, so waiting or asking another node does not help: only `rescan` does.

**A wallet file of another launch (Story 21.2).** The note tree starts from the network's first leaf, which is compiled into the wallet. A file whose tree starts from another leaf, or from
none, can agree with no node of this launch. The scan says so in one line before it asks the node for anything, changes nothing, and names the command that re-seeds the file:
`agc-wallet rescan --node HOST:PORT` (with the matching `--network`, and without `--from`, which would keep the old tree). A wrong `--network` gives the same line, so check it first. A file
saved before the wallet recorded its first leaf, and with more than 2,000 blocks scanned, can no longer show which leaf it started from, so this line is not said for it: if the cap
above applies, it gets that stop (which names this possibility); otherwise the older refusals, or a rebuild from block 1.

- **`agc-wallet status --node HOST:PORT [--second-node HOST:PORT] [--network main|test|local]`** says where each payment in the outbox is. ⭐ **Story 22.11 (D-836, finding L14): `status` sends a
  node ONE undecided payment's bytes and nullifier a run, only when the wallet's own scan has no checked record of it, and never a second node anything about a payment.** Each file is first settled from the
  wallet's own scan with no node asked: a payment whose record is checked and deep enough is archived (*"... No node was asked."*), one whose record is not yet deep enough waits and the line says how many
  blocks remain, and nothing is sent to anyone. Only a payment with no checked record is undecided; of the undecided ones at most one, drawn at random, is asked of `--node` in a run, and each other says *"Not asked in this run: a node is told about one payment at a time so that it cannot read your outbox as a set. Run `status` again; `scan` first settles any payment the wallet can find in a block."* A payment that is decided is **moved to `archive/`**
  beside the outbox, with the wallet's own record and, when a node was asked and spoke, what it said and the evidence it served (`<16 hex>.agcpay` and `<16 hex>.json`). **What decides it is the wallet's own scan
  (Story 21.9, section 6.7), never the node's answer:** the payment's record, at least 1,440 blocks below the wallet's own tip. **Nothing in the wallet deletes an archived payment**, and nothing
  deletes an outbox payment on a node's word alone: a lying node can mislead the wallet about a payment's fate, never make it lose its only copy. **`status` marks no note spent and does not
  scan**: a scan reads every block from the wallet's last one, can take long, changes what the wallet counts and may roll it back, so it stays the user's command, and a line that waits on it
  says to run it. The move is last, so a crash leaves a payment the next `status` finds. A node that does not answer does not stop a payment the wallet's record already decides (one node
  asked): the line says the node did not answer. A payment the scan decided asks no node at all.
  A user who wants the archive gone removes the `archive/` directory by hand; the wallet file's seed restores keys and coins, never the archive or the outbox, so **a restore onto another
  device has no archive** (and `restore` says so), while a restore over the same directory keeps both, and `list` shows what it finds (waiting and archived payments).
  **What "payment evidence survives a lying node and a restore" (Story 16.6) is, as built:** no node's word makes the wallet delete a payment file or the evidence archived with it, and both
  stay through a restore made **in the same directory**, because a restore does not touch them. They are not rebuilt from the seed, and neither is the record of what was sent (section 6.8). For an archived payment
  `list` says what the wallet's scan records **now**, or, where it has no record, what the archive file says and that no record does not mean it was not included.
- **How deep, and by whose tip (Story 21.4 and Story 21.9, D-835).** A node can say any tip it likes. The depth of the wallet's record is **the wallet's own scanned tip less the record's
  block** (in a wallet that keeps a note tree, the tip is no higher than the last block whose note root a scan checked: blocks a cut-short scan left above it do not count); no node's tip is
  in it. `status` does not scan; run `agc-wallet scan --node HOST:PORT` first to bring the wallet's tip up. The line says which tip it used: *"The depth rests on this wallet's scanned tip,
  block T"*, or *"... this wallet's last checked block, C (it has scanned to block S; the blocks above C are not checked)"*. A block a **node** names that the wallet has no record of is
  still counted to the **lower of that node's tip and the wallet's own**, and said as the node's: *"the depth rests on your node's tip, block N, which is below this wallet's scanned tip,
  block T"*; a wallet that has not scanned **past** it says no depth: *"... depth not seen by this wallet ... This wallet has scanned only to block T, not past block H ..."*. No "Paid:" is
  printed for a block the wallet has not scanned past. **1,440 is the one needed depth on every network**: it is the chain's rewind cap, and no `safe_depth` a node says lowers or raises it,
  so a node cannot make the wallet wait for ever by asking for more. (Tests and the local test tools can set a shorter one; the wallet's words then call it a **"test depth"**. No command of
  `agc-wallet` can set it.) The tip the wallet scanned to is itself built from blocks a node served, with no proof of work checked (D-803).
- **The evidence.** For an included payment the node serves, on request, the block hash, the header's bytes and the preimage of `body_root` (the count, the coinbase, the ordered
  transaction ids, the six list roots) with the payment's position. The wallet checks, with no node code: the payment's own id sits at that position, the preimage hashes to the
  `body_root` in the header, and the header hashes to the block hash. It stores the evidence with the archived payment. **Since Story 21.9 the evidence decides nothing.** Where the wallet
  has no record of the payment, evidence that does not place it or does not hold together is shown as *"your node claims ... but its evidence does not check"*, a node that sends none (an
  older node) is said to have given none, and nothing is archived. Where the wallet has a record, evidence that names the wallet's own block is said to; evidence that names another block or
  another hash at that height, that does not check, or is missing, is **said and kept with the archive**, and the wallet's record decides. These checks do not prove the node told the
  truth: a node that fabricates the header and its evidence together passes every one of them.
- **A pruning node answers too (Story 21.8, D-835) `[CANDIDATE]`.** Below its floor such a node keeps no whole block, only a record of it: the header with `H(pow_data)` in place of
  `pow_data` (155 B), each payment's statement and `H(proof)`, and the lists. From that record it says whether the note was spent by **these bytes** or by another payment, and serves
  the same evidence with the 155 B header, which hashes to the same block hash; the wallet accepts either header form, choosing by that hash. A record that does not match the node's
  chain or its own header is answered as unknown, with no evidence. Nothing new is stored. ⚠️ **A wallet from before this story cannot read the 155 B header:** it says the evidence does
  not check (*"the header is not the shape of an AGC header"*; by reading the old parser, not run with an old binary), archives nothing on it, and a payment its own scan has recorded is decided as before; with two nodes it is held. Update the
  wallet.
- **No plaintext beyond this machine without a flag.** A node address that is not literally loopback (`127.0.0.0/8`, `::1`, `localhost`; no name is resolved to decide) is refused before any
  connection: *"this connection would be unencrypted beyond this machine; pass --allow-plaintext to accept that"* (for an encrypted link use `https://` with `--node-cert-sha256`, Story 21.24b). `--allow-plaintext` is the user's explicit
  acceptance; it applies to every node of the command.
- **Reaching your own node from another device: an SSH tunnel (Story 21.24a, D-835).** The supported way is `ssh -N -L 18142:127.0.0.1:18142 -o ExitOnForwardFailure=yes -o ServerAliveInterval=5 -o ServerAliveCountMax=3 -o BatchMode=yes -i ~/.ssh/KEY USER@NODE_HOST`, then `agc-wallet scan --node 127.0.0.1:18142`, with NO `--allow-plaintext`: to the wallet the tunnel's end is loopback, and the link is encrypted and the node named by ssh's own host key (compare the first-connect fingerprint with the one on the node). The first time, run it without `BatchMode=yes` so ssh can show the fingerprint and ask; use a device only you use. Use a key, not a password; never `-g` or a `0.0.0.0` bind; when the tunnel dies, start it again. `--allow-plaintext` gives away the whole conversation (which payments are watched, which notes scanned, the tip, what is submitted) to anyone on the path, and lets that party rewrite the node's answers (Story 21.14, DW-1929), so a second node does not help behind one rewriter: a lab with no real balance, never otherwise. A tunnel does not make an untrusted node trusted (D-803). **TLS with a pinned certificate (Story 21.24b, D-835):** `agc-wallet scan --node https://HOST:18142 --node-cert-sha256 HASH`, the hash read on the node with `openssl x509 -in cert.pem -outform DER | sha256sum`; an `https://` address is accepted only with the pin (otherwise refused by name, before any connection), the pin replaces name checking (the node's certificate names only `localhost`, `127.0.0.1`, `0.0.0.0`), a different certificate is refused before any request with both hashes named, and the node's username and password come from `--node-auth-file` or `AGC_NODE_AUTH` (never an argument) and travel only over the pinned channel. A lost pin after a reinstall means the wallet refuses until the new hash is read. The full page is in [`wallet/README.md`](../../wallet/README.md); the tests are `story_21_24a_` and `story_21_24b_` in `wallet/tests/story_21_24a.rs`. `[CANDIDATE]`.
- **The host judged is the host connected to (Story 21.6, D-835).** A user part is no part of the host: `127.0.0.1@evil:1` is judged, and connected, as `evil`; the wallet drops the user part from the connection, so it is not sent (the command's own sentences still name the node as you typed it). After the host only `:PORT` may follow: `[localhost].evil:1` is refused as no node address, with or without `--allow-plaintext`. **`localhost` (any case) is
  connected to as the literal `127.0.0.1`**, which the wallet chooses and the system never resolves, so another local user who binds the same port on the IPv6 loopback is not reached. A node that
  listens only on the IPv6 loopback is named `[::1]:PORT` (a failed connection to `localhost` says so).
- **Every call ends, in time and in size (Story 21.6, D-835).** One deadline covers a whole call (connect, headers, body and trailers): **91 s**, which is 5 s to connect, 60 s for the node to
  start its answer (a submit makes it verify a proof), and 26 s for the largest answer the wallet reads at the slowest link it is sized for. A node that sends headers and withholds the body is
  given up on: *"HOST did not finish answering within 91s: the node is not answering. This wallet gave up on the call and took nothing from it; it does not know whether the node received the
  request"*, and the payment stays where it was. **The supported link between a node and its wallet is 2 Mbit/s from the node to the wallet** `[ESTIMATE]`: no figure is ruled for this link, it is
  this story's choice, taken from the slower direction (the upload) of the THIN profile of D-822, which is the answer's direction for a wallet away from home. **The largest answer read is 6 MiB**
  (4 MiB until Story 21.19),
  set as the client's decode limit; a larger one is refused by name, and so is a second message in one answer. **Story 24.7a (D-910): the pass-1 answer is paged by BYTES, never by a count of outputs.** A first payment carries an 800 B handshake trailer, so one block of first payments at the 2^25 B ceiling (21,063 of them) is about 17 MB of pass-1 data, over the node's 8 MiB encoding limit and this wallet's 6 MiB decode limit; the first version of this paragraph (a block served whole, "about 6.3 MB") did not hold for it. The node now bounds each answer by 4 MiB of ENCODED bytes (`MAX_PASS_ONE_ANSWER_BYTES`), a whole number of payments (a payment's two outputs, its trailer and its nullifiers are never apart; at least one a page), and a block that does not fit is served over several answers by a cursor `(height, payment_index)`: `next_cursor` in the reply, `cursor` in the next request. The wallet follows the cursor, refuses one that does not advance or does not name the payment after the last it was given, holds a page that is over 4 MiB by its `encoded_len` as a protocol error, requires each page to begin at the leaf after the one the page before ended on, reads a block again from its start (three times at most) if its hash, first index or leaf count changes between two pages, and runs the count of outputs, the count of nullifiers and the leaf partition (Stories 21.13 and 21.19) only on the whole block. The public-note
  read has no byte bound at the node (DW-359, open). The limits are per call: nothing bounds the length of a whole command, and a scan makes many calls.
- **`--second-node`** (Story 21.23, D-835, D-836; `[CANDIDATE]`, nothing clears I-9) is checked three ways before it is used, and compared at every run:
  1. **One node or two.** Both addresses are RESOLVED and compared as endpoints (the IP addresses and the port), not as spellings: `localhost:18142` and `127.0.0.1:18142` are one node and the same address twice is refused. `localhost` is never sent to the resolver (it is `127.0.0.1`, as the transport dials it); only the host you typed is ever resolved, never anything about a payment. A name that resolves to several addresses is the same node as another address when ANY of them is shared, since one overlap is enough for one machine to answer both. Two loopback addresses, or two addresses with an IP in common, are said to be ONE MACHINE and one operator, whatever their port: this is said, not refused, and it means they show nothing about independence. A name that does not resolve is refused by name and never read as "different".
  2. **The identity key.** The wallet asks both nodes for their own `Identify` key (an empty request) and refuses the same key twice. This catches a misconfiguration only: a proxy relays the key, and one operator can run two keys. A node that does not give its key is "not compared", never "different".
  3. **The comparison at the common tip.** `status` and `scan` compare the two nodes by block hash and note root over whole header windows (Story 21.18's route, Story 21.11's `compare.rs`) that end with the window holding the LOWER of the two tips, and say the first height where they differ, the common height and whose word each side is. The range is chosen from the two tips alone, so the second node is sent range requests and NEVER a payment, its id, its nullifier, its commitment or a block a payment is in (D-836, Ege); the comparison is made at every run with a second node, whatever the first node said of any payment (`unknown`, refused, superseded: a negative verdict included). `scan --second-node` also compares the tip, the block hash and the note root at the common height, not only the count and the sum of the notes it found.
  **What this cannot show, written:** one operator running two nodes, or one intermediary on two plaintext links (Story 21.14's rewriter), still passes every check; two nodes that agree are not proof. The answers are Story 21.24b (a pinned certificate names the machine) and Story 21.32 (the names; the page is [`second-node.md`](../operations/second-node.md)). Tests: `wallet/tests/story_21_23.rs` (`the_same_node_under_two_spellings_is_not_two_nodes`, `a_second_node_is_compared_when_the_first_says_unknown`, `story_21_23_`), written in the no-test window and owed.
  A plaintext address beyond this machine is still refused before anything. ⭐ **Since Story 22.11 (D-836) `status` asks it NOTHING about any payment** (a node that is asked learns the payment, finding L14): it is named once (*"Your second node (HOST:PORT) was not asked about any payment ..."*) and compared as above. There is no *"confirmed by two nodes"* line and no second node that "did not answer" about a payment. `scan --second-node` scans the second node into a copy of the wallet, shows how its notes differ (a node can omit
  outputs, and the wallet cannot see what it was not shown), and keeps only the first node's scan. (What removes the copy: section 4.7.)

**The vocabulary of a claim (the single source is `wallet/src/words.rs`; the CLI prints nothing about a payment that does not go through it).** Every statement says what it rests on.
**Over the wallet's own record (section 6.7):** *"Included: this payment is in block H of the chain your node (X) served and this wallet scanned, D blocks deep. The wallet does not check proof
of work: a chain a node invented, consistent with itself, passes this too."* (X is the node that served the block to the **scan**, which need not be the one `status` asks); *"Superseded: block H of the chain your node (X) served and this wallet scanned spends a coin of this payment and does not hold
this payment, D blocks deep. So a different payment of this coin was mined there, and nothing arrived from this payment."* (archived, not deleted; the line adds that the list of the coins a
block spends is that node's, and the note root does not bind it). **With no record, it is a node's claim and is worded as one:** *"Your node (HOST:PORT) says this payment is in block H, but
this wallet's own scan has no record of it. Nothing was archived ... No record does not mean it was not included: do not pay again on it. ..."*, with what finds it (section 6.7); *"Your node (HOST:PORT) claims this payment is in block H, but its evidence does not
check: ..."* (for a payment another one beat, each such line says *"a different payment of this coin was mined"* in place of *"this payment is"*); *"Your node (HOST:PORT) says this coin was
spent in block H, D blocks deep, and did not say whether by this payment"*; *"Your node (HOST:PORT) reports ..."* (a city's removal notice or any figure it gives). **A merchant's "paid" states the block, the depth and the trust it rests on, and is said only over the wallet's own record of the payment:**
*"Paid: in block H of the chain your node (X) served and this wallet scanned, D blocks deep, confirmed by your node only"* (or, where the one node asked
did not name that block as this payment's, said another thing or did not answer, *"resting on this wallet's scan alone: the node asked did not confirm it"*, or, where no node was asked because the scan decided it (Story 22.11), *"resting on this wallet's scan alone: no node was asked"*), with *"a reorganisation can still undo it until it is 1440 blocks deep"* while it is shallower,
followed by whose tip the depth rests on (above) and *"this wallet does not check proof of work"*. No "Paid:" is printed for a block the wallet has not scanned past.
**Never:** "final", "irreversible", or any sentence that states a payment's fate as a fact of the world rather than of the chain this wallet scanned, or of a node's claim. A test greps the wallet's source for both words.

**"Seen by your node" (Story 16.22, D-805 section 6): the one state between submit and the first block, and never a confirmation.** When the node says a payment is PENDING, the answer also
says whether its pool holds THIS payment (every field equal, the proof ignored) or a different payment of the same coin, and whether it also saw a conflicting one. The wallet says:
*"Seen by your node (HOST:PORT), not yet in a block. That is its word; a different payment of this coin can still be mined instead."* (with both nodes holding it: *"Seen by your two nodes
(A, B), not yet in a block. ..."*); *"Your node (HOST:PORT) holds a different payment of this coin, not this one. Until a block holds yours it may never be mined."* (never "seen"); from an
older node, *"Your node (HOST:PORT) reports it pending, and did not say which payment it holds"* (never "seen"). A conflict seen is a warning, whichever node saw it: *"Warning: a different
payment of the same coin was also seen; until a block holds yours, either can be mined."* The words "confirmed", "paid", "final" and "received" are never used for this state (a test greps
its phrases), and the merchant's "Paid" line (above) never becomes true on it: a conflicting payment can be handed straight to a pool, so a pool holding a payment says nothing of a block.

### 6.6 Spends are learned from the chain (Story 21.19, D-835) `[CANDIDATE]`

**When a note is spent.** When its nullifier is listed by a block the wallet scanned, when a scanned block holds the two outputs of a payment of the wallet's that spends it (Story 21.9,
section 6.7: a block that holds a payment spends its coins, whatever it lists), or, for as long as its payment is in the outbox, because that payment is pending
(its notes are not offered again). Nothing else spends a note: no answer about a payment does.

**Where the list comes from.** Each block's nullifiers travel in the pass-1 read the scan already makes (`GetAgcEncryptedOutputs`, one repeated 32-byte field on each
block: both payment lists, in the block's order, a two-input payment giving two). The request names a cursor only inside a block the wallet is reading (Story 24.7a, D-910: a block can take several answers), and there is no new route, so the node learns nothing more
(rule 3). The wallet computes the nullifier of every note it holds, dust included, on the device (`H(sk, commitment)` under the note's own key, the address's or an
award's) and compares it there. The cost is about 15 % more scan bytes `[INFERRED: 32 B against about 210 B a payment]`. That estimate is for a one-input payment,
which adds 34 B to the answer (the nullifier and 2 B of framing); a two-input payment adds 68 B. `[DERIVED]` from `grpc.rs`; no scan's bytes were measured.

**What the wallet holds the list to.** Each nullifier is 32 bytes. A payment appends two encrypted outputs and publishes one nullifier or two, so a block lists **at
most one nullifier per encrypted output and at least one per two** (none for a block with no payment). Anything else is a fault of the node.

- **A node that lists none for a block that holds payments** (a node from before the field, or one that withholds it) has not answered. It is never read as "no coin
  was spent": the scan stops at that block and takes nothing from it, and says: *"Your node (HOST:PORT) did not say which coins were spent in block H, which holds
  payments: ... No note found above the last block whose note tree a scan checked is counted, and a coin that a block read before this one showed spent is already
  not counted; a coin spent in block H or later may still be counted. Scan a node of the current version."* A wallet restored against such a node therefore counts nothing it found above its last checked block (nothing at
  all on a first scan that never reached the tip). A block with no payment is scanned from any node: it spends nothing.
- **An older wallet against a newer node** reads at most 4 MiB an answer. With the nullifiers, the answer for a very large block (more than about 22 MB of payments,
  `[INFERRED]` from the size bound in `grpc.rs`) is larger than that, and the older wallet refuses it and cannot scan past it: update the wallet first.
- **A pruning node** serves the same list for a block below its floor, from the payment statements it already keeps (nothing new is stored). A block it cannot serve at
  all is its error; the scan stops there and takes nothing from it.

**The mark sits at a height.** It records the block that showed the spend. A rollback below that block (a reorganisation, a refused note root, `rescan`) removes it,
and the note's path comes back from the tree's journal; the blocks scanned again mark it again if they show it. `status` does not decide a payment from a spend mark: it decides from the
payment's own record (section 6.7). If a reorganisation undoes a spend after its payment was archived (deeper than the 1,440 blocks the
wallet waits for, so deeper than the chain's own cap), the note is unspent again and can be chosen; the chain refuses a second spend of it if the first is mined again.

**A wallet file from before this.** Its spent marks have no height (a node's "included" word, or "a different payment was mined", made them). They stay: no rollback
removes the first kind, and `rescan` still clears the second. Neither is a record of a payment (section 6.7), so neither archives one. The scan never turns an "included" mark into one a rollback can undo. The blocks the file had already
scanned were never read for spends, so `scan` and `list` say *"This wallet scanned blocks up to N before it read which coins a block spends, ... `agc-wallet rescan
--node HOST:PORT`, without --from, reads those blocks again."* until that is done. A payment waiting in such a wallet's outbox, mined before the upgrade, is archived
only after a rescan of its block (section 6.7).

**What stays a node's word.** The note root binds commitments, **not nullifiers**, and a root check says nothing about the list. So a node can:

- **hide a spend** (put other bytes in a nullifier's place, or leave one out where the block still meets the count rule: the rule counts the entries, it does not
  match them to payments and does not refuse a repeat): a spent coin is counted, as before this story, until a scan that reads that block from an honest node
  (`rescan`);
- **claim a spend that never happened**, for example of a coin it saw offered (it knows that coin's nullifier from the payment): the coin is not counted until a
  rollback below the claimed block, or a `rescan` against another node. A refused note root takes such a claim back; a matching one keeps it, and so does a scan that stops (the node can stop answering) before any root
  check: the coin stays uncounted until that rollback or `rescan`.

Neither moves money. The defences are the header-chain story (21.18) and the two-nodes story (21.23, a comparison at the common tip: one operator running two nodes still passes; 21.24b and 21.32 are the answers). `scan --second-node` shows how two nodes' balances
differ, over the blocks not yet scanned. A node can also keep a wallet from scanning by listing nothing.

### 6.7 A payment's inclusion is a fact of the chain the wallet scanned (Story 21.9, D-835) `[CANDIDATE]`

**What the scan matches.** While it reads a block, a scan that keeps the note tree matches the block's leaves against the two output commitments of every payment beside the wallet: the files in
`outbox/`, `outbox/refused/`, `outbox/abandoned/` and `archive/` (bytes 64..128 of a 778 B payment, 96..160 of an 822 B one). It is done then because the tree keeps no leaf it does not track:
afterwards there is nothing to look in. It costs one lookup a leaf, whatever the number of payments kept, and sends nothing. A payment file that cannot be read stops the scan before it reads a
block.

- **Included:** the two outputs are **adjacent leaves** of one block, in either order (D-836). A payment with no change has a zero-value change output sealed to a key nobody holds; it is
  still a leaf.
- **Superseded:** the block lists a nullifier of the payment (either one of a two-input payment's) and holds **neither** output: another payment spent that coin.
- A block that holds one output, or both apart or in two blocks, records nothing.

**The record** is the height, the first of the two leaves, the block's hash and the node that served the block, saved in the block's one atomic save. It counts once the block is at or below the
last block whose note root the scan checked. **A rollback below it undoes it** (a reorganisation, a refused note root, `rescan`), and the scan or the rescan says so: *"The chain this wallet
scanned changed, or is being read again: the payment kept at PATH was recorded as included in block H. That record is undone ... The payment may still be mined, or be in a block not yet read
again: do not pay again on this. The same bytes can be offered again with `agc-wallet submit PATH --node HOST:PORT` ..."*, or, if the blocks read again hold it elsewhere, *"... and is now
recorded as included in block H2"*. The offer of the same bytes is made only for a payment that was recorded as **included** and whose file is not in `outbox/refused/` or `outbox/abandoned/`:
a user who saw a payment refused, let it go or saw it beaten may have paid again since from other coins. `list` shows a record that is not checked yet as that, never as no record.

**No record is not "not included".** A scan does not read a block a second time, and it matches only the files that were there when it read it. So a payment mined in a block this wallet had
scanned **before this version**, or before the payment's file was beside the wallet (copied in later), has no record. Nothing infers anything from that: the payment stays in the outbox, its
coins are not offered again, `status` says that no record does not mean it was not included and not to pay again on it, and names what reads the block again:
`agc-wallet rescan --node HOST:PORT --from H` (H: the block the node names, or the block where the wallet saw the coin spent). A `rescan` that the tree's journal cannot undo that far starts
from the wallet's last checked copy, or from block 1. A wallet file from before this opens as it is: no spent mark and no archived payment is changed.

**What this does not show.** The wallet checks no proof of work (D-803). **A node that invents a whole chain, consistent with itself, with the payment's two outputs in it and the note root to
match, passes** (section 6.7a: the header check asks for no work either). It knows the outputs: it was sent the payment. "Superseded" rests on less: the note root does not bind a block's nullifiers (section 6.6), so even a node serving the true
chain can add a payment's nullifier to a block's list and have the wallet record it as superseded. No money moves; a `rescan` against another node takes the record back. And **with one node,
the wallet's word is only as good as the node it scanned**: the node `status` asks cannot change the record, the node the wallet scans can.

### 6.7a The blocks a scan reads form one chain from the network's genesis (Story 21.18, D-835) `[CANDIDATE]`

**What the wallet holds the node to.** Each network's genesis hash is compiled into the wallet. For every block it reads, the scan asks for the header (`GetAgcHeaderRange`, a range of
heights that names nothing of the wallet's, 155 B a header), recomputes the block hash from it, follows the parent (block 1's parent is the genesis), and compares the header's
`note_root` with the root of the tree it builds from the served leaves, before it stores anything of the block. The newest block's header is read first: its age is shown by `scan` and
`status` (`status` reads the newest block of `--node` only, not of a `--second-node`), and a tip dated further ahead of this device's clock than the chain's future time limit is refused (240 s on MainNet and TestNet, 540 s on LocalNet; the wallet reads the
node's own constant). A wrong `--network` is said as that, not as a lying node: *"this node serves a chain whose genesis is not MainNet's: check --network"* (`scan`, and `status` for a
payment's evidence). There is no bound on the height from the clock: the chain has no minimum spacing between blocks.

**A node that cannot give a header** (an older node, a node that does not allow `get_agc_header_range`, or a pruning node below its floor, which refuses those heights by name) is not an
error: the scan goes on as it did before and says *"The chain check was not possible for some or all of this scan: ..."*. `status` says the tip's age could not be read.

**What this does not do. Read this before relying on it.**
- **Nothing checks proof of work.** A chain a node invented, consistent with itself and dated by its own clock, passes every one of these checks. A node that holds back the header read
  gets the older behaviour, with a sentence saying so: it can always choose that.
- **It adds nothing to the separation of the networks.** That was already bought by the compiled-in first leaf of the note tree and the network-tagged header hash; this check only names
  the mistake.
- **It covers the blocks a scan reads.** A block read by an earlier version, from a node without the read, or below a pruning node's floor is not checked later; `rescan` reads it again.
- It does not check a block's `body_root`, so the lists of spent coins and a block's epoch placement stay a node's word (section 6.6); a garbled view tag or ciphertext still hides a payment from the scan (DW-1540; `check-blocks` finds it, section 6.5).
- It is the prerequisite of a quiet-network notice (Story 21.31) and of any future work check, and no more. Nothing here is audited (I-9).

### 6.7b A founder checkpoint the wallet holds (Story 21.31, D-835, D-837 item 8, D-915; 2026-12-11) `[CANDIDATE]`

**What it is.** A founder checkpoint is a signed `{height, block_hash}` (`docs/design.md` section 2.3): the founder key vouches that block `height` is `block_hash`. A node uses one
to refuse a reorganisation away from a block it already follows. Since Story 21.31 the wallet holds the newest one it has seen and holds the chain it scans to it. It gets one from
its node (the read-only route `GetAgcFounderCheckpoint`, an empty request that names nothing of the wallet's, asked once by every `scan` and `rescan`) or from a file you give it
(`agc-wallet checkpoint add FILE`: the 8,025-byte checkpoint or its hex). `agc-wallet checkpoint show` says what is held and what it means; `agc-wallet checkpoint clear --yes`
removes it. Every sentence is in `wallet/src/founder.rs`.

**What the wallet checks.** The signature, against the founder key compiled into the wallet: both halves of the hybrid signature (Ed25519 and SLH-DSA, `docs/mechanisms.md` section
1.5), over a digest bound to the network and its genesis, by the node's own rule and in the node's order. Then the chain: when a scan reads the block at the checkpoint's height its
hash must be the checkpoint's, or the scan stops and stores nothing of that block or after it; a node that would roll the wallet back below the checkpoint's height is refused; a
node whose chain does not reach the height is behind, and the checkpoint stays held.

**What each network can check.**
- **LocalNet:** the founder key is published (anyone can sign for it). The check runs end to end, and the wallet says "signed with LocalNet's published key", never "vouched for".
- **MainNet and TestNet:** the SLH-DSA half of the founder key is a placeholder until the keys are made (Story 23.8), so no checkpoint can be made or checked there yet. The wallet
  says so: no founder checkpoint is held, none can be made yet, and nothing vouches for the chain beyond your node's word.
- **On no network:** proof of work (section 6.7a), whether the checkpoint is on the heaviest chain, and a block the wallet scanned before it held the checkpoint and no longer keeps
  (it keeps the last 2,000 blocks' hashes): that one is said UNCHECKED, and `rescan` checks it.

**Ege's three conditions (D-837 item 8), as built.**
1. The newest checkpoint is kept, and an older one never replaces it. Two checkpoints that both verify at one height but name different blocks mean the founder key signed two
   histories (a stolen key, or a mistake): the wallet keeps the first, stops every scan, names both hashes, and goes on only after `checkpoint clear --yes`.
2. The retirement rule, as far as a wallet can follow it: binding checkpoints end at block 7,650,100 on every network (`R_b`); the node may end them earlier by measured mining
   (`R_a`), which a wallet cannot see. A checkpoint taken while the wallet's scanned tip AND the checkpoint's block are both below 7,650,100 BINDS; one taken at or above it, or one
   for a block at or above it, is ADVISORY: the wallet says whether it agrees with the chain it scanned and binds nothing.
3. The words say what a stolen key could do: "Vouched for by the founder's key up to block H." comes with "This wallet checks no proof of work: a stolen founder key could vouch for an invented chain, and this wallet would call it vouched for." In a node the same key can only pin a branch that
   already carries at least half of the work (D-231 section 4); a wallet, which checks no work, has no such limit.

**Where it is kept.** A file beside the wallet file, `<wallet file>.founder`: public data, not sealed, written atomically, and checked again on every load (a file that does not
verify is ignored, said, and left as found). The wallet file itself is not touched. Nothing here clears I-9.

### 6.8 The record of what the wallet sent (Story 21.26a, D-835) `[CANDIDATE]`

**What is recorded.** For each payment the wallet builds, `send` (one input or two) and `sweep` alike: the **recipient** (a sweep's is the wallet's own address), the **amount**, and the
**opening of the recipient's output**: `rseed` and the epoch the output was created in (the "stamp"), which with the address and the amount recompute the output's commitment
(`H(note, pk, amount, r, stamp)`, `r` derived from `rseed`). With them: both output commitments (what the scan's record is looked up by, section 6.7), the payment's name (its file's) and
the network it was built for. Nothing else: not the city, the fee or a time.

**Where, and when.** Inside the wallet's encrypted file, and so in the copies the wallet makes of that whole file, which are encrypted the same way (a save's temporary file, and the copy `scan --second-node` scans into); never in the clear: without the passphrase no recipient, amount or opening can be read. It is saved **before the payment file is
written to the outbox**, so before any node is sent a byte of it: a kill after that leaves the record on disk. If it cannot be saved, nothing is written or offered, and the command says so.
So an entry can stand for a payment that never left: where the payment file could not be written after the entry was saved, or where the save reported a failure after the new wallet file was
already in place. `sent` shows such an entry with no payment file.

**Who can read it.** Whoever opens the wallet file with the passphrase reads every entry: a list of whom the wallet paid and how much, which grows with each payment and which no command
removes. `sent` prints each opening on the screen, and with the address and the amount an opening shows which output on the chain that payment made. So treat what `sent` prints as you would treat the list itself.

**What it says.** What was **built**, never that it was offered or arrived. `agc-wallet sent` lists the entries, oldest first, and asks no node. Beside each it says what the wallet knows:
where the payment's file is (`outbox/`; `outbox/refused/`, which is a node's word, and whoever holds the bytes may still put them in a block; `outbox/abandoned/`; `archive/`; or no file,
and then the wallet cannot say whether the bytes left the device), and what its own scan records of it (section 6.7), or that no record does not mean it was not included. A payment that was
refused or abandoned keeps its entry. No rollback, `rescan` or archiving removes one, and no command removes one.

**What has no entry.** A payment built before this version, by another wallet file or on another device, or before a restore from the seed. A wallet file from before opens as it is, and
nothing is made up for its past payments; `sent` says so, and counts the payment files beside the wallet that have no entry (where it cannot read them, it says the count was not made, and still prints every entry). ⚠️ An `agc-wallet` from before this version that opens a newer
file does not know the entries, and drops them the first time it saves the file.

**Size.** One entry is at most 512 B of the file (`SENT_RECORD_MAX_BYTES`). The number of entries is not bounded: one for each payment the user builds, never anything a node or another
person adds (at ten a month, under 62 KB a year `[ESTIMATE]`). Building a payment costs one save of the file. A scan's write per block stays under its bound (section 4.7): the entries are
part of the file's size, and a scan saves a larger file less often.

**The test tools.** `agc_pay build` and `agc_load build` record what they build in the generating wallet's file. `agc_load build` records its whole stock in one save after the last payment, so a
build that is killed, that fails on one payment, or whose save fails leaves payment files with no entry.

**Not built.** A receipt that hands the opening to someone else is Story 21.26b.

### 6.8a A payment the scan does not find (Story 22.15, D-836, L9) `[CANDIDATE]`

**What a scan does not promise.** A payment with a wrong view tag or a broken ciphertext is not found by a scan: the wallet finds a payment by the tag and the ciphertext it reads, and a sender (or software) that gets either wrong leaves a payment on the chain that this wallet does not show. The scan says so, as its last line: *"This scan finds a payment only if its tag and its ciphertext are as this wallet reads them. A payment made with a wrong tag or a broken ciphertext is not found. ..."* It is a standing line, not an alarm, and no wording here says a scan finds every payment.

**The recovery: `agc-wallet import-note`.** The sender runs `agc-wallet sent`, which prints, for each payment, the commitment of the recipient's output and its opening (the amount in base units, `rseed`, the stamp). The recipient runs `agc-wallet import-note --commitment HEX --amount N --rseed HEX --stamp E`. The wallet checks that the four make that commitment under THIS wallet's own key (an opening for other keys, or with an amount one base unit off, is refused and nothing is stored), that the note is not already held and the opening not already recorded, then records the opening in the encrypted wallet file. It asks no node. The NEXT SCAN stores the note when it reads the block whose output has that commitment, by the commitment alone: the output's tag and ciphertext are never read, and the note takes its place in the wallet's own note tree like any found note, so it is spendable. If this wallet has already scanned past that block, the command says so and names the `rescan --from H` that reads it again; the opening is kept by `rescan`. A commitment no scanned block holds stays pending and is said (above); it is neither counted nor spent.

**What it does not do.** It recovers ONE note. It does not advance any pair counter: under the pair keys a first payment whose handshake did not accept leaves no pair, so each later payment of that sender needs its own opening (DW-1980). It does not say who sent the payment. It trusts the opening only as far as the block's own commitment: an opening that opens to a commitment on the chain under this wallet's key is this wallet's money, whoever gave it, and one that does not is never stored. It takes its values as arguments, which other users of the machine see while it runs (DW-1979).

**The counts, on request.** `scan --counts` and `rescan --counts` (no other command) print what the scan read: outputs, handshakes tried and refused, outputs that matched a tag this wallet watches, of those how many did not open, and how many matched no tag. Most outputs are other people's, so matching no tag is the normal case. The tags are 4 bytes, so a chance match is rare (about one in 2^32 per output for each tag watched `[INFERRED]`, DW-1981); a nonzero "did not open" is a collision or an output built to carry one of your tags. It is not an alarm and not proof that anything was hidden from you; a zero proves nothing about a payment made with a wrong tag or a broken ciphertext. Never printed without the flag.

### 6.9 A refusal is one node's word (Story 21.10, D-835) `[CANDIDATE]`

A node that refuses a payment can relay it all the same. So a refusal frees nothing.

**What is held.** The coin of every payment in `outbox/` and in `outbox/refused/` is neither counted as free nor offered for another payment.

**A held refused payment stops `send`.** `send` builds nothing while any payment in `outbox/refused/` is held and the wallet's scan does not record it as mined in a **checked** block, with `--node` or without.
Holding the coin alone is not enough: the next `send` would take **another** coin, and if the "refused" bytes were relayed, both payments could be mined. With a node, this is judged after the command's own scan and
release, so a payment that is due blocks nothing. The stop names the file (and how many more there are) and the ways on: `submit` the same bytes to another node; `abandon`; or `scan`, under the condition below.
A payment with no record of where it was built, or whose scan was rolled back below that block, stops `send` until `abandon`. `outbox/abandoned/` stops nothing: `abandon`'s warning is the user's informed way
out. **`sweep` is not stopped by a refused payment** (it pays only the wallet itself, so nobody is paid twice; it still leaves held coins alone). A refused **sweep** stops `send` like any other refused payment. An
unanswered payment still stops both, as before.

**The one release rule**, for a refused payment and for one no node answered (the unanswered guard of section 6.4). When the wallet builds a payment it records, inside its encrypted file, the block it had scanned to
and the number of leaves its note tree held then. The scan records the first later block that adds a leaf (`moved_at`). The wallet lets the payment go only when the last block whose note root its scan checked is at
least 260 blocks past `moved_at`: the root window (200 blocks, `ROOT_WINDOW_LEN`) and a margin of 60 (`RELEASE_MARGIN`, about an hour, D-919), both compiled in. No node's word about a window or a tip is read, so none shortens the wait; **but the wait rests on the chain the user's own node
served and the wallet scanned, and the wallet checks no proof of work (D-803): a node that serves an invented chain, consistent with itself, can make the wallet let go early.** The node counts its window from the
last height at which the payment's root was current, which is the block before `moved_at`, so on one chain the wallet lets go 62 blocks after the node's last acceptance at the earliest. While no block has added a
leaf, the root is still current and the coin is held, however many blocks pass. At 60 s blocks, where every block adds a leaf, the wait is about 4 h 20 min; a node that is behind only makes it longer.

**Never by this rule:** a payment the wallet's scan records in a block, checked or not; a payment with no record of where it was built (built by an older version or another wallet file, or before a restore: this
includes every payment an older version moved to `outbox/refused/`, which now holds its coin again and stops `send`); and a payment whose scan was rolled back below the block it was built at (a reorganisation as
shallow as one block just after the build does this, and so does a `rescan` from at or below that block, or without `--from`). `agc-wallet abandon FILE` lets each of them go. **Every sentence that says a scan can
let a payment go says this condition with it, and says what the wait rests on.**

**A record in a block no root has checked** (a scan cut short) is not "mined": the payment stays held, `send` stays stopped, it is never let go on that record, and it is said as not yet checked. Only a record in a
checked block says *"It paid its recipient: do not pay that again."*

**When it runs.** `scan` and `rescan` after reaching the tip, and `send` and `sweep` after their own scan; never on a second node's copy of the wallet file. `send` and `sweep` still refuse at once, without scanning,
while an unanswered payment is in the outbox: run `scan` first. A released file moves to `outbox/abandoned/`, never deleted, and the command says it let the payment go, why, and where the file is. Where the
wallet's scan records that another payment spent a coin of it, the sentence says that coin is not free. `scan`, `rescan` and `list` say of every payment still held why it is.

**A move that fails is said**, with the file and the reason. After a release: the file stays, holds, keeps its unanswered marker if it had one, and a later scan tries again. After a refusal: a file that cannot
move to `outbox/refused/` stays in `outbox/` with the unanswered guard, so nothing else is built until it is settled.

**The one release at once.** When `send` or `sweep` is refused, the wallet checks with its own data whether the payment's epoch has passed: a payment enters only a block of its own epoch, and a reorganisation reaches
at most 1,440 blocks below the tip, so if the epoch of the block 1,439 below the wallet's checked tip is later than the payment's, no block can take it. The node's reason is not read. This too rests on the chain the
user's own node served and the wallet scanned (no proof of work is checked). `submit` does not open the wallet file and releases nothing; the rule above does, at a later scan, where its condition holds.

**The watch goes on.** The scan matches `outbox/refused/` and `outbox/abandoned/` for ever (section 6.7), so a payment a later block or a reorganisation brings in is recorded as mined, its coin is marked spent, and the
user is told: *"A payment a node refused was mined in block H ..."* or *"A payment that had been let go (by you with `abandon`, or by this wallet itself) was mined in block H ..."*. **A `send` whose own scan is the
first to show that builds nothing:** by then the old coin is spent, and this send could pay the same person again from the change. The same command run again goes ahead (unless another refused payment is still held).

**A mined payment whose offer is still unanswered** goes on stopping `send` and `sweep`. `submit FILE` settles it where the node says it holds these bytes; `status` settles it by archiving it, which it does only for
a file in `outbox/` and only once the wallet's own record is at least 1,440 blocks below its checked tip.

**What the user is told to do.** Offering the same bytes to another node (`submit FILE`) is safe: the nullifier is the same, so at most one block takes them. A refusal on `submit` keeps the unanswered guard. `submit`
says what is held only from where the file is among this wallet's directories: nothing is said to be held for a file in `outbox/abandoned/`, and nothing either way for a file elsewhere. A file in `refused/` that another
node then accepts stays in `refused/`: its coin stays held and `send` stays stopped until the scan records it as mined or it is let go; `status` (which reads `outbox/` only) does not report it.
A file in `abandoned/` that a node does not refuse stays in `abandoned/` with no coin held for it: `submit` warns that if these bytes are mined and the user
also pays again from another coin, the recipient is paid twice.
A `submit` that gets no answer (a lost, late or unreadable one, or a node that cannot be reached) does not say the payment was not offered, since the question of where it is
carries the whole payment. It says the wallet does not know whether the node has it, and what holds follows from the file's place, as for a refusal.

**`abandon`** takes a file in `outbox/` or `outbox/refused/` and goes on only if the user types `abandon`. With no record of the payment it warns that the old bytes may still be mined, that a new payment made from
another coin may then pay twice, and that the balance may count a coin already spent. Where the wallet's checked record says the payment was mined, it says that instead, and not to pay again; where it says another
payment spent a coin of it, it says so, and does not say that coin can be used again.

**A file in `outbox/` or `outbox/refused/` that is not a payment** stops every command that must know which coins are held; the error names the directory and says to move the file away.

**What this does not do.** (1) The release rests on the chain the wallet's own node served: the wallet checks no proof of work (D-803), so a node that invents 260 blocks consistent with themselves can make the wallet
let go early. `rescan` rebuilds the spent marks from whatever chain is scanned; it brings back no anchor. (2) The window release is about blocks ADDED to the chain as scanned, not about a reorganisation. The last block that can take the bytes on that chain is
`moved_at + 199`, and the earliest release is at a checked tip of `moved_at + 260`, so **a reorganisation 62 blocks deep is enough at the earliest release** (one block more for each block later), far inside the 1,440 the chain
allows. Whoever holds the bytes and can make that reorganisation can put a let-go payment into a block of the new branch; the watch records it and says so, but a payment made again meanwhile has then paid twice.
Only the release at once (a passed epoch) allows for the whole 1,440. (3) `abandon` is the user's own
word: a payment sent again after it can be paid twice. Nothing here is audited (I-9).

### 6.10 What the wallet does now, in short (Epics 18 and 21) `[CANDIDATE]`

This section only gathers what the sections above say, so a reader has one list. If it and a section differ, the section is right.

**Whose word a sentence rests on.** Every sentence about a payment or a balance is made in `wallet/src/words.rs`, and where it states a fact about money it says whose word that is: this wallet's own scan, *your node (HOST:PORT)*, *your second node*, two nodes, or a receipt. `route.rs` and `main.rs` build no such sentence of their own. `wallet/tests/trust_words.rs` reads the whole source, strings that continue onto the next line included, and fails if "Paid", "Confirmed", "Nothing was spent" or "the network" stand outside the few sentences that carry their source. After a node has only taken a payment, `send` says the fee and the owed amount are in the bytes and reach the city when a block holds the payment. It never says they were routed.

**The archive and the second node (Story 21.11, D-836).** The archive record (format 2) keeps `spent_by`, `pending_is`, `conflict_seen` and `safe_depth` as each node sent them, with the node and the height, in a record bounded at 512 KiB (a long id list is cut to its count, hash and a window; a record of format 1 reads the fields as unknown). `compare-archive --node A --second-node B` compares the two nodes' block hashes and note roots over a header range wider than the archived blocks, naming the first difference; no payment, nullifier, id or commitment is sent and no height a payment chose. Agreement is not proof. There is no undo command: a spent mark is a fact at a height and a rollback undoes it (Stories 21.9, 21.19).

**The node's own state.** A node says whether it is synced and how old its newest block is. A node that is not synced, or whose newest block is older than the wallet allows, gets a sentence that names it, and the wallet decides nothing on its word: nothing is archived, released or called lost. A node that sends neither field is said to be unknown, never synced.

**The scheme refusal.** `https://` is accepted only with the node's certificate pinned (`--node-cert-sha256`); any other scheme is refused by name. A pin with `http://`, or with `--allow-plaintext`, is refused. A node beyond this machine without the tunnel or the pin is refused unless `--allow-plaintext` says the user accepts an unencrypted link. The tunnel and the pin are described in `wallet/README.md`.

**The unanswered guard.** A payment offered to a node that did not answer, or answered without naming those bytes, stays in the outbox with a marker. `send` builds nothing else until a node takes or names the bytes, the wallet's own scan records the payment, or the payment is let go (sections 6.5 and 6.9).

**`abandon`.** The user's own word that a payment is dead. It moves the file to `outbox/abandoned/`, never deletes it, and warns, as section 6.9 says, that the bytes may still be mined.

**Dust.** A note worth less than one payment's fee is kept, never deleted, and said apart from the balance (section 4.7).

**The receipt.** `receipt` writes a file that proves a payment of an amount to an address's first key sits in a block this wallet's scan recorded. It needs the block's inclusion evidence. `status` keeps none for a payment the scan decided, so `receipt PAYMENT --node HOST:PORT` asks that one node for it, once, and says first that the node learns the payment is asked about. Without `--node` nothing is asked. `check-receipt` checks it against the node the reader names. It does not prove who paid (`wallet/README.md`).

**Sealed files.** The payment files in `outbox/`, `outbox/refused/`, `outbox/abandoned/` and `archive/` are sealed under a key from the seed. A command that reads them unlocks the wallet first. A file that does not open is said to be sealed or damaged, never read as a non-payment (Story 22.14).

**`--details-stdin`.** For `send` and `award-pk`, the recipient, the amount, the city or the award code are read from standard input, after the passphrase, so they are not in the process list. Giving them as arguments too is refused (Story 22.14).

## 7. The demurrage vocabulary (the single source)

The founder approved the framing (D-52). Every surface uses these terms and no others for this concept.

| Say | Never say |
|---|---|
| "contributed to {city}" · "your coins have contributed X to {city}" | fee, tax, penalty, charge, cost, loss, deduction, levy |
| "routes Y to {city}" (in a send) | "you pay Y", "you are charged Y" |
| "lose a little value each month" (the plain mechanism) | "you lose money", "you are being drained" |
| "settles to the city when a coin next moves" | "due", "owed to the network", "arrears" |
| "the value goes to the city you chose" | "burned", "destroyed", "taken" |
| "worth now" · "what you own" | "face value" as a balance, "available" for a figure that is not `a − owed` |
| "held 7 months — since 3 Mar 2027" | "epoch 7", "age 7", "n = 7" |

**The rule behind the table:** lead with where the value went, and **name the city in the same view as the amount**;
a line that states a contribution and omits the choice is a defect, not a wording preference. The honest framing is
also the kinder one, because under D-7 the value is routed to a city the holder chose, not destroyed.

⭐ **Story 16.6 (D-803): the second half of this vocabulary is whose claim a statement is.** A wallet statement about a payment names its source ("your node (HOST:PORT)", "your second node
(HOST:PORT)", "two nodes") and never says "final" or "irreversible"; a merchant's "paid" states the block, the depth and the trust. The words are in section 6.5 and in one wallet module
(`wallet/src/words.rs`); Story 16.22 extends them with "seen by the network", which is never worded as a confirmation.

⚠️ The consensus term `owed` is internal. The wallet shows the number; it does not call it "owed" to the user.
Per-spend language such as "Y" above is the **exact** `owed` integer.

## 8. Error and empty states (F7)

| ID | State | The wallet says | Guarantee stated |
|---|---|---|---|
| E1 | **No notes** (new or empty wallet) | *"You have no AGC yet. To receive some, share your address."* followed by the address; no balance is invented and the balance shows 0 | nothing is wrong |
| E2 | **Wrong passphrase** | as 3.3 | the store is intact |
| E3 | **Offline** | *"You are offline. Your keys and the balances you already have still work; sending needs a connection."* The balance view still renders from the local store, labelled with when it was last updated (duration plus date) | **proves nothing leaves the device**: keys, balance and the preview all work with no network |
| E4 | **Node unreachable** (online but the node does not answer) | *"The AGC node did not answer. Nothing was sent and nothing was spent."* with the node address tried and the option to try another; the wallet never falls back to a default operator's server it has not disclosed | the user's coins and keys are unaffected |
| E5 | **Payment rejected by the node** | *"Your node (HOST:PORT) refused this payment: {the node's reason, verbatim}. That is one node's word."* then how long the coin is held and that the same bytes can be offered to another node (6.9). The wallet shows the node's reason text, stripped of control characters and truncated if very long, and may add a plain-language gloss beneath it, never in place of it. If the node gave no reason, it says *"The node gave no reason."* | the bytes may still be mined; the coin is held until the wallet's own scan, or the user, lets it go |
| E10 | **Outcome unknown** (the connection dropped after submitting, no verdict) | *"The result of this payment is not known. It may have been accepted. Check your balance before sending again."* The wallet re-checks the chain for the note's spend before it allows a retry | do not claim "nothing was spent" |
| E6 | **Scan in progress** | as 3.4 | the balance may still change |
| E7 | **Roster not verified** | *"The city list does not match its published hash, so no city can be chosen."* The send flow does not proceed with a city it cannot verify | no unverified city is ever used |
| E8 | **Seed entry malformed** | as 3.4 | nothing created |
| E9 | **Insufficient funds** | as 6.3 | nothing spent |

Every error names what is **true about the user's funds** ("nothing was spent", "the coin is held"). None
suggests a server-side remedy. None speaks of a "support" or "account".

⚠️ **A rejection after submission may be a race, not a fault** (for example the note was spent by another copy of the
wallet, or the root has aged out). The wallet passes on the node's reason as that node's word, and the refusal frees nothing: the coin is held as section 6.9 says. The wallet does not send the user to `rescan`
here: a `rescan` from at or below the block the payment was built at ends its release by the window.

## 9. Claiming a payout (not specified here)

Claiming a city payout for work (the wallet signs and carries a CODE; `design.md` §6.1a) is Epic 5's flow. It is
out of scope for this story, but one UX constraint is recorded so it is not lost: **a wallet must present the sync
step as the step that secures the worker's money, never as a formality** (D-44 item 5c). Epic 5 specifies the rest.

### 9.1 Receiving a stage release: three wallet obligations (Story 9.13, D-141, D-203 option A, D-205) `[CANDIDATE]`

The chain cannot hide a release note (its opening is public, `circuits/payment/README.md` section 3.6); what it can offer is onward unlinkability, and that rests
on three things the wallet does:

- **W-1, a fresh key per award.** The payee bound at the first sync is a one-time `pk_C` derived from the seed and the award's code `C`
  (`sk_C = HMAC-SHA512("AGC/v1/wallet/<net>/award", seed || C)[0..31]`, `<net>` the wallet's network: D-902), **never the `pk` in the wallet's address**. `agc-wallet award-pk --c <64 hex>` derives it, records
  it in the store and prints it; the worker gives that value to the city (`agc_pay sync --payee-pk`). The same `C` again prints the same `pk`. The seed never leaves the wallet.
- **W-2, a sweep at age 0.** `agc-wallet sweep` spends ONE release note, alone, entirely to the wallet's own address as an ordinary encrypted output, with `owed` as the table
  gives (0 in the release epoch), the per-byte fee, and a city drawn **uniformly at random from the roster cities live now, by the operating system's CSPRNG**, never the default city and never one the node lists as removed (Story 22.8).
  An ordinary `send` never selects a release note. Run later than the release epoch it still works, and says the `owed` it will publish, which depends on the note's amount and its age and so narrows the amount (the age itself is not published).
- **W-3, never reuse a key.** `C` is inside the derivation, so two awards never share a key; the store refuses a code or key already recorded against another.

**Accepted residuals (not hidden).** (1) The sweep still publishes its epoch and a root height near the release (Jean P-5): what looks alike across a sweep and every other spend of a note received this epoch is two fields, `owed 0` and a city drawn at random from the cities live then (Story 22.8: a sweep's city and an age-0 payment's city are drawn the same way, so they are indistinguishable inside the age-0 class, the second half of finding L7); the epoch and the root are not alike, and still show roughly when the payment was made. (2) The first sync publishes `pk_C` and the release is public: anyone can tie `C`, the city and the amounts to `pk_C`; what the sweep breaks is the
link from `pk_C` to the address. (3) **Recovery (DW-390):** a wallet restored from its phrase learns an award only when given its `C` again (`award-pk --c`); the wallet has no
read route for sync items, and a new route is a wire message (D-136 section 2.3). Nothing is lost: `pk_C` is a function of the seed and `C`, and `C` is public. A wallet that has
already scanned past the release must scan again from the start after `award-pk`. (4) The sweep's change note is worth 0 and is sealed to a key nobody holds.
(5) `agc-wallet sweep --node HOST:PORT` takes the same route as `send` since Story 3.7 (scan, the wallet's own path, the outbox, the node asked first); without `--node` it prints the plan and stops.

📐 **Dated note, 2026-11-28 (Story 22.6, D-836) `[CANDIDATE]`:** *"onward unlinkability"* above, and residual (2)'s *"what the sweep breaks is the
link from `pk_C` to the address"*, say more than the sweep gives (finding L2; derived from the code, not measured). The
release's amount is public, and the sweep sends all of it, less `owed` and a constant fee, to the wallet's own address
with zero change. So the swept note's amount can be worked out, and when it is next spent at age 1 or more that spend's
`(owed, age)` points back to the release (📐 *Story 24.7a, 2026-12-09: the age is private since the cutover, so the pointer is `owed` alone, weaker and not gone*). An ordinary `send` prefers a note of age 1 or more (`wallet/src/send.rs`,
`select_inner`). **At best the sweep delays the link by one payment; it does not break it.** A release made too late in its epoch
cannot be swept at age 0 at all, and its sweep is then matched directly (finding L3). Story 22.13 measures this and the
room chooses what follows.

### Mining and Foundation payments (Story 22.12, D-836, D-913) `[CANDIDATE]`

A miner is paid to a different key for every block, and a Foundation payee to a different key for every payment, so that **your address no longer lists what you mined or received.**

- **Mining.** `agc-wallet coinbase-keys --from H --count N` prints `HEIGHT PK_HEX TAG_HEX` for the heights H to H+N-1 (N from 1 to 8,192; nothing is saved); `agc_miner --coinbase-keys FILE` pays
  each block the key of its own height and **refuses to mine** a height the file has no key for (it names that height and the last one the file covers). A miner who runs for a year needs
  525,600 lines: ask again from the next height, in pieces of up to 8,192. A restore from the phrase finds every block the wallet ever mined: the scan derives the key from the note's own `r`.
- **Receiving from the Foundation.** `agc-wallet foundation-pk` prints the next unused key and its index and records that it was handed out. **Give it to the Foundation's director for ONE
  payment; it is not your address.** A restore from the phrase has no counter: it starts at 0 and the scan looks 20 indices past the highest it knows, so a payee up to 20 past it is found, and
  one far beyond is not (the stored counter widens the window). The window moves in the order the payments sit on the chain: a payment to index 25 that lands BEFORE the
  payment to index 5 is missed by the first scan and found by a `rescan`, which starts from the counter the first one raised. A restored wallet should `scan` before it hands out a
  key: until then its counter is 0, and `foundation-pk` says so.
- **These notes are kept apart.** A note under a one-time key is never picked by an ordinary payment (`send`, its preview, or its two-input fallback); `list` says how many of its notes are paid to
  a one-time key; `sweep --node HOST:PORT` moves one to your own address, with the key its height or its index names. **One sweep is built against one root** (DW-2184): a second sweep waits for
  a newer block, because two notes swept against the same root would tie each other together, which hurts a miner most.
- **Accepted residual (D-913 Q3).** A payout is public with its amount, and the sweep delays the link to your next payment without breaking it. In the model, someone who knows the payout amount (a colluding social layer, or anyone doing arithmetic on the open chain, with no name needed) follows 31 to 53 % of payees into their next ordinary payment (epoch 1, releases spread; 100 to 10,000 payments an epoch) and is wrong 0.1 to 13 % of the time; merging or paying directly was measured and changes this by 1 to 10 points at best, so it is not built. Unmeasured: real behaviour, a better colluder, miner and Foundation amounts. **These figures model city-award payees, not miners or Foundation payees:** a coinbase amount is public and near-constant, and a miner receives many payouts (the several-releases case), so a miner is probably easier to follow than the figures say (reasoned, not measured; D-913).
- **What this does not do.** It does not conceal the amount, who relays your blocks first, or what the Monero data in a block's header carries (`docs/design.md` section 7). It is `[CANDIDATE]`: the derivation labels are not frozen before the wallet-ux sitting, and a change after it breaks a restore.

## 10. The diagnostic view

An **advanced or diagnostic** view, off by default and never the primary UI, may show: the epoch index of each note
and of now, the integer age, `k(age)` from the frozen table, the raw atomic-unit `owed`, the nullifier, and the
note commitments. This is the only place an epoch number may appear (D-52). It is read-only; it offers no action the
primary UI does not.

## 11. Not specified here, deliberately

- **Visual styling of any kind** (colour, type, layout, iconography, motion, widgets). Out of scope by this story's
  own boundary; Epic 3's presentation stays minimal and replaceable.
- **Command names and flags, seed word-list, key-derivation parameters, store format:** Story 3.1.
- **Note selection and the send mechanics:** Story 3.3. **Scanning:** Story 3.2.
- **Phone proving budget:** Story 3.6 (Q-C6).
- **Address format and display:** Story 3.2/3.3; the flows here call it "the address" only. ⭐ **An address names its network (Story 17.22, D-829 A7; wallet
  format, not consensus):** `base58(version ‖ pk ‖ pk_d ‖ checksum)`, 69 bytes, the checksum covering the version byte. The version byte is **0x01 MainNet** (unchanged: an
  address made before this story is a MainNet address; since D-902 such an address still parses, but no wallet of this build derives its keys, so it must not be paid), **0x02 TestNet**, **0x03 LocalNet**, defined once in `wallet/src/keys.rs` (`address_version`). Any other byte is
  *"unknown version"*. `agc-wallet address`, `create` and `restore` print the address and its network by name (each network's address is of its own keys, and `address` answers only for the file's network: D-902, 3.4); `send --to` refuses an address of another network before
  any note is selected, naming both networks. `Address` itself does not carry its network, so no note, circuit or payment byte moves.

## 12. Traceability

| Requirement | Where |
|---|---|
| FR16: the value actually owned; "you own X; this routes Y to city C" | 4.1, 4.2, 6.2 |
| FR17: a roster city, freely changeable | 5 |
| NFR4: every figure from `reference/phase1-math` | 0.1, 4.1, 6.2 |
| Balance, any age: `a − owed`, never the face value | 4.1, 4.2 |
| Balance shrinking: explained in-flow | 4.3 |
| Before sending: exact integers | 6.2 |
| Very old note: true value 0, with why | 4.4 |
| Choosing a city: public and permanent consequence | 5.2 |
| Small city: linkability surfaced | 5.2 step 3 |
| New wallet: seed shown once; no server path | 3.1, 3.2 |
| Wrong passphrase: refusal, store intact | 3.3, E2 |
| Offline: keys and balances still work | E3 |
| D-16: no zone-correction affordance | 5.2 step 5 |
| D-52: duration plus date, civic framing, city beside the amount | 0.7, 4.1-4.3, 7 |


> 📐 **RULED 2026-10-06 by D-57 (Jean, on the founder's standing delegation) — a recovered wallet REFUSES TO SPEND until a city is chosen. It does NOT fall back to a default.**
>
> A silent default is two findings, not one. It **misroutes demurrage to a city the holder never chose**, which breaks Mechanism 2's own premise (**D-49**: the holder chooses). And if the fallback is any *fixed* value, **every recovered wallet publishes the same city** under **K-2**'s per-spend `(city, owed, age)` publication (`(city, owed)` since Story 24.7a, 2026-12-09: the age is private and the city is still public, so the fingerprint stands) — a fingerprint reading *"freshly restored wallet"*, splitting the anonymity set for free.
>
> ⭐ **Refusing until chosen converts both into a one-time speed bump.** Ship that; do not ship a default.

---

## D-58 — the four choices this file settled on its own authority, now ruled

⭐ **The defect was never that four decisions were made** — a UX spec must settle a hundred small things and an
implementer settling them is the role. The defect was that they were unmarked.

### 1. One note per spend — `[DECIDED — D-57, escalated]` ⛔ NOT a UX choice
Jean escalated it and the code confirms it: `circuits/payment/src/main.nr` declares a **single `root`, a single
`nullifier`, one membership path** against **two outputs**. The circuit is structurally **1-in-2-out**, frozen in
the committed verification key. This file was **describing an arity, not deciding anything.** 🔴 Consequences:
**notes can only fragment, never merge**, so a wallet's note count grows and its largest note shrinks
monotonically — and a holder whose *total* suffices but whose largest note does not **cannot pay at all**; and
paying from *n* notes publishes ***n* K-2 tuples** for one logical payment, same city, correlated ages (📐 *Story 24.7a, 2026-12-09: since the cutover the ages are private; the n `(city, owed)` pairs and the city still correlate*),
⭐ **making one payment a self-labelling cluster.** K-2 was accepted as **one** tuple per spend, never *n*.
**DW-133, the founder's sitting, item six** (it changes the frozen vk, the gate count and D-33's 6,920 B).
⚠️ **Keep the distinct error message meanwhile** — it is honest about a real limit.

### 2. The default city on recovery — `[DECIDED — D-57]` a recovered wallet REFUSES TO SPEND
Never a default. A silent fallback **misroutes demurrage to a city the holder never chose** (breaking D-49, *the
holder chooses*), and any **fixed** fallback makes **every recovered wallet publish the same city** under K-2 —
⭐ a fingerprint reading *"freshly restored wallet"*, splitting the anonymity set for free.
*"Refusing until chosen converts both into a one-time speed bump."*

### 3. The seed-confirmation ritual — `[DECIDED — D-58, Heiko]`
✅ **Keep random positions** (a fixed set tests a subset the holder learns to optimise for, so they record three
words and discard twenty-one). ⛔ **But NEVER re-ask with fresh positions on failure.** Heiko's arithmetic: at
*k*=3 of 24 with a holder who recorded 12, one round passes with p≈0.11 and each failure is free — so
⭐ **unlimited resampling converges to a pass in about nine attempts.** On failure the wallet **re-displays the
seed and restarts the ritual**, then samples fresh positions. *"A failure must cost the holder something, and the
thing it should cost is looking at the seed again."* **Raise *k* above three.**
⛔ **The UI may NOT say "backup confirmed" — only "you answered correctly."** The ritual cannot prove a backup
exists (the holder can photograph the screen or hold six words for twenty seconds): ⭐ *"it is a speed bump, not
a guarantee, and a clearance without its assumption is a lie."*
✅ **"Nothing on disk until confirmed" stays, restated as the invariant that makes the inbound-funds risk
unreachable:** ⭐ **no public key may leave the wallet before its private key is durable** — no receive address
shown *or derived* until the seed is persisted, so a holder cannot have published a destination they cannot spend.

### 4. The small-city warning — `[DECIDED — D-58, Heiko]` ⛔ REMOVE IT
**Disclose the mechanism; never rank the cities.** Three reasons:
1. **It argues against the currency's purpose.** AGC values every place the same and qualification is a
   **threshold, never a ranking**; under D-45 a Z5 treasury never decays and accumulates without bound, so
   "small" does not even mean "cannot act". ⚠️ And it would fire for **45.0% of the roster**
   (Z5 = 12,780 of 28,414; Z1 167 · Z2 899 · Z3 5,349 · Z4 9,219 — verified against the frozen roster, D-808/D-809, landed with Story 1.24; it was 44.5% of D-806's 28,536 cities and 55.6% of the 34,100-city roster).
2. 🔴 **The privacy angle is self-defeating.** Under K-2 a city's anonymity set **is** the set of people routing
   to it, so a warning that nudges holders toward large cities **thins the very small sets it warns about.**
   ⭐ *"Compliance degrades privacy for everyone who does not comply — that is not a warning, it is a herding
   mechanism with a privacy label on it."*
3. ⛔ **Keying it to observed inflow would be WORSE.** `inflow(city)` is public consensus state, so keying wallet
   behaviour to it makes the holder's choice **a function of a public counter** — an observer reads the counters
   and knows which cities the wallet steered people away from. It turns an accounting quantity into a targeting
   input and closes a loop: **low inflow → warning → lower inflow.** ⭐ *"A monotone public counter driving a
   nudge that lowers that counter is a ratchet toward concentration."* The zone key is at least genesis-frozen
   and uniform; inflow is live and reflexive.
**Replace it with the K-2 disclosure holders actually need:** *"your demurrage goes to this city, and the city is
public on every spend you make."* True, non-directive, ranks nothing.
⚖️ **One fragment is the founder's:** whether a wallet may **editorialise about city size at all** is a purpose
question, and Heiko declines to rule on the purpose. Filed as DW-516 (filed as DW-136, a duplicate id; renumbered 2026-10-20).
