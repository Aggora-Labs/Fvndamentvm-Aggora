# bench/social_colluder: what the social layer reaches beyond its design (Story 22.28, D-836)

`[RESEARCH-GRADE]` `[CANDIDATE]`; nothing here clears I-9; **no privacy claim leaves this story** (22.29a/b write the sentences, and Ege reads the figures first).

## What it does not show (and every report header repeats it)

The profiles are assumptions written by the project. A real social layer may know more (its own logs, the network layer) or less. Real payees behave
differently. The colluder is a model with the joins written here; a better one may do more. Nothing here is a guarantee of privacy.

This is not an attack on aggora.org, and aggora.org's own security is out of scope (D-802). The "colluder" is a model of the social layer using
what the design gives it, and no more.

## The knowledge (`colluder.ALLOWED`; enforced by `validate_knowledge`)

From `docs/social-layer-contract.md` sections 1 and 2.

**Held by the scripted aggora.org:**

| datum | field | where the contract gives it | read by a join? |
|---|---|---|---|
| the person | `person` | it issues the code and releases the links to a worker (section 2, A5) | only to name the claim |
| the one-time key of the payout | `one_time_key` | the first sync names the payee, public, for a `C` the social layer issued (A4, A6; section 4.3 item 1) | no: the model has no keys; the list of releases stands for the lookup by this key |
| each release: the public note | `commitment` | public in blocks (section 4.3 item 1) | only to check it is a release of the chain |
| its amount | `amount` | public in blocks; fixed by the award it signed | yes (J1, J2, J3) |
| its time (epoch) | `epoch` | it released the link; public in blocks | yes |
| that it timed the release at the epoch's end | `at_epoch_end` | its own act: it chooses when to release a link (A5) | yes (J2 off; J3 in the next epoch only) |
| the award (code, city, total, expiry, `C`, schedule) and its hash chain | not carried | its own issued list; section 1 item 1 and A4; `docs/design.md` section 7, the social-layer row | no join needs it |

**Public, available to anyone:** the chain exactly as 22.1's statement lists it (not edited here), and the wallet's open source (a sweep is one
input, pays the floor fee, keeps the value, has no change).

**NOT held, never an input:** the spending key or any private key of the worker (section 1 item 4); the worker's later payments; which note any
spend spends; the swept note's commitment; whether or when the worker swept; any private note's amount (`A - fee` is a figure the colluder
computes and guesses at, not one it is given); the worker's chosen city; network data; website logs.

A record with any other field is refused (`ForbiddenField`), as is a release that is not a release note of the chain with that amount and epoch.
`colluder.py` imports only `ktable` and `statement` (and 22.1's observer is passed in); a test fails if it imports anything that holds the truth.
The field list is what the code enforces; it cannot stop someone writing a datum INTO an allowed field.

## The joins (`colluder.py`; 22.1's observer supplies the parsed spends and their exact amount intervals)

For a release of amount `A` in epoch `e`, with `F` the one-input fee floor (894 x 751 = 671,394 base units, a flag-0 payment; Story 24.7a):

- **J1:** the later spends that fit a note of `A` stamped `e` (spent as it is).
- **J2:** the later spends that fit a note of `A - F` stamped `e` (swept at age 0, which itself says nothing). Not tried for an epoch-end release.
- **J3:** a one-input, floor-fee spend found by J1 may be a sweep: look up `A - owed - F` stamped with its epoch. For an epoch-end release only the very next epoch.
- A spend J3 explains as a sweep is dropped from J1's candidates (it stays if another join also reaches it). **A claim is made only when exactly one candidate remains**,
  counted among spends of age 1 or more: a spend at age 0 shows no `owed`, so no amount can be read from it.
- 22.1's own joins (`follow_public`) are not part of J1 to J3. The report gives them separately, with the name attached; the union was not computed.

## The measure

**Payee:** the holder of a release note of epoch 1 or later. **Reached:** exactly one candidate AND it is the payee's ordinary spending, that is a
payment after the sweep, or (a payee who never swept) the payment of the release note or a later one. The sweep itself is not ordinary spending.
**False positive:** a claim that is not, split into `own sweep` and `other`; the rate is wrong claims over claims. A share is given of all payees and
of the payees who had any ordinary spend in the horizon, per epoch of the release.

**Controls, in every report:** an **oracle** (picks from the truth, so all right by construction: it checks the verdict, not the joins), **shuffled knowledge** (the releases permuted among the people: about
chance), **knows nothing** (any later spend: about chance), and **22.1's observer alone** (no side knowledge: it holds no person, so it reaches no
payee; the report also gives the release money its own joins follow without a name).

## The world (`harness.py`, the only reader of the truth)

22.20's `people` profile on 22.1's generator, 6 epochs, one block an epoch. Two release timings: `spread` (22.20 unchanged, 80 %
of releases swept at age 0) and `end` (no release can be swept at age 0; the same 80 % sweep it in the next epoch).

## The age channel is GONE (Story 24.7a, D-907)

The colluder was written for a wire that published each input's age, and it refused a chain without one. **The live wire has no age** (the circuit keeps it
private), so on a chain read from a node the age is not there. The joins are unchanged and now run on both readings: with no age, 22.1's observer
hypothesises every age from `owed` alone, a spend can fit a note of `A` stamped `e` under more than one age, and the joins leave more candidates, so fewer
claims are made (a test builds exactly such a decoy). `harness.PUBLISH_AGE` is `False` (the live reading, the default of `harness.measure` and of every new
cell, which records `age_published: false`); `measure(..., publish_age=True)` runs the COUNTERFACTUAL, the pre-24.7a wire. **Every committed figure in
`testnet/results/story-22-28/` was measured with the age published: it is a counterfactual and says nothing about the live wire until `run_colluder.py` is
re-run (about a minute), and `report_colluder.py` says which reading each report's cells used.** The fee floor moved with the sizes (751 B, not 778 B).

## Where it lives, and why here

A new directory rather than a module inside `bench/traffic_profiles/`: the boundary between what the colluder may read and the truth is then a
whole directory with one import list to test, and no file of 22.1, 22.20 or 22.24 changes. It imports their code (the observer, the profile, 22.24's
interval functions and table writer).

## Run it

```
cd bench/social_colluder
python3 -m unittest -v                                                  # the tests, story_22_28_ (python3 only)
python3 run_colluder.py --out <new directory> --workers 10              # about 1 minute; refuses to overwrite cells
python3 report_colluder.py --out <that directory>                       # REPORT.md from the cells
```

Committed results: `testnet/results/story-22-28/` (`README.md` first, then `REPORT.md`).

## Story 22.13: the three arms and Jean's condition, measured (D-836, D-906 item 3: THE MEASUREMENT ONLY)

`[RESEARCH-GRADE]` `[CANDIDATE]`; nothing here clears I-9; **no design is chosen, none is built, and no privacy claim leaves this story** (22.29a/b write the sentences, Ege reads the figures
first). **The arms are policies of a wallet nobody has built, so every figure of arm (a), (b) or (b) strict is MODELLED and labelled so.** The README, `REPORT.md` and
`FOR-THE-ROOM.md` of `testnet/results/story-22-13/` repeat the "what it does not show" paragraph at the top of this file, and add: the profiles, the activity levels, the partner threshold, the
equal stage amounts and the sweep share are assumptions written by this story; a worker with several releases, several wallets or an address other than the sweep's is not modelled; the colluder
is a model with the joins written here and a better one may do more.

### What it adds to 22.28 (22.28's files are not edited; they are imported)

| file | what it is |
|---|---|
| `standing.py` | the STANDING world: persons who keep notes, an order of events inside an epoch (every event has a time in [0, 1)), a two-input payment over one person's notes, common random numbers (one stream per decision) |
| `arms.py` | the four policies of the worker's wallet on a release note: `today` (c), `a`, `b`, `b_strict` |
| `attacks.py` | the five joins, pure functions of 22.1's observer and a release's public `(A, e)`: J-anon, J-range, J-picker, J-pair, J-one |
| `harness_arms.py` | the evaluator's side: the truth, the lineage of the money, the scoring, the controls, the regression hook (the only reader of the truth, with `harness.py`) |
| `run_arms.py`, `report_arms.py` | the multi-seed run (refuses to overwrite) and `REPORT.md` / `FOR-THE-ROOM.md` |
| `test_story_22_13.py` | the 21 tests, `story_22_13_` |

### The assumptions (every one a `[ESTIMATE]` written by this story; the room may change any)

| parameter | values | meaning |
|---|---|---|
| `activity` | 0.2, 2.0 | persons per payment an epoch: about 5 payments a person an epoch (D-36's 4 to 10 a month), or about one in two epochs. `P0 = max(20, round(volume * activity))` base persons; each release makes ONE new person (a worker) |
| `equal_share` | 0.0, 0.3 | the share of releases whose amount is one of `STAGE_AMOUNTS_AGC` = 10, 25, 50, 100, 250 AGC (0.3 is the room's "some") |
| `partner_min_share` | 0.25 (0.1 and 1.0 for activity 2.0, equal 0.0, arm (a)) | arm (a): the partner is worth at least this share of the release |
| sweep share | 0.8 | 22.20's: the share of workers whose wallet sweeps the release |

Readings written where the spec left a detail open: an age-0 note is eligible for a later ordinary event of its owner when it is a note its owner made or received (`received`, `change`) or an
unreserved release (a coinbase and a Foundation payment wait for the next epoch); its weight is `PeopleProfile.hazard` at age 1 for its own kind; a release a wallet sweeps is RESERVED (not an
ordinary input) until swept, as the wallet's own rule for an award note; an ordinary payment's amount is the event's own draw whatever the payer holds (only 22.20's clamp to what the chosen
inputs can pay depends on them); a direct payment (b) needs `v + FEE_ONE_INPUT < A` strictly (a positive change); the partner of (a) is a PRIVATE note (`received` or `change`) made this epoch
before the merge; epoch 0's releases are created but act as today's ordinary notes (no sweep, no stranding).

### The groups, the readings and the scoring

Three groups of payees per epoch of the release: all; those who could use arm (a) (a partner existed when the merge was due); those who could use arm (b) (the worker owed a real payment in the
release epoch that the release covers alone). A feasibility count is taken where the arm could act, not where it did. Two readings of reached: PERSON (22.28's: the spend is an ordinary payment of
the worker after the release; a direct payment of (b) is one, the worker's own sweep and merge are not) and MONEY (the spend consumes a note descended from the release through the worker's own
outputs). False positives are split into `own sweep or merge` and `other`. Intervals: 22.24's Wilson 95 % on pooled counts and the spread of the seeds. The last epoch is marked "no later
spends". There is no all-epochs share.

### The joins, besides 22.28's J1 to J3 with the name (unchanged)

- **J-anon** (DW-1758): the spends that can be a note of `A` or `A - F1` stamped `e`; no name, no timing; a claim only when one candidate remains.
- **J-range** (arm a): the spends whose interval reaches `A - F1 - F2`; reported as 0 / 1 / 2 to 10 / more than 10 candidates and, when one, right or wrong.
- **J-picker** (arm a): the payments of an epoch with two inputs and `owed` (0, 0); its recall of the merges is 100 % by construction; its precision and its set size are reported.
- **J-pair** (arm b): pairs of later spends of the stamp whose amounts can sum to `A - F1` or `A - F1_FIRST` (22.1's own `pairs`); exactly one pair is a claim.
- **J-one** (arm b, one spent output included): the spends that can be at most `A - F1`: a necessary condition only; the report gives the candidate count it leaves.

### Run it

```
cd bench/social_colluder
python3 -m unittest -k story_22_13_                                     # the tests (python3 only)
python3 run_arms.py --out <new directory> --workers 8                   # about two hours; refuses to overwrite cells
python3 report_arms.py --out <that directory>                           # REPORT.md and FOR-THE-ROOM.md from the cells
```

Committed results: `testnet/results/story-22-13/` (`README.md` first, then `FOR-THE-ROOM.md`, then `REPORT.md`).
