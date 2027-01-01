# The first whole check, 1 January 2027 `[CANDIDATE]`

**Commit:** `caeed54f`. Every test ran once, in two places. One was red; it has an owner and passes since.

| Part | Where | Result |
|---|---|---|
| All checks of a full run | GitHub, [run 53093684706](https://github.com/Aggora-Labs/Fvndamentvm-Aggora/actions/runs/53093684706), at `c30e5c72`, whose files are the same as those of `caeed54f` | 29 green; the node library alone is 2,109 tests: 2,094 passed, 15 `ignored` |
| The nine long tests that CI ignores | one server, release build, at `caeed54f` | 8 passed, 1 failed |

**The long tests that passed:** two wallets on one live node; a wallet spends the miner's coinbase; eight payments in one block; a two-input payment mined, spent twice and rolled back; both long property tests of the relay; the engines' state over a year with a rollback; the treasury fuzz on a live node.

**The one that failed:** `story_17_8_treasury_script_replay_long`, at seed 5949, after 54 seeds.
- **Cause:** the test. The script put five awards in one block. They are larger than the 32,768 bytes an empty block may give to items, so the node refused the block. The test's model did not know that limit. The node was right.
- **Owner:** pull request 99, merged the same day. The model knows the limit, and the seed is a test of its own.
- **After the repair** (`e358ef4b`): that test passes, and so do 30 more scripts, seeds 5950 to 5979 (10,750 blocks, 2,903 awards, 948 payments).

**What was not run:** the default 2,000 scripts of that long test. At about two minutes each they take almost three days. 84 ran on this day.

These are the project's own tests, run by the project. They are not an audit.
