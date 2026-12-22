# Security policy

> **Nothing in this project has been externally audited.** There is no mainnet, and test-network coins are worthless. There is no bug bounty.

## Reporting a vulnerability

**Do not open a public issue, pull request or discussion.** Use GitHub's private reporting: [report a vulnerability](https://github.com/Aggora-Labs/Fvndamentvm-Aggora/security/advisories/new), also found under the **Security** tab.

Please include:

- the component, file and commit;
- steps to reproduce: a failing test or a `file:line` is best;
- what an attacker gains, and what they need to start.

If you are not sure whether something is a vulnerability, report it privately anyway.

## What happens next

| Step | Target |
|---|---|
| We acknowledge your report | 3 working days |
| We tell you whether we could reproduce it, and how serious we think it is | 10 working days |
| We agree on a disclosure date with you | At most 90 days from the report, unless we both agree to extend it |
| We publish a fix, an advisory and your credit, if you want it | On the agreed date |

These are aims of a small team, not guarantees.

| Severity | Meaning |
|---|---|
| **Critical** | Create coins, spend someone else's coins, accept a false proof, or split the chain |
| **High** | Reveal who paid whom or how much, crash nodes remotely and cheaply, or make a wallet show an unverified payment as verified |
| **Medium** | Raise the cost of running a node without real use, degrade privacy statistically, or disrupt a node with sustained effort |
| **Low** | Everything else with a security effect |

A flaw in the soundness of the proof system follows [`docs/security/soundness-break-playbook.md`](docs/security/soundness-break-playbook.md).

## In scope

- All code in this repository, **including the code inherited from Tari** in `node/`. Report it here first; we will coordinate with Tari if they are affected.
- The specification: a rule that allows an attack even when it is implemented correctly.
- The signed messages that cross between the chain and the social layer ([`docs/social-layer-contract.md`](docs/social-layer-contract.md)).
- Any build that accepts the published LocalNet test keys outside LocalNet.

## Out of scope

- The aggora.org website and its accounts.
- Attacks that begin with a stolen private key. A flaw in how that damage is bounded *is* in scope ([`docs/authority-keys.md`](docs/authority-keys.md)).
- A node you chose to trust lying about a chain it invented, which the wallet documents as a limit ([`wallet/README.md`](wallet/README.md)).
- The LocalNet test keys being public. They are published on purpose.

## Known limits

The project records its own weaknesses. Read these before reporting:

- [`docs/design.md`](docs/design.md) §7: what a payment reveals;
- [`docs/security/`](docs/security/README.md): threat models, cryptographic assumptions and playbooks;
- [`docs/decisions/ledger.md`](docs/decisions/ledger.md): the known-issue index. Some open entries are listed without a summary until their disclosure is decided.

## Testing safely

Use your own LocalNet ([`docs/operations/private-testnet.md`](docs/operations/private-testnet.md)). Do not attack nodes that belong to others. We will not pursue anyone who follows this policy in good faith, but we cannot speak for third parties.
