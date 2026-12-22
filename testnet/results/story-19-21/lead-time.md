# Story 19.21, T1: the lead time Monero gave before each hard fork

`[CANDIDATE]`. Read on 2026-12-11, on the web, from Monero's own repository through GitHub's API (every URL below). Nothing is run and nothing is estimated here: a date that was not read is not written. Not external review (I-9).

**What "lead time" means in this procedure.** The days between the date of the first TAGGED RELEASE whose notes name the network upgrade and the date of that upgrade, both as the release notes state them. A release is the first thing an operator of a node can install, so it is the notice that counts for a plan. The earlier public sign (the commit that put a fork height into `src/hardforks/hardforks.cpp` on the main branch) is shown beside it, and **which network's height each commit set is stated per row: the three commits are not the same event**.

## Mainnet forks since v0.15 (only v12 is marked as a change of the proof of work: it is the only one whose release notes say so)

<!-- machine-read by testnet/scripts/test_story_19_21.py: the rows of this table, columns `fork | release | release date | fork date | days | what it changed | source` -->

| fork | release | release date | fork date | days | what it changed | source |
|---|---|---|---|---|---|---|
| v12 (mainnet height 1,978,433) | v0.15.0.0 "Carbon Chamaeleon" | 2019-11-12 | 2019-11-30 | 18 | a new proof of work, RandomX (the release notes: "the November 30th network update, which in turn adds a new PoW, RandomX") | https://api.github.com/repos/monero-project/monero/releases/tags/v0.15.0.0 |
| v13 and v14 (mainnet height 2,210,000, then 2,210,720) | v0.17.0.0 "Oxygen Orion" | 2020-09-29 | 2020-10-17 | 18 | a network upgrade of the October 17th (the release notes name no more) | https://api.github.com/repos/monero-project/monero/releases/tags/v0.17.0.0 |
| v15 and v16 (mainnet height 2,688,888, then 2,689,608) | v0.18.0.0 "Fluorine Fermi" | 2022-07-20 | 2022-08-13 | 24 | a network upgrade of the August 13th (the release notes name no more) | https://api.github.com/repos/monero-project/monero/releases/tags/v0.18.0.0 |

**The shortest notice in the table is `L = 18` days** (v12 and v13/14). Nothing shorter than it is written into a plan.

**What was not read.** What v13/v14 and v15/v16 changed. Their release notes name only a network upgrade date, and this story read no other source for them, so the table marks none of them as a change of the proof of work or of the formats; it does not say they changed neither. Only v12 is marked, from its release notes.

**A release with no fork in it.** v0.16.0.0 "Nitrogen Nebula", 2020-05-28: its notes mention no network upgrade (https://api.github.com/repos/monero-project/monero/releases/tags/v0.16.0.0). Every release since v0.18.0.0 up to v0.18.5.5 (2026-12-07) is a point release, and the main branch's table ends at v16 (read below): no release note since v0.18.0.0 announces a fork. The hard-fork table of each release tag was not read one by one.

## The earlier sign, and the testnet and stagenet

Read from the commit history of `src/hardforks/hardforks.cpp` (https://api.github.com/repos/monero-project/monero/commits?path=src/hardforks/hardforks.cpp) and from the file on the main branch (https://raw.githubusercontent.com/monero-project/monero/master/src/hardforks/hardforks.cpp):

| fork | what the file's history shows, and which network's height the commit set | days before the mainnet fork |
|---|---|---|
| v12 | commit `0136bf7448` "v12 fork heights", 2019-10-18 (the title names no network: which heights it set was not read `[UNVERIFIED]`); the testnet's v12 entry carries the date 2019-09-27 | 43 from the commit; 64 from the testnet's own date |
| v13 and v14 | commit `b09cc3d03d` "hardforks: add v13/v14 for testnet", 2020-09-02 (a TESTNET height; the commit that set the mainnet height was not read, so the 45 days compare a testnet-height commit with the mainnet fork; the testnet's entry carries the date 2020-09-02); commit `036da6d45b` "Let stagenet hardfork happen before mainnet", 2020-09-04 | 45 from the testnet-height commit (not a mainnet-height commit) |
| v15 and v16 | commit `7d6c7489a7` "Set hf v15 testnet fork heights", 2022-05-09 (the testnet's entry carries 2022-05-16); commit `2ba391f02c` "hardforks: set mainnet and stagenet v15/16 fork height", 2022-06-30 (the MAINNET and stagenet heights) | 44 from the mainnet-height commit; 89 from the testnet's own date |

What this shows, and what it does not:

- **The testnet forks before mainnet, every time in the sample** (its entry's date is 45 to 89 days before the mainnet fork), by the dates the file itself carries. The date in the file is the date the testnet is scheduled to fork, not a block's time: **the testnet's actual block time at its fork height was not read** `[UNVERIFIED]`.
- **The stagenet:** one commit (2020-09-04) says in its title that the stagenet was moved to fork before mainnet; for v15 and v16 the stagenet's height was set in the SAME commit as mainnet's, so the file shows no early date for it. **"The stagenet forks first" is NOT established; "the testnet forks first" is.** The release check therefore runs on both networks on one cadence, weekly, daily once a notice is inside `L`, before every AGC release, and on the day a Monero release names a fork height, and `--network testnet` is the one that is established as early warning.
- Whether an earlier pre-release build carried a height before the tagged release is not read `[UNVERIFIED]`; the main branch carried a height 43 to 45 days before the fork in each case read, but only the v15/v16 commit is a mainnet-height commit (the v13/v14 one is a testnet height and the v12 one names no network).
- The main branch's table, read on 2026-12-11, ends at v16 on all three networks: **no fork after v16 is scheduled in the code**. Monero's open pull request 10038 ("cryptonote_core: support RandomX V2 and commitments in v17", opened 2025-08-14 by jeffro256, state open, not merged, read 2026-12-11, https://api.github.com/repos/monero-project/monero/pulls/10038) is a proposal, not a fork.

## Releases read, for the pins

Monero's latest release on 2026-12-11 is v0.18.5.5, published 2026-12-07 (https://api.github.com/repos/monero-project/monero/releases). The release the tree pins for its regtest tests (`toolchain/pins.env`, `MONEROD_VERSION`) is v0.18.5.1, published 2026-07-08: **behind by three newer releases** (v0.18.5.3, v0.18.5.4 and v0.18.5.5; no v0.18.5.2 is in the list the API returned). P2Pool's latest release is v5.0-beta, 2026-10-01; the pin is v4.18.1, 2026-09-22, its latest non-beta (https://api.github.com/repos/SChernykh/p2pool/releases).
