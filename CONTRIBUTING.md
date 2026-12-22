# Contributing to AggoraCoin

Thank you for your interest. This project handles money and privacy, so changes are reviewed slowly and carefully. This page tells you how to get one merged.

By taking part you agree to the [Code of Conduct](CODE_OF_CONDUCT.md). Vulnerabilities go through [`SECURITY.md`](SECURITY.md), never a public issue.

## Ways to help

- **Review.** An independent read of the circuits, the verifier or the consensus code is the most valuable contribution. Nothing here has been externally audited.
- **Reproduce a measurement** in [`bench/`](bench/README.md) on different hardware and report the numbers.
- **Take an issue** labelled `good first issue` or `help wanted`.
- **Improve the documents.** If something confused you, it will confuse the next person.
- **Research.** [`archive/ideas/future-ideas.md`](archive/ideas/future-ideas.md) lists open problems, with where to start on each.

## Before you write code

1. Get the project building: [`docs/getting-started.md`](docs/getting-started.md).
2. Search the issues, and [`archive/ideas/`](archive/ideas/README.md) if you have a design idea. Many have been examined; the archive says why each was not adopted and what would reopen it.
3. For anything larger than a small fix, open an issue first and agree on the approach.
4. Find which kind of change you are making:

| Kind | Examples | What it needs |
|---|---|---|
| **Ordinary** | docs, tests, tooling, wallet UX, refactoring with no change in behaviour | A pull request |
| **Network or policy** | p2p messages, relay, mempool, fee policy, RPC | An issue first, then a pull request |
| **Consensus** | any path in [`toolchain/consensus_paths.txt`](toolchain/consensus_paths.txt) or `circuits/plonk/`, and any validity rule or constant | An accepted [improvement proposal](proposals/README.md), then a pull request |
| **Genesis** | anything that changes `genesis/MANIFEST.*` | As consensus, and the founder's explicit approval |

## Rules that protect the chain

A change that breaks one of these will not be merged:

- **Constants of the four mechanisms are defined only in [`docs/mechanisms.md`](docs/mechanisms.md) §2.** Other documents quote them and cite it.
- **Consensus arithmetic is integer-only.** No floating point on a consensus path. Decay comes from the frozen table `reference/phase1-math/k_table.bin`; never regenerate it by another method.
- **Frozen files are never edited by hand:** `Resources/`, `Public_keys/`, `genesis/MANIFEST.*`, `reference/phase1-math/*.bin`, `circuits/plonk/vk/`.
- **A node must not become more expensive to run without real use** (invariant I-10). If you touch block size, relay, state, proof size, sync or fees, say in the pull request who could raise that cost and whether they must be real users to do it.
- **Never skip, ignore, weaken or delete a test to make a change pass.**
- **Never describe unaudited work as production-ready.** Use the label `[CANDIDATE]`.

The full list of invariants is in [`docs/design.md`](docs/design.md) §10.

## Pull requests

- **One purpose for each pull request.** Aim for under 400 changed lines, not counting generated files. Do not mix a refactor with a change in behaviour.
- **Prefix the title with the area:** `node:`, `consensus:`, `p2p:`, `wallet:`, `circuits:`, `verifier:`, `math:`, `docs:`, `test:`, `ci:`, `build:`.
- **Explain why** in the description, and how you tested it. Fill in the template.
- **Every bug fix has a test that fails without it.**
- **Commits are atomic and signed** (`git commit -S`). Each one should build. A commit that touches a consensus path must name its ruling, for example `consensus: bound the award list (AIP-0007)`. A git hook and CI check this.
- **Rebase your own branch** on `main` rather than merging `main` into it.
- **Draft pull requests** are welcome for early feedback.

### Review

Reviewers use these words, as Bitcoin Core does:

| Word | Meaning |
|---|---|
| `Concept ACK` / `Concept NACK` | I agree / disagree with the goal. A NACK gives a reason. |
| `ACK <commit>` | I reviewed this commit, I tested it, and it should be merged. Say what you tested. |
| `utACK <commit>` | I reviewed the code and did not test it. |
| `nit:` | A small point that does not block merging. |

What a merge needs:

| Kind | Approvals | Minimum time open |
|---|---|---|
| Ordinary | 1 maintainer | none for typo-sized fixes; otherwise 2 days |
| Network or policy | 1 maintainer and 1 other reviewer | 7 days |
| Consensus or genesis | 2 maintainers, or 1 and an independent expert while the project has fewer | 14 days |

The author of a change never counts as one of its approvers. Waiting periods can be shortened only for a security fix.

## Tests

Run what your change touches; CI runs the rest. [`docs/contributing/testing.md`](docs/contributing/testing.md) has the commands. A pull request from a fork runs only the quick checks until a maintainer has read it: see [`docs/contributing/ci.md`](docs/contributing/ci.md).

```bash
make check     # documents, links and commit messages: seconds
make test-math # reference arithmetic
make test-node # node crates: long; read the testing guide first
```

A consensus or circuit change also runs the whole suite of every crate it touches, and says so in the pull request.

## Use of AI tools

AI assistance is allowed, and much of this repository was written with it. The rules are about responsibility:

- **You are the author.** You must understand every line and be able to explain it in review without a tool.
- **Disclose it.** Say in the pull request which tool you used and for what.
- **An AI review is not a review.** It does not count towards approvals, and it is never evidence of an audit.
- **Do not send automated bulk contributions**, or vulnerability reports you have not reproduced yourself.

[`AGENTS.md`](AGENTS.md) holds the instructions that coding agents read; `CLAUDE.md` imports it.

## Reading older references

Code comments cite ids from before publication: `D-808` is a [decision](docs/decisions/README.md), `DW-583` a [ledger entry](docs/decisions/ledger.md), `Story 14.8` a [unit of work](archive/planning/stories.md). The [glossary](docs/glossary.md) explains these and the names that appear in them. New work uses issue numbers and AIP numbers instead.

## Licence of contributions

Contributions are accepted under the repository's [BSD 3-Clause licence](LICENSE). Only submit work you have the right to license this way, and say where any copied code came from.
