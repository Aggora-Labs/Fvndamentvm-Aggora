# Roadmap

The order follows one rule: **settle everything that changes the frozen format, freeze it, then open the public testnet and go to auditors.** There are no dates, because the gates are conditions rather than deadlines.

| Stage | State | Exit condition |
|---|---|---|
| **1. Private network** | Done | All four mechanisms run together on ten nodes from a clean genesis ([`docs/operations/mvp-acceptance.md`](docs/operations/mvp-acceptance.md)) |
| **2. Specification freeze** | **In progress** | Every open question that affects the format is closed; an independent reader has examined the consensus changes; the authority keys exist |
| **3. Public testnet** | Not started | Independent operators run nodes for months under real load and open attack |
| **4. External audits** | Not started, **not funded** | Independent cryptographers review the circuits and verifier, and a second firm reviews the consensus code. Findings are fixed and re-checked |
| **5. Genesis** | Not started | A reproducible build, reproduced by people outside the project |

## What is left in stage 2

- Make every consensus rule an input to the genesis identity.
- Finish the ten-node measurement of the difficulty rule.
- Create the hybrid post-quantum halves of the authority keys, and the city signing keys. Mainnet and testnet carry placeholders today.
- Have someone outside the project read the consensus changes made since the internal reviews.

## Where help matters most

1. **Cryptographers:** the two payment circuits and the Rust verifier ([`circuits/plonk/`](circuits/plonk/README.md), [`plonk-verifier/`](plonk-verifier/README.md)).
2. **Rust engineers who know Tari or Monero:** the inherited network code, sync and merge-mining.
3. **People with modest hardware:** measurements on phones, single-board computers and slow links.
4. **Anyone who can help fund or arrange an audit.**

Ideas for later are in [`archive/ideas/future-ideas.md`](archive/ideas/future-ideas.md).
