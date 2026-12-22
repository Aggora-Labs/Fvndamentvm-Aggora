# bench/linkage_observer: what a payment gives away, measured from public blocks alone (Story 22.1, D-836)

`[RESEARCH-GRADE]` `[CANDIDATE]`; nothing here clears I-9; **no privacy claim leaves this story** (Stories 22.29a/b write the sentences).

## What it does not show (and every report header repeats it)

Real people choose differently; the model's profiles are assumptions (22.20 will supply behaviour profiles); an observer who also sees
the network layer (22.22's spy peer) can do more; nothing here is a guarantee of privacy.

## The observer's STATEMENT (`statement.py`; enforced by `validate_chain`)

**Used** (from `docs/design.md` section 0 "Accounting", the K-2 row and the wire, D-234, and the node's public routes): per block, its height, epoch and
header `note_root`; per payment, its id, the root it names, its epoch, its fee, its two output commitments (opaque, wire order: slot 0, slot 1; **neither slot has a role**, so the observer is never told which is the change; the real wallet draws the change's slot at random for each payment since Story 22.3, which is what the model's `shuffle_slots` mirrors, and only the truth's `changes` records it), and per
input (one or two) the nullifier, the city, `owed` and the age (**ABSENT on the live wire since Story 24.7a**: the circuit keeps it private. The reading with the age
is a COUNTERFACTUAL of the pre-24.7a wire, kept so both readings can be compared on one generated world; the reading without it is the real one); per public note
(coinbase, Foundation, release) the kind, commitment, amount and stamp.
**Never used:** a private note's amount, which note a spend spends, an input's amount, a key, an address, a plaintext, the wallets' records. A record
carrying any other field is refused (`ForbiddenField`); the observer module never imports the scorer, the model or the truth (a test greps it).

## The joins (`observer.py`), each from those fields

1. `owed` and the age give the spent note's amount in an **exact interval** (the frozen k table; `owed` is the minimum integer) and its creation epoch.
2. A payment's outputs total (amount in, less `owed`, less the fee) is known to that interval, so its two outputs are the **pair of later spends created
   in its epoch** whose amounts sum to it. A payment is **pinned** when exactly one such pair exists. Equal-valued notes are separate candidates.
3. Age 0 spends carry no amount (`owed` is 0 at every amount): "unknown amounts", compatible with everything. Without the age, every age is hypothesised;
   `owed == 0` still reveals age 0.
4. Per spend, two candidate sets of notes: **paired** (the payments whose other output is also a later spend that fits: the audit's reading, it misses the
   truth when the other output is unspent) and **sound** (every payment of the stamp epoch whose total can hold the amount; always holds the truth).
5. A public note's amount is exact: followed into the spend of that stamp whose interval holds it (direct); a release **past a sweep (L2)**: exactly one
   pair of later spends sums to its amount less a fee floor.
6. A change chain: from a pinned payment, the spend of its pair in the payer's own city (exactly one of the two), then on from that payment.
7. Histograms of cities and of root ages (blocks since a header with that `note_root`).

## Three inputs

| Input | State |
|---|---|
| **Model mode** (generated payments, no network) | `python3 linkage_observer.py model --payments 1000 --epochs 6 --reading both --out results` (`--reading age\|noage\|both`, `--sweep`, `--two-input`). The same world gives both readings. |
| **A recorded export** | `python3 linkage_observer.py observe --chain chain.json [--truth truth.json] --out results`. The chain format `agc-linkage-chain-v1` is documented in `statement.py` (blocks with `public_notes` and `payments`). `model.parse_payment_wire` reads a payment of any of the four lengths (751 or 1,551 B one input, 793 or 1,593 B two inputs; the flag byte must agree with the length; Story 24.7a) into it, with no age. |
| **A node's public routes / block files** | **NOT BUILT.** The routes exist (`GetAgcBlockRange`, `GetAgcPublicNotes`, `GetAgcEncryptedOutputs`: blocks, public-note openings, nullifiers) but no exporter turns them into `agc-linkage-chain-v1` yet (decoding the canonical block bytes and speaking gRPC needs a codec this pure-Python tool does not carry; it adds no route). Follow-up: an exporter beside the node's tools, then one scored run on a recorded private-network chain (`testnet/results`: none holds blocks with the wallets' records). **NOT RUN, and why: no exporter and no truth export.** |

## Ground truth and scoring (`scorer.py`, the only reader of the truth)

`agc-linkage-truth-v1`: `{"format": "agc-linkage-truth-v1", "spends": [{"payment": <payment id>, "input": 0|1, "commitment": <hex of the note really spent>}], "changes": [{"payment": <payment id>, "commitment": <hex of that payment's own change output>}]}`. `changes` is optional (Story 24.7a: the wire does not say which output slot is the change, so the model's world puts it in a random slot and only the truth records it); without it the change-chain figure is NOT MEASURED.
Model mode writes it from the world. For the private network the **driver export of the wallets' records is NOT BUILT**; a wallet's local store records
which note it spent (`wallet/`), so an exporter is a small tool beside it; this story defines the format.
Each match is scored right or wrong: **precision, the false-positive count and rate, and what a random guess scores** (analytic and empirical). Controls
(in every model report and in the tests): an **oracle scores 100 %**, a **deliberately wrong set scores 0 %**, a **random observer scores about chance**.
A note never spent that is matched to a spend is a false positive. **A figure without its false-positive rate is refused** (`report.fig`); without
ground truth the figure says `NOT MEASURED`.

## Model mode, made exact (`model.py`, `toy.py`)

The audit's an internal security record (not published) with: the frozen k table from `reference/phase1-math/k_table.bin`
(**sha256 checked against its `.sha256` before use, a mismatch is refused**), base units of 1e-9 AGC, the fee floor 894 x 751 B = 671,394 (793 B for two
inputs; 1,551 B and 1,593 B when the payment carries the handshake trailer, flag 1; Story 24.7a, D-907), `owed` the minimum integer, every payment value-conserving to the unit. **The behaviour interface is `model.Profile`** (`public_notes`, `plan`,
`pay_amount`): Story 22.20 plugs in by subclassing it. `RandomProfile`'s assumptions: public notes log-uniform in 10^(-1..4) AGC; a payment spends a
uniform unspent note (age >= 1; `--sweep` the share of age-0 sweeps), two inputs 5 % of the time, pays a uniform 5-95 % rounded to 0.01 AGC, cities
Zipf(1) over 64, root ages 1-3 blocks; **one block per epoch** in the model.

`toy`: the audit's toy table at its own settings (a one-epoch cohort, every output spent at age 1, fraction `f` revealed): the sketch **ported to pure Python**
(no numpy; a different generator, so sampling noise differs from the audit's figures) beside the exact model. Corrections the exact model makes: the k table
(not `ceil(A x 0.005)`, exact intervals not +-600), the real fee floor, per-spend candidates (the sketch counted distinct values, so it pins more), truth-scored
pins (a pin whose partner was never spent is a false positive), and the other spends and public notes of the epoch. 100,000 payments an epoch is not run
(pure Python); the sketch's own row for 100,000 stays the audit's.

## Run it

```
cd bench/linkage_observer
python3 -m unittest -v -k story_22_1_                # the tests; python3 only, no numpy, nothing pinned in the toolchain files
python3 linkage_observer.py model --payments 100   --epochs 6 --out results
python3 linkage_observer.py model --payments 1000  --epochs 6 --out results
python3 linkage_observer.py model --payments 10000 --epochs 6 --out results    # about 30 s
python3 linkage_observer.py toy --out results | tee results/toy_comparison.txt
```
Outputs: `results/model_<N>_<age|noage>.json` (every figure with its inputs) and `.txt` (the short report).

## Results (2026-12-06, seed 1, 6 epochs, **model assumptions, not behaviour**)

Pinned = exactly one pair of later spends fits a payment's outputs. Epoch 1 is the epoch whose outputs have had the most time to be spent; later epochs
fall because their outputs are not yet spent (an unspent partner makes a pin wrong or impossible). Payments are **sampled**: all of them at 100 an epoch, 150
a epoch at 1,000 and 10,000 (a share is of the evaluated payments, about +-4 points).

| payments an epoch | reading | epoch-1 payments pinned | epoch-1 false-positive rate | all epochs pinned | all epochs false-positive rate |
|---|---|---|---|---|---|
| 100 | age | 59 of 93 (63.4 %) | 0.0 % | 119 of 478 | 5.9 % |
| 100 | no age | 59 of 93 (63.4 %) | 0.0 % | 119 of 478 | 5.9 % |
| 1,000 | age | 82 of 150 (54.7 %) | 3.7 % | 160 of 750 | 11.9 % |
| 1,000 | no age | 79 of 150 (52.7 %) | 3.8 % | 165 of 750 | 16.4 % |
| 10,000 | age | 54 of 150 (36.0 %) | 9.3 % | 118 of 750 | 25.4 % |
| 10,000 | no age | 44 of 150 (29.3 %) | 9.1 % | 112 of 750 | 43.8 % |

What the runs say, and what they do not: **under these model assumptions, one seed and the sampling error above, removing the age lowered the share pinned only modestly**
(the `owed` still fixes the amount for each hypothesised age, and a wrong age rarely fits a pair); the larger difference was the false-positive rate at 10,000 an epoch.
This is not a measured effect of removing the age on a real chain. **The hypothesis cap can bias the no-age share low:** a payment with more than `HYP_CAP` (400) amount
hypotheses is left unconstrained and never pinned. The count of evaluated payments so capped is in every report (JSON header `evaluated_payments_unconstrained_by_hyp_cap`
and the text report); in these runs the cap is not reached at 6 epochs, but a run with many epochs can reach it, so read that count before quoting a no-age share.
Change-chain edges, public-note follows and the per-spend sets are in each report. A release followed past a sweep needs age-0 sweeps
(`--sweep`); the default run has none, so its single L2 match at 10,000 an epoch is a counted false positive. Per-epoch rows are the figure to quote with
its denominator; none of it is a claim about real people.

The toy comparison (sketch ported, beside the exact model, the table above in `results/toy_comparison.txt`): at 100 payments an epoch and every output spent the
sketch pins 100 % and the exact model 83 % (equal-valued notes are separate candidates here); at 10,000 the sketch 53.5 % and the exact model 42.5 %; with half
the outputs unspent the exact model's pins are wrong 14 % (100, 1,000) to 30 % (10,000) of the time.

## Not run / not built (honest list)

- A node's public routes and block files as an input (no exporter). A scored run on a recorded private-network chain: NOT RUN, no exporter and no wallet-truth export.
- The toy table at 100,000 payments an epoch (pure Python). Real behaviour profiles (Story 22.20). Both readings at more than 6 epochs.
