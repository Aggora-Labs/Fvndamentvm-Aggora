# Story 22.20 model-mode runs

STORY 22.20: real people choose differently; these profiles are assumptions written by the project, not observed behaviour; a private network of ten nodes on one machine has no real latency or population.

WEAK STATISTICS, read ../README.md first (added after review; this table was not regenerated).

Seed 1, 6 epochs, miner style bulk, sweep share 0.0; payments sampled (150 a epoch); a figure without its false-positive rate is refused by the report.

| payments an epoch | profile | reading | epoch-1 pinned | epoch-1 fp rate | all epochs pinned | all-epochs fp rate | change chain | releases past sweep |
|---|---|---|---|---|---|---|---|---|
| 100 | random | age | 59 of 93 (63.4 %) | 0.0 % | 119 of 478 | 5.9 % | 111 edges, fp 0.0 % | 0 matched, fp n/a |
| 100 | random | noage | 59 of 93 (63.4 %) | 0.0 % | 119 of 478 | 5.9 % | 111 edges, fp 0.0 % | 0 matched, fp n/a |
| 100 | people | age | 3 of 100 (3.0 %) | 0.0 % | 11 of 500 | 18.2 % | 10 edges, fp 0.0 % | 0 matched, fp n/a |
| 100 | people | noage | 3 of 100 (3.0 %) | 0.0 % | 11 of 500 | 18.2 % | 10 edges, fp 0.0 % | 0 matched, fp n/a |
| 1000 | random | age | 82 of 150 (54.7 %) | 3.7 % | 160 of 750 | 11.9 % | 147 edges, fp 0.0 % | 0 matched, fp n/a |
| 1000 | random | noage | 79 of 150 (52.7 %) | 3.8 % | 165 of 750 | 16.4 % | 144 edges, fp 0.7 % | 0 matched, fp n/a |
| 1000 | people | age | 2 of 150 (1.3 %) | 50.0 % | 28 of 750 | 75.0 % | 15 edges, fp 0.0 % | 1 matched, fp 100.0 % |
| 1000 | people | noage | 2 of 150 (1.3 %) | 50.0 % | 29 of 750 | 75.9 % | 15 edges, fp 0.0 % | 1 matched, fp 100.0 % |
| 10000 | random | age | 54 of 150 (36.0 %) | 9.3 % | 118 of 750 | 25.4 % | 93 edges, fp 3.2 % | 1 matched, fp 100.0 % |
| 10000 | random | noage | 44 of 150 (29.3 %) | 9.1 % | 112 of 750 | 43.8 % | 65 edges, fp 6.2 % | 1 matched, fp 100.0 % |
| 10000 | people | age | 4 of 150 (2.7 %) | 75.0 % | 16 of 750 | 68.8 % | 9 edges, fp 0.0 % | 1 matched, fp 100.0 % |
| 10000 | people | noage | 4 of 150 (2.7 %) | 75.0 % | 29 of 750 | 86.2 % | 7 edges, fp 0.0 % | 1 matched, fp 100.0 % |
