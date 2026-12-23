# Continuous integration

Anyone can open a pull request here, so CI treats every one as untrusted code.

## What runs when

| Event | What runs |
|---|---|
| Pull request from a fork | The quick checks: documents, action pins, reference arithmetic, constants, roster, dependency advisories and commit rulings |
| The same, with the `full-ci` label | Everything: also genesis, node, wallet, prover, payment verifier, fuzz corpus replay and the difficulty rule |
| Pull request from a branch of this repository | Everything |
| Push to `main` | Everything |
| Every day | Dependency advisories |
| Started by hand by a maintainer | Everything, plus the mutation suites, the fuzzers and the freeze gate |

The job **full suite passed** is red until every job has run and passed. A pull request from a fork therefore stays red until a maintainer adds `full-ci`. That is expected, and not a fault in your change.

The ten-node network tests do not run on GitHub. See [`testing.md`](testing.md).

## Before you approve a run or add `full-ci`

Every workflow run from someone outside the organisation waits for a maintainer's approval. Read the whole change first, and look closely at anything that runs during a build:

- `.github/`, `build.rs`, `Makefile`, shell and Python scripts, `toolchain/`
- new or changed dependencies and lock files
- tests that open network connections, or loop without a limit

A later push to a labelled pull request runs the heavy jobs again once its run is approved, so read what is new before you approve it. Remove the label if you no longer trust the change.

A pull request can edit the workflow files it runs with. Passing checks are therefore never enough by themselves: a change under `.github/` needs a review from the core team.

## Rules for workflow files

- Never use `pull_request_target`, and never give a pull request a secret or a self-hosted runner.
- Workflows get read-only permission. A job that needs more asks for it alone and does not run on pull requests.
- Pin every action by its full commit hash. `python3 toolchain/check_ci_pins.py` checks this.
- Only GitHub's own actions, `dtolnay/rust-toolchain` and `ossf/scorecard-action` may run. Adding another needs an owner to allow it in the repository's settings first; until then the whole workflow refuses to start.
- Give every job a `timeout-minutes`.
- Name the runner image (`ubuntu-24.04`), never `ubuntu-latest`, which changes without notice.
- Pass text that a contributor controls, such as a title or a branch name, through `env:`. Never put it directly in a `run:` script.
