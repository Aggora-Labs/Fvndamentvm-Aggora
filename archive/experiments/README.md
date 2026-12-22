# Experiments

Code and measurements for systems that AGC evaluated and does not use. Nothing here is built by CI, and some of it no longer builds: dependencies such as the old proof codec have been removed. Read the results; do not reuse the code.

| Directory | Question | Outcome |
|---|---|---|
| [`aleo-upkeep/`](aleo-upkeep/), [`aleo-upkeep-worst/`](aleo-upkeep-worst/) | What would monthly upkeep cost on Aleo? | Too much, which led to demurrage without upkeep transactions |
| [`aleo-l2-cost/`](aleo-l2-cost/) | What would AGC cost as a second layer on Aleo? | High proving cost, and an operator who sees every payment |
| [`aztec-cost/`](aztec-cost/) | What would AGC cost on Aztec? | Fees and capacity far outside the target |
| [`noir-cost/`](noir-cost/) | How does the same payment perform in Noir? | Far cheaper to prove, which supported building AGC's own chain |
| [`noir-proof-size/`](noir-proof-size/) | How small can that proof become? | 6,920 bytes a payment; PLONK on gnark later reached 778 |
| [`money-flow/`](money-flow/) | Do the money flows add up, end to end? | Early models in Leo and Noir, replaced by `reference/phase1-math/` |
