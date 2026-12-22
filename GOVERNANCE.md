# Governance

This page says who decides what. The project is young and has one decision-maker for the most important questions. We would rather state that than imply otherwise.

## Roles

| Role | What they do |
|---|---|
| **Contributor** | Anyone who opens an issue, a review or a pull request |
| **Reviewer** | A contributor whose reviews in an area have proved reliable. Listed in [`MAINTAINERS.md`](MAINTAINERS.md) |
| **Maintainer** | Merges pull requests, triages issues and handles security reports in their areas |
| **Core team** | Stewards of the project, by invitation. Reviews changes to genesis, public keys, the protocol specification and governance, and appoints maintainers |
| **Founder** | Started the project, directs the Foundation in this phase, and holds the decisions listed below |

## How decisions are made

- **Ordinary changes:** a maintainer merges once review is complete ([`CONTRIBUTING.md`](CONTRIBUTING.md)).
- **Protocol changes:** through an [improvement proposal](proposals/README.md), discussed in public. Maintainers look for rough consensus: every technical objection has been answered, though not everyone needs to agree. The reasoning is written down whichever way it goes.
- **Until genesis, the founder has the final say** on the economy, the Foundation, the authority keys, the genesis contents, the date of any launch, and money.
- **After genesis, nobody can change the rules alone.** A rule change is a hard fork, and it happens only if the people running nodes choose to install it.

## What the founder can and cannot do on the chain

- **Can** direct the Foundation's yearly mint of 3,000,000 AGC, and sign the Foundation's decision on city accrual every 25 years, within a fixed ceiling ([`docs/mechanisms.md`](docs/mechanisms.md) §3 and §6).
- **Can** sign a checkpoint that vouches for chain history during the early period, until the retirement rule in [`docs/security/launch-security.md`](docs/security/launch-security.md) ends it.
- **Cannot** move anyone's coins, change a balance, or mint outside those rules.

## The core team

- **Joining:** by invitation from the founder, after consulting the core team.
- **Leaving:** a member may step down at any time, and moves to emeritus status after six months of inactivity.
- **Removal:** for a breach of the [Code of Conduct](CODE_OF_CONDUCT.md), a security breach, or an undisclosed conflict of interest. The founder decides, before and after genesis, and publishes the reason unless privacy or security prevents it.
- **Limits:** membership brings no key to the chain and no power over anyone's coins.

## Becoming a maintainer

A maintainer or core team member nominates a contributor with a record of good reviews and merged work, in a public issue. The core team appoints them after 14 days if no maintainer objects. A maintainer who has been inactive for six months moves to emeritus status and can return on request.

No maintainer merges their own consensus change. Maintainers disclose any financial interest that bears on a decision.

## Changing this document

By pull request, open for at least 14 days, with the founder's approval in this phase. The project expects to spread this authority over more people before mainnet; [`ROADMAP.md`](ROADMAP.md) tracks that.
