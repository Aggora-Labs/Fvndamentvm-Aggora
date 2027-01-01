# Documentation

**New here?** Read [architecture](architecture.md), then [getting started](getting-started.md), then the [glossary](glossary.md) when a term or an id is unfamiliar.

Everything here describes research-grade work, labelled `[CANDIDATE]`. Nothing has been externally audited (invariant I-9).

## Which document wins

When two documents disagree, the one higher in this list is right:

1. [`mechanisms.md`](mechanisms.md): the normative specification of the four mechanisms. Its §2 is the only place their constants are defined.
2. [`design.md`](design.md): the authority for everything else. §10 holds the invariants.
3. The topic documents below.
4. [`decisions/`](decisions/README.md) and [`../archive/`](../archive/README.md): dated records. They explain why, not what is true today.

These documents grew with the project and contain dated notes. The text marked as current is the rule; struck-out text and "history" notes are kept so that older references still make sense.

## Specification

| Document | Covers |
|---|---|
| [`mechanisms.md`](mechanisms.md) | City deposits, demurrage, city payouts and the Foundation |
| [`design.md`](design.md) | Chain, transaction, what is public, security, throughput |
| [`economy.md`](economy.md) | The monetary system on one page: block reward, city funding, total supply |
| [`fees.md`](fees.md) | Fee price and block width |
| [`note-encryption.md`](note-encryption.md) | How a payment reaches its recipient (an input to the genesis manifest) |
| [`authority-keys.md`](authority-keys.md) | The Foundation, founder checkpoint and city keys: powers, custody, compromise |
| [`social-layer-contract.md`](social-layer-contract.md) | What the chain assumes of the social layer |
| [`consensus-register.md`](consensus-register.md) | The register of consensus rules and their tests |
| [`AggoraCoin-whitepaper.pdf`](AggoraCoin-whitepaper.pdf) | The white paper: the design, its reasons, measurements, limits and sources |

## Security

[`security/`](security/README.md) holds the threat models, cryptographic assumptions and response playbooks. To report a problem, see [`../SECURITY.md`](../SECURITY.md).

## Running AGC

| Document | Covers |
|---|---|
| [`operations/testnet-key-sittings.md`](operations/testnet-key-sittings.md) | The founder's four sittings that make the testnet keys, step by step |
| [`operations/agc-sign-build.md`](operations/agc-sign-build.md) | Building the signing tool so that two machines can compare it |
| [`operations/private-testnet.md`](operations/private-testnet.md) | The ten-node private network, with measured results |
| [`operations/long-rehearsal.md`](operations/long-rehearsal.md) | The 48-hour run before a public test network, and its limits |
| [`operations/mvp-acceptance.md`](operations/mvp-acceptance.md) | The end-to-end acceptance test, and what it does not prove |
| [`operations/seed-operator.md`](operations/seed-operator.md) | Running a first-contact (seed) node, on one page |
| [`operations/test-coins.md`](operations/test-coins.md) | Test coins on a public test network: asking, and running the tap |
| [`operations/mine-a-block.md`](operations/mine-a-block.md) | Mining one block on a test network with the downloaded programs |
| [`operations/pay.md`](operations/pay.md) | Paying from one wallet to another, and how long to wait |
| [`operations/incident-runbook.md`](operations/incident-runbook.md) | What to do when something goes wrong |
| [`operations/eclipse-runbook.md`](operations/eclipse-runbook.md) | Detecting and leaving an eclipse |
| [`operations/merge-mining-beside-tari.md`](operations/merge-mining-beside-tari.md) | Mining AGC and Tari from one Monero coinbase |
| [`operations/monero-p2pool-change-procedure.md`](operations/monero-p2pool-change-procedure.md) | Following changes in Monero and P2Pool |
| [`second-node.md`](operations/second-node.md) | Choosing a second node that is really independent |
| [`operations/report-a-problem.md`](operations/report-a-problem.md) | Making a report that holds no secret, and where to send it |
| [`operations/verify-a-build.md`](operations/verify-a-build.md) | Checking a download, and building the release files yourself |
| [`wallet/wallet-ux.md`](wallet/wallet-ux.md) | What the wallet does, shows and refuses |

## Contributing

| Document | Covers |
|---|---|
| [`../CONTRIBUTING.md`](../CONTRIBUTING.md) | The rules for getting a change merged |
| [`contributing/testing.md`](contributing/testing.md) | Which tests to run, and how |
| [`contributing/attack-checklist.md`](contributing/attack-checklist.md) | Ways to attack a change before a reviewer does |
| [`../proposals/`](../proposals/README.md) | Improvement proposals |
| [`decisions/open-questions.md`](decisions/open-questions.md) | Questions recorded before publication, with their answers |

## Research notes

[`research/`](research/README.md) holds measurements and studies behind the design. Ideas that were not adopted are in [`../archive/ideas/`](../archive/ideas/README.md).
