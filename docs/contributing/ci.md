# Continuous integration

Anyone can open a pull request here, so CI treats every one as untrusted code.

## What runs when

| Event | What runs |
|---|---|
| Pull request from a fork | The checks that need no long job: documents, action pins, constants and commit rulings, and the reference arithmetic, the roster and the dependency advisories when the change can matter to them |
| The same, with the `full-ci` label | A full run |
| Pull request from a branch of this repository | A quick run, or a full run if it touches the rules of the chain (below) |
| Push to `main` | The quick checks. The pull request ran the rest |
| Every night, on `main` | A full run of every long job that the changes since the last passing night can affect, and the dependency advisories |
| Started by hand by a maintainer | Everything, plus the mutation suites, the fuzzers and the freeze gate |

**Quick and full.** A quick run follows the code. It tests the crates your change touches, the crates that use them, and the crates whose tests read a file you changed. So a change to one test runs that crate alone, a change to the network code runs nothing of the wallet, and a change to a page runs only the tests that read it. A quick run leaves out the tests recorded as slow, the LocalNet-only builds, the genesis build, the difficulty rule and the 2,500 proofs. In the node's core, 126 of 2,083 tests take 92% of the time, so a quick run still runs 94% of them. A change gets a full run when it touches a path in `toolchain/consensus_paths.txt`, the circuits or the crates they share, a dependency, or the CI rules themselves. Nothing is dropped: the night runs it all on `main`. **A red night comes first:** fix it before other work is merged, and never tag a release or a freeze on a commit without a full green run (start one by hand).

The reference arithmetic, the roster and the dependency advisories follow the same rule. A new advisory about a dependency we already have is found by the night.

To see what a change will run: `python3 toolchain/ci_select.py --base origin/main --plan`.

To get a full run on any pull request, add the `full-ci` label. Do that when you change one of the slow tests, or the code it is about.

The long jobs are genesis, node (three jobs, all of them in a full run; two of them are split over several machines), wallet, prover, payment verifier (its 2,500 proofs are made by five jobs at the same time, then joined and checked as one), fuzz corpus replay and the difficulty rule. `toolchain/ci_select.py` lists which files can affect which job. A file it does not know runs everything, and the rules used are those of the branch you merge into, so a change cannot excuse itself from a job. `toolchain/test_ci_select.py` fails when a test reads a file whose rule leaves out that test's job: when you see that, add the rule.

The job **full suite passed** is red until every job the change needs has run and passed. A pull request from a fork that needs a long job therefore stays red until a maintainer adds `full-ci`. That is expected, and not a fault in your change.

The ten-node network tests do not run on GitHub. See [`testing.md`](testing.md).

## Before you approve a run or add `full-ci`

Every workflow run from someone outside the organisation waits for a maintainer's approval. Read the whole change first, and look closely at anything that runs during a build:

- `.github/`, `build.rs`, `Makefile`, shell and Python scripts, `toolchain/`
- new or changed dependencies and lock files
- tests that open network connections, or loop without a limit

A later push to a labelled pull request runs the heavy jobs again once its run is approved, so read what is new before you approve it. Remove the label if you no longer trust the change.

A pull request can edit the workflow files it runs with. Passing checks are therefore never enough by themselves: a change under `.github/` needs a review from the core team.

## Fair use of GitHub's machines

The machines are free for a public repository, on [GitHub's terms](https://docs.github.com/en/site-policy/github-terms/github-terms-for-additional-products-and-features#actions). Breaking them can cost the project its account.

- **Never mine in a workflow**, for any coin, on any network, not even for a minute or as a demonstration. Workflows build this project and run its tests, and nothing else. A test may hash or solve at a trivial difficulty to check the rules; it never connects to a pool or to a public network.
- No workflow starts a miner, `monerod` or the private ten-node network. Those run on a maintainer's own machine.
- Do not add a job, a matrix or a more frequent schedule without a reason a reader would accept. Prefer making a test faster, or running it only when it can fail.
- Never use a workflow as a server, for storage, for load tests against anyone, or for work that is not this project's.

## Rules for workflow files

- Never use `pull_request_target`, and never give a pull request a secret or a self-hosted runner.
- Workflows get read-only permission. A job that needs to write asks for that alone and does not run on pull requests.
- Pin every action by its full commit hash. `python3 toolchain/check_ci_pins.py` checks this.
- Only GitHub's own actions, `dtolnay/rust-toolchain` and `ossf/scorecard-action` may run. Adding another needs an owner to allow it in the repository's settings first; until then the whole workflow refuses to start.
- Give every job a `timeout-minutes`.
- Name the runner image (`ubuntu-24.04`), never `ubuntu-latest`, which changes without notice.
- Pass text that a contributor controls, such as a title or a branch name, through `env:`. Never put it directly in a `run:` script.

## Keep the test times up to date

A quick run leaves out the tests that `testnet/results/test-speed/` records as slow, and a full run uses the same times to share the tests between machines. When a run prints `SLOWER THAN RECORDED`, download the logs of the last nightly run's `node` jobs and run:

```sh
python3 toolchain/update_timings.py testnet/results/test-speed/tari_core-timings.json <log> <log> <log>
```

Commit the changed file. It never changes what a full run runs.
