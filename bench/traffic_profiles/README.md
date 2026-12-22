# bench/traffic_profiles: traffic that looks like people (Story 22.20, D-836)

`[RESEARCH-GRADE]` `[CANDIDATE]`; nothing here clears I-9; **no privacy claim leaves this story** (22.29a/b write the sentences).

## Read this first: how weak these figures are

- **The live scored runs (`results_live/v100`, `v500`) are not a test of linkage between people.** 0 payments are pinned (there is nothing to join). Every sampled spend (100 of 100 in
  each run) has exactly one candidate and none is wrong (a random guess scores about 11 %): on this export a coinbase spend is identified in full. That comes from this chain's distinct
  coinbase amounts, one coinbase a wallet, and an export that omits filler coinbases. It says nothing about change, received notes or a public chain. The
  export omits the filler coinbases (the node's fixed output, never spent), which makes the candidate sets smaller than the chain's. The run does not record their number; by
  counting, the chain had 19 blocks with no exported coinbase in each run (169 blocks and 150 exported notes at 100; 769 and 750 at 500), which is the upper bound on the omission.
- **The people/100 "all epochs" figure (97 of 499 pinned, all wrong) is dominated by the last epoch**: in epoch 5, 97 of 99 payments are pinned and every one is wrong (at 100 an epoch
  only; none at 1,000 or 10,000). The cause is NOT established. It is consistent with the age-0 sweeps (an age-0 spend carries no amount and fits any pair, and nothing is spent after the
  last epoch), because the no-sweep control has no such epoch, but I did not isolate it. **Quote the per-epoch rows with their denominators, never the all-epochs share.**
- **One seed and a sample of 150 payments an epoch are weak statistics** (about +-4 points at 150; no confidence interval computed, no second seed run).
- **The hold-time hazard does not give the stated mixture exactly.** The volume is fixed (N payments an epoch), so the hazard only picks WHICH notes are chosen (weighted
  sampling without replacement among the notes of the epoch); the realised holding-time distribution depends on the pool and differs from the stated two-geometric mixture.
- **The live runs exercise NEITHER holding time NOR the miner style.** Every live note is a coinbase, whose hazard is one constant at every age, so the profile's weighted choice
  of payers is a uniform random draw: `--miner-style bulk` and `dribble` with one seed pick the same wallets. Amounts live are bounded by the 8,796 AGC coinbase note every wallet holds.
- **There are no standing wallets.** In the model (22.1's generator) every recipient and every public note is a new owner; only a change chain keeps one, so nobody is paid twice or pays
  the same people again. **A two-input payment takes the next two ranked notes whoever owns them**, which no wallet can do (as in `RandomProfile`).
- **Model coinbases are all exactly 8,796 AGC**, so they cannot be told apart by amount (the `people` rows follow 0 coinbase notes, `RandomProfile` 68 to 73 of them). A real chain's
  reward changes each block, so this likely makes the `people` figures look safer than they would be.
- **`generate_with_cities` patches 22.1's private `model._zipf_cumulative` for one call** (restored in a `finally`; a test checks it). That is a coupling to a private name of
  22.1's file, listed in the spec's Change Log; if 22.1 renames it the patch stops working and the profile falls back to Zipf over 64 (the city test fails).
- **NOT RUN / NOT BUILT:** 1,000 and 10,000 payments an epoch live (capacity: 52 payments a block and a 10-block epoch, about 520 at most; and the cost arithmetic for 10,000);
  the gRPC exporter from the node's public routes; change re-spend, Foundation payees and award sweeps live; a second live epoch (`agc_pay`'s chain reader, below).

## What it cannot show (and every report header repeats it)

**Real people choose differently. The profiles are assumptions written by the project, not observed behaviour. A private network of ten nodes on one
machine has no real latency and no real population.** An observer who also sees the network layer (22.22's spy peer) can do more. Nothing here is a
guarantee of privacy, and no figure here is a measurement of anyone's behaviour.

## Where it lives, and why here

A new sibling directory, `bench/traffic_profiles/`, rather than a subdirectory of `bench/linkage_observer/`: it is the smaller change (22.1's directory is
untouched: not one of its files was edited), and the profile code needs its own README, results and tests. It imports 22.1's `model`, `ktable`,
`linkage_observer` and `report` by path. The live driver is `testnet/scripts/agc_traffic.py` (it imports `agc_live.py`'s helpers, never forks them).
No file under `node/` or `wallet/` changed; no rule, constant, key or genesis byte.

## The profiles (`profiles.py`, `PeopleProfile`, a subclass of `model.Profile`)

The behaviour numbers are parameters with defaults (the constructor of `PeopleProfile` lists them all). In words:

| profile | assumption (default) |
|---|---|
| amounts | paid amount: half the time the largest of the 1-2-5 ladder (1, 2, 5, 10, 20, 50 ... AGC) not above a lognormal draw (median 5 AGC, sigma 1.2); otherwise that draw to 0.01 AGC; a draw the note cannot afford becomes 50-95 % of what is left. Coinbase notes are a flat 8,796 AGC; releases and Foundation payments lognormal (medians 40 and 25 AGC, a Foundation payment at least 1 AGC) |
| holding times | a received note is held a two-geometric mixture of epochs: 70 % with mean 1.5 epochs, 30 % with mean 8; the notes a payment spends are drawn without replacement with probability proportional to the hazard of their kind and age, so an epoch carries the stated payments, a few fewer when a chosen note cannot pay (people/100: 499 of 500), or more if sweeps alone exceed it |
| cities | each holder's city drawn once with probability `population_i / sum(population)` over the 28,414 roster cities (`Resources/city-zone-roster.csv`, READ ONLY). 22.1's city law (Zipf over 64) is replaced for one call by `generate_with_cities`, which patches and restores it |
| change | a payer's change note is re-spent at a constant hazard 0.5 an epoch (wallets re-spend change soon) |
| miners | a coinbase is spent after one epoch, in one of two variants: `bulk` (hazard 0.9, all at once) or `dribble` (hazard 0.08, a few at a time) |
| Foundation payees | one Foundation payment note an epoch, spent at hazard 0.5 |
| award workers who sweep | a release note is swept with probability 0.8: spent at age 0 in the epoch it is created, by a one-input payment to a fresh address, paying everything the floor and `owed` leave, so **the sweep's change is ZERO** and its second output is worth 0 (that note is never spent) |

Epoch 0 only creates notes (three times the volume, so hazards compete); payments start at epoch 1. Two-input payments 5 %.

## Model mode: the three volumes beside `RandomProfile` (`run_model.py`)

`python3 run_model.py --volumes 100,1000,10000 --epochs 6 --out results` (about 70 s; `--sweep-share 0` is the control, in `results_nosweep/`; `--miner-style dribble` is available, with NO committed result).
Seed 1, 6 epochs, payments sampled (up to 150 an epoch: a share is of the evaluated payments); each row carries its false-positive rate (22.1's rule).
`results/SUMMARY.md` is the whole table; the figure to quote is its per-epoch row with its denominator.

| payments an epoch | profile (age reading) | epoch-1 payments pinned | epoch-1 false-positive rate | all epochs pinned | all-epochs false-positive rate |
|---|---|---|---|---|---|
| 100 | `RandomProfile` | 59 of 93 (63.4 %) | 0.0 % | 119 of 478 | 5.9 % |
| 100 | people, 80 % sweeps (default) | 0 of 100 | n/a | 97 of 499 | 100.0 % |
| 100 | people, no sweeps | 3 of 100 (3.0 %) | 0.0 % | 11 of 500 | 18.2 % |
| 1,000 | `RandomProfile` | 82 of 150 (54.7 %) | 3.7 % | 160 of 750 | 11.9 % |
| 1,000 | people, 80 % sweeps | 0 of 150 | n/a | 0 of 750 | n/a |
| 1,000 | people, no sweeps | 2 of 150 (1.3 %) | 50.0 % | 28 of 750 | 75.0 % |
| 10,000 | `RandomProfile` | 54 of 150 (36.0 %) | 9.3 % | 118 of 750 | 25.4 % |
| 10,000 | people, 80 % sweeps | 0 of 150 | n/a | 0 of 750 | n/a |
| 10,000 | people, no sweeps | 4 of 150 (2.7 %) | 75.0 % | 16 of 750 | 68.8 % |

(`RandomProfile` rows equal 22.1's published table: the seed and generator are the same.) What the table says, and what it does not:

- **Under these profiles the output-pair join of 22.1 pins far fewer payments than under `RandomProfile`**: one to three payments in a hundred in an
  epoch (no sweeps) against 36 to 63 in a hundred. **Why was NOT isolated** (no one-parameter control was run). The two profiles differ in several
  assumptions at once: hazard-based spending, lognormal and round amounts, flat coinbases, the mix and number of public and seed notes, the city law.
- **The sweep rows (default 80 %): "0 pinned" is NOT "safe".** With sweeps, almost every payment of an epoch is "ambiguous", not "none": an age-0 spend
  carries no amount (`owed` is 0 at every amount, README of 22.1), so it is compatible with every pair, and the observer's join refuses to pin. The control
  run (`--sweep-share 0`) is what shows it: pins return. So the figure reads: a sweep makes the join ambiguous for the whole epoch in this observer; **it does
  not say an observer with a better join (22.13, 22.24) fails**. The 97 "pinned" at 100 payments an epoch in the last epoch are all wrong
  (cause not established, above).
- Releases followed past a sweep (L2): zero or one in these runs, the one a counted false positive; the sweep shape is stated, the L2 question is 22.13's.
- One seed, sampled payments (about +-4 points at 150), six epochs. The figures are not a claim about real people.

**Pinned pairs are not the whole of the linkage.** The same reports (age reading) also identify single spends and follow release notes; each cell is a count with its false-positive rate:

| payments an epoch | profile | spends with exactly one candidate, of 100 sampled | release notes followed to one spend |
|---|---|---|---|
| 100 | `RandomProfile` | 73 (1.4 %) | 3 (0.0 %) |
| 100 | people, 80 % sweeps | 12 (0.0 %) | 20 (0.0 %) |
| 100 | people, no sweeps | 26 (0.0 %) | 15 (0.0 %) |
| 1,000 | `RandomProfile` | 65 (1.5 %) | 5 (0.0 %) |
| 1,000 | people, 80 % sweeps | 15 (0.0 %) | 19 (5.3 %) |
| 1,000 | people, no sweeps | 21 (4.8 %) | 20 (5.0 %) |
| 10,000 | `RandomProfile` | 54 (3.7 %) | 2 (0.0 %) |
| 10,000 | people, 80 % sweeps | 4 (0.0 %) | 15 (26.7 %) |
| 10,000 | people, no sweeps | 13 (0.0 %) | 17 (29.4 %) |

## The live driver (`testnet/scripts/agc_traffic.py`)

`cost` is the arithmetic (`cost.py`), `measure` times one real payment, `run` drives the network. The driver writes the ground truth itself
(`truth.py`, `agc-linkage-truth-v1`): the note each build says it spent (`held`), recorded when the epoch's builds return and saved before submission; nothing is read from a wallet's
keys afterwards. (The committed live runs predate that save: they wrote `truth.json` at the end of the run.)

**Prover time, measured (2026-12-06, this machine, one payment through `agc_pay build`, key load included): 1.97 s wall.** In a run of 100 payments with
three builds at a time the wall was 174 to 178 s (1.8 s a payment: the machine is shared and the builds do not scale across three processes).

**Arithmetic before the runs** (`agc_traffic.py cost --prove-seconds 1.97 --parallel 1 --epochs 3 --budget-hours 4`): 100 an epoch x 3 epochs is 300 proofs, 0.16 h;
1,000 an epoch is 3,000 proofs, 1.64 h; **10,000 an epoch is 30,000 proofs, 16.4 h one at a time (5.5 h at an ideal three in parallel, which this machine does not reach): over any
few-hours budget, so 10,000 an epoch is the MODEL MODE's alone.** No proof is reused: 10,000 real proofs an epoch is simply not run.

**What the wallet tool allows (and so what the live run is).** `agc_pay build` chooses the note itself and spends only a wallet's matured coinbase or release
notes, and its chain reader (`read_chain`) fails once a block carries payments, because it "does not model the width penalty `P`, so its tree drifts from the chain's"
(`node/applications/agc_node/examples/agc_chain/mod.rs`, the comment above `read_spent`; the ledger entry that comment names, DW-1034, is RESOLVED for `agc_load` only, and no open entry names this limit for `agc_pay`; seen: after 100 payments in one epoch the next `build` failed with "block 512 ... different root than the block's note_root"). So:

- one funded coinbase per wallet, so the note a wallet spends is known when it builds (the truth is written from the build's `held` list);
- **one epoch of payments per network** (`--epochs 1`; a second epoch cannot be built after the first was mined: the driver refuses `--epochs 2` and says why);
  the network is torn down and brought up again between runs;
- live profiles: amounts, cities by population, and coinbase spends by wallets drawn at random. **Not live (model mode only):** miner style and holding times (no effect, above), change
  re-spend (`agc_pay` cannot spend a change note), Foundation payees and award workers' sweeps (they need the LocalNet signer build and awards, not driven
  here), two-input payments. Every payment goes to the mining node (node 0): relay is the `relay` leg's test, not this one.

### The exporter: built as a driver-side reader, NOT as a gRPC reader

The spec asked for an exporter from the node's public routes (`GetAgcBlockRange`, `GetAgcPublicNotes`, `GetAgcEncryptedOutputs`). **That gRPC reader is NOT
BUILT**: it needs a codec for the canonical block bytes that this pure-Python tool does not carry, and the stop rule forbids adding a route. What was built is
`export_chain` in the driver, from public data only: each payment's wire bytes parsed by `model.parse_payment_wire`, its included height from the node's `status`,
each block's header `note_root` read from node 0's kept block file (bytes 50 to 82), and the coinbase notes of the funded wallets (the spent ones from the build's `held`
list, the unspent ones through the wallet's own scan, which reads `GetAgcPublicNotes`). **Filler coinbases (the node's fixed output, never spent) are omitted**, so the
observer's candidate sets are a little smaller than the chain's. In the runs, every payment's named root was found among the blocks' `note_root`s (100 of 100).

### The scored live runs (22.1's `observe`, truth from the driver)

Results: `results_live/v100/` and `results_live/v500/` (`observe.txt`, `observe.json`, `truth.json`, `chain.json`, `run.json`). One epoch each, the miner style `bulk`.

| payments in the epoch | real proofs | build wall | spends sampled | spends with exactly one candidate | public (coinbase) notes followed to one spend | false-positive rate | oracle / wrong controls |
|---|---|---|---|---|---|---|---|
| 100 (`results_live/v100`) | 100 | 174 s | 100 | 100 | 69 | 0.0 % | 100 % / 0 % |
| 500 (`results_live/v500`) | 500 | 998 s | 100 | 100 | 73 | 0.0 % | 100 % / 0 % |
| 1,000 | **NOT RUN to completion** (see below) | | | | | | |

Both runs: 10 nodes, every payment a real 778 B PLONK proof accepted by node 0 and mined in the one epoch (all included), the truth written at build, 150 and 750
public notes exported (every funded wallet's coinbase, none missing from the scan). The false-positive rate is over the matches the observer made (69 and 73): 0 wrong.

**1,000 an epoch does not fit LocalNet on this build.** The first attempt (1,000 proofs, built in about 30 minutes) ended with a payment "unknown" after the epoch's ten blocks:
**every block that carried payments was 40,976 B, 52 payments, and an epoch is 10 blocks (`BLOCKS_PER_EPOCH`), so one epoch carries at most about 520 payments.** The driver now
refuses a volume above `52 x 10` before it spends the proofs (`--ignore-capacity` overrides). 500 an epoch is the largest live run; 1,000 and 10,000 an epoch are the model mode's alone
(10,000 also by the cost arithmetic above). The failed attempt's result was discarded (no truth or chain was written).


**What the live runs do and do not say.** The recipients' outputs are never spent (the wallet tool cannot spend a received note), so **no output pair can be pinned live
and no change chain exists** (the output-pair join, the change chains and the L2 follow have nothing to join): the live runs score only what a coinbase spend gives away,
and they check the pipeline end to end (the real 778 B payments, the export, the scorer). **The oracle (100 %) and wrong-set (0 %) controls check the scorer, not the truth**:
both are built from the truth file itself. What does support the truth is that the observer, from public data, matched 69 and 73 coinbase notes and none disagreed with it. **That a
coinbase spend is followed to its coinbase note comes from the coinbase amounts being distinct** (the reward falls a little each block, and `owed` with the age fixes the amount
to an exact interval): a property of this private chain's emission, stated as measured on it, not a claim about a public chain or about people.

## Linkage at three volumes and at launch (Story 22.24)

**What it does not show:** the profiles are assumptions written by the project, real people choose differently; the observer sees only the chain,
not the network layer (22.25, 22.22's spy peer); nothing here is a guarantee of privacy, and no privacy claim leaves the story (Ege reads the
figures before any sentence quotes one).

`run_volumes.py` runs 22.1's observer and scorer (unchanged) on `RandomProfile`, `people` and `people` without sweeps, at 100, 1,000 and 10,000 payments
an epoch and at the launch volumes 1, 5, 10, 25, with and without the age, over seeds 1..N (five at 1,000 and 10,000, thirty at 100, more below).
`report_volumes.py` writes the tables, per epoch of creation with Wilson 95 % intervals, never an all-epochs share, the last epoch marked
`no later spends`. Figures and what to read in them: `testnet/results/story-22-24/`.

```
cd bench/traffic_profiles
python3 -m unittest -v -k story_22_20_ -k story_22_24_
python3 run_volumes.py --out <new directory> --part all --workers 8    # about 1 hour with 8 workers; run.log grows as it goes. It refuses to overwrite cells,
                                                                       # so the committed testnet/results/story-22-24 is not a valid --out for a re-run
python3 report_volumes.py --out <that directory>                       # REPORT.md from the cells
```

## Run it

```
# from the repository root
(cd bench/traffic_profiles && python3 -m unittest -v -k story_22_20_)   # the tests (python3 only)
(cd bench/traffic_profiles && python3 run_model.py --volumes 100,1000,10000 --epochs 6 --out results)
(cd bench/traffic_profiles && python3 run_model.py --volumes 100,1000,10000 --sweep-share 0 --out results_nosweep)    # the control
python3 testnet/scripts/agc_traffic.py cost --prove-seconds 1.97 --parallel 1 --epochs 3 --budget-hours 4
# live (a fresh network each run; testnet/scripts/down.sh after):
testnet/scripts/up.sh --nodes 10 --monero regtest
python3 testnet/scripts/agc_traffic.py measure
python3 testnet/scripts/agc_traffic.py run --volume 100 --epochs 1 --out bench/traffic_profiles/results_live/<new-directory>   # refused if it holds a run
```

## Not built / not run (honest list)

- The gRPC exporter from the node's public routes (above). The scored live runs read the driver's records and the kept block headers instead.
- 1,000 and 10,000 payments an epoch live: 1,000 does not fit LocalNet's blocks (about 520 an epoch); 10,000 is over the budget by the arithmetic (16.4 h at one proof at a time). The model mode carries both.
- A second epoch of payments live, change re-spend, Foundation payees and award sweeps live: the wallet tool cannot (its chain reader and its note selection, above); model mode only.
- `--miner-style dribble`: no committed model result, and no effect live. Both readings (with and without the age) live: the live chain carries the age.
