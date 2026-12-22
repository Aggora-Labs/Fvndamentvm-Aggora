# Story 22.28: what a scripted aggora.org reaches (2026-12-07, model mode)

`[RESEARCH-GRADE]` `[CANDIDATE]`; nothing here clears I-9; **no privacy claim leaves this story** (22.29a/b write the sentences, and Ege reads these figures first).

**What this does not show:** the profiles are assumptions written by the project; a real social layer may know more (its own logs, the network layer) or less; real
payees behave differently; the colluder is a model, and a better one may do more; nothing here is a guarantee of privacy. aggora.org's own security is out of scope (D-802).

The knowledge, the joins and the definitions: `bench/social_colluder/README.md`. Every table: `REPORT.md`. Raw counts: `cells/`. Run record: `run.log`.

## Releases of epoch 1 (the epoch with the most time to be spent)

| payments an epoch | release timing | payees | reached / all payees | reached / payees with an ordinary spend | false-positive rate | of the wrong claims: own sweep / other |
|---|---|---|---|---|---|---|
| 100 | spread | 2,502 | 42.5 % [40.6, 44.4] | 99.9 % [99.5, 100.0] | 0.2 % | 0 / 2 |
| 100 | epoch's end | 2,502 | 35.3 % [33.4, 37.2] | 100.0 % [99.6, 100.0] | 59.7 % | 1,305 / 1 |
| 1,000 | spread | 2,508 | 42.5 % [40.5, 44.4] | 98.4 % [97.5, 99.0] | 1.6 % | 0 / 17 |
| 1,000 | epoch's end | 2,508 | 38.5 % [36.6, 40.4] | 99.2 % [98.4, 99.6] | 56.2 % | 1,230 / 12 |
| 10,000 | spread | 2,664 | 38.7 % [36.9, 40.6] | 88.3 % [86.4, 90.1] | 13.1 % | 0 / 155 |
| 10,000 | epoch's end | 2,664 | 34.3 % [32.6, 36.2] | 92.0 % [90.1, 93.5] | 57.0 % | 1,166 / 49 |

Seeds: 834, 76 and 8 at 100, 1,000 and 10,000 an epoch. The intervals above are on pooled counts; one world can be far from them (reached / all payees per seed, spread, epoch 1: 0 to 100 % at 100 an epoch, 27.3 to 63.6 % at 1,000,
35.4 to 43.2 % at 10,000). Later release epochs are in `REPORT.md`; they fall as fewer payees have had time to spend. Epoch 5 has no later spends.

**These figures are the colluder's own joins, not 22.1's.** With 22.1's two joins alone and the name attached, release epoch 1 gives 7.1 % of all payees at 100 and 1,000 an epoch and 8.5 % at 10,000
(spread timing), and 6.8, 7.7 and 7.7 % under the epoch's-end timing (`REPORT.md`, "22.1's own joins, with the name attached"). How much of the difference each of J1 to J3 accounts for was not measured.

## What to read in them (statements about this model only)

1. **In this model, a payee who goes on to spend is nearly always reached:** 98 to 100 % at 100 and 1,000 payments an epoch, 88 to 95 % at 10,000 (spread timing, epochs 1 to 4).
   The share of ALL payees (about 14 to 43 % under the spread timing) is set mostly by how many spent at all within the horizon, which is an assumption of the profile.
2. **The age-0 sweep did not stop it.** A swept note is worth the public release less a constant fee, so the lookup needs no knowledge of the sweep.
   Under the spread timing swept payees are reached at least as often as unswept ones (epoch 1: 43.8 % against 36.8 % at 100).
3. **Timing releases at the epoch's end bought little reach.** Of the payees who spent, 92.0 against 88.3 % (epoch 1) and 94.0 against 89.9 % (epoch 2) at 10,000; at 100 and 1,000 the two
   are within about 2 points. The two timings are different worlds with different sets of payees who spent, so this is not a paired comparison. Of all payees the epoch-end figure is LOWER, because a sweep that
   waits a month leaves one epoch less to see a payment in. What it does change: the sweep is then visible to anyone (the observer alone follows about 2,000 of about 2,500 releases into it), and
   when nothing later is found the colluder names the sweep as if it were a payment, which is the high false-positive rate (right person, not ordinary spending). That rate follows from this colluder's rule; one that made no claim there was not run.
4. **The lookup needs no secret; the name is what aggora.org adds.** The arithmetic (`A - fee`) is open to anyone reading the chain (for an epoch-end release the colluder also uses its own
   knowledge that it timed it so; what that datum is worth was not measured); 22.1's observer does not try it (DW-1758). Without a person
   the observer reaches no payee by definition, and that zero is a definition, not a measurement.
5. **Controls hold:** the oracle is right every time; shuffled knowledge and a knows-nothing colluder score what chance predicts. At 100 an epoch chance is not small: a world has about 15 payees, so a person
   is handed their own release about 1 time in 15, and 86 of 587 shuffled claims of release epoch 1 were right (chance expects 70.9). The oracle is right by construction.

## Limits that bear on the figures

- **Every later spend in the model is at age 1 or more.** A real wallet may spend the swept note in the same epoch (age 0, `owed` 0), and then this lookup finds nothing. The wallet prefers older notes
  (`wallet/src/send.rs`, `select_note_excluding`), but how often a payee has no older note was not modelled. This favours the colluder.
- **Release amounts are nearly all distinct** (lognormal, to 0.01 AGC). Real awards with equal stage amounts would make candidates ambiguous. This favours the colluder; it was not measured.
- **The colluder's idea of a sweep is exactly the generator's** (one input, floor fee, no change; at the epoch's end, in the very next epoch). A worker who waits longer, merges the release with another
  note or pays more than the floor is not modelled. This favours the colluder, and bears on the timing comparison most.
- **Release timing is all or nothing:** every release of a world is spread, or every one is at the epoch's end. Timing only some targets was not run.
- **Each release is judged alone.** The same spend can be claimed for two payees, of whom at least one claim is wrong; such conflicts are neither rejected nor counted.
- **One release a payee.** An award with several stages gives several chances per person (not modelled; it would favour the colluder).
- The sweep goes to a fresh owner in the model; a real one goes to the wallet's own address. No join here reads an address.
- A two-input payment in the model takes the next two ranked notes whoever owns them (22.20's stated limit).
- 6 epochs, one block an epoch; the epoch-end timing is a switch ("no age-0 sweep, sweep next epoch"), not a simulation of blocks.
- Only the age-published statement was run (today's). The age-hidden one (17.26, 17.27: not built) was not run.
- "First ordinary payment" is all the colluder claims; it does not go on to follow the change chain.
- **A social layer that also runs the node a payee uses was not analysed.** `docs/design.md` section 7 (the privacy statement) says parties working together are not analysed there and names this story;
  this story covers the social layer with the chain alone, because its acceptance criteria give it nothing of a node.

## Before and after

| design | state |
|---|---|
| today's design | MEASURED IN THE MODEL |
| after 22.13 | NOT RUN: the fix is not built (22.13), and its design is not chosen (`epics.md`: the room picks among three options), so nothing is modelled |
| after 22.4 | NOT RUN: ruled no (D-837 item 3), retired, not built; as written it touched coinbase stamps only, not releases |
