# Story 22.20 model-mode runs

STORY 22.20: real people choose differently; these profiles are assumptions written by the project, not observed behaviour; a private network of ten nodes on one machine has no real latency or population.

WEAK STATISTICS, read README.md first: one seed, a 150-payment sample; the live scored runs (v100, v500) have almost no scoring power (every spend has one candidate, 0 pinned: they prove the pipeline and truth round trip only, and filler coinbases are omitted from their export); the people/100 all-epochs figure is dominated by the last epoch (97 of 99 pinned, all wrong; cause not established), so quote per-epoch rows with denominators; the hold-time hazard picks which notes are chosen under a fixed volume, so the realised distribution is not exactly the stated mixture; 1,000 and 10,000 live, the gRPC exporter and live change/Foundation/sweep behaviour are NOT RUN / NOT BUILT (52 payments a block, 10-block epoch, DW-1034).

Seed 1, 6 epochs, miner style bulk; payments sampled (150 a epoch); a figure without its false-positive rate is refused by the report.

| payments an epoch | profile | reading | epoch-1 pinned | epoch-1 fp rate | all epochs pinned | all-epochs fp rate | change chain | releases past sweep |
|---|---|---|---|---|---|---|---|---|
| 100 | random | age | 59 of 93 (63.4 %) | 0.0 % | 119 of 478 | 5.9 % | 111 edges, fp 0.0 % | 0 matched, fp n/a |
| 100 | random | noage | 59 of 93 (63.4 %) | 0.0 % | 119 of 478 | 5.9 % | 111 edges, fp 0.0 % | 0 matched, fp n/a |
| 100 | people | age | 0 of 100 (0.0 %) | n/a | 97 of 499 | 100.0 % | 0 edges, fp n/a | 0 matched, fp n/a |
| 100 | people | noage | 0 of 100 (0.0 %) | n/a | 97 of 499 | 100.0 % | 0 edges, fp n/a | 0 matched, fp n/a |
| 1000 | random | age | 82 of 150 (54.7 %) | 3.7 % | 160 of 750 | 11.9 % | 147 edges, fp 0.0 % | 0 matched, fp n/a |
| 1000 | random | noage | 79 of 150 (52.7 %) | 3.8 % | 165 of 750 | 16.4 % | 144 edges, fp 0.7 % | 0 matched, fp n/a |
| 1000 | people | age | 0 of 150 (0.0 %) | n/a | 0 of 750 | n/a | 0 edges, fp n/a | 0 matched, fp n/a |
| 1000 | people | noage | 0 of 150 (0.0 %) | n/a | 0 of 750 | n/a | 0 edges, fp n/a | 0 matched, fp n/a |
| 10000 | random | age | 54 of 150 (36.0 %) | 9.3 % | 118 of 750 | 25.4 % | 93 edges, fp 3.2 % | 1 matched, fp 100.0 % |
| 10000 | random | noage | 44 of 150 (29.3 %) | 9.1 % | 112 of 750 | 43.8 % | 65 edges, fp 6.2 % | 1 matched, fp 100.0 % |
| 10000 | people | age | 0 of 150 (0.0 %) | n/a | 0 of 750 | n/a | 0 edges, fp n/a | 0 matched, fp n/a |
| 10000 | people | noage | 0 of 150 (0.0 %) | n/a | 0 of 750 | n/a | 0 edges, fp n/a | 1 matched, fp 100.0 % |
