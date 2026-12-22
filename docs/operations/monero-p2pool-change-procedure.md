# The procedure for a change in Monero or P2Pool

**Status.** `[CANDIDATE]`. Written 2026-12-11 for Story 19.21 (D-834, D-905 question 4, D-919 item 8). **This is a document of roles, not a rehearsal, and it is not staffed: every name below is `<named by the founder>` until the founder fills it** (section 11 lists what is still open; `python3 testnet/scripts/monero_release_check.py slots` regenerates the list). Nothing here clears I-9: no external review has happened. The document decides no fork. It says who watches, what they read, who decides and what each choice costs.

The model of tone is `docs/operations/incident-runbook.md`. Constants are quoted from `docs/mechanisms.md` section 2 and `docs/consensus-register.md`; this page defines none. Where a figure comes from Monero it carries its source and the date it was read.

---

## 1. Read this first

AGC is merge-mined with Monero (D-8). That means three things in AGC's validity depend on rules AGC does not set:

1. **Monero's proof of work.** An AGC header carries a Monero block and the RandomX hash of it. If Monero changes how that hash is made, a header made the new way is not judged by AGC's verifier the old way: it fails as bad work. Today only RandomX v1 has a verifier (`node/base_layer/core/src/proof_of_work/monero_rx/helpers.rs:183`).
2. **Monero's block and coinbase format.** AGC decodes the Monero block with the `monero` crate (`node/base_layer/core/Cargo.toml:127`, 0.21.0) and its own coinbase decoders. What they do not know, they refuse.
3. **P2Pool's merge-mining protocol.** The tag in the coinbase and the aux proof are P2Pool's. AGC's verifier and its merge-mining RPC (Stories 19.14 and 19.15) are written against P2Pool v4.18.1, pinned in `toolchain/pins.env:72-73`.

Three constants come from Monero and sit in the register as `external` rows (`docs/consensus-register.md:111-113`: `MONERO_BLOCK_TARGET_SECONDS`, `MONERO_SEED_EPOCH_BLOCKS`, `MONERO_SEED_LAG_BLOCKS`); a fourth number, `max_randomx_seed_height`, is derived from them (`docs/consensus-register.md:163`).

**What this procedure does not do.** It does not decide whether a response to a Monero change is a hard fork. It does not name a Monero version number for RandomX v2 (D-905 question 4 item 3: the number is set only from Monero's released fork code, never guessed). It does not change the node: `MONERO_MAJOR_VERSION_KNOWN_MAX` (`helpers.rs:66`, 16) is node policy and stays what it is. It does not make anyone watch: **until the names are written, nobody is bound to**, and section 11 says so aloud.

## 2. The roles

Each slot is written exactly `<named by the founder>`; a name is one edit of this table by the founder, or by an agent only on his written word. **No agent invents a name.** **No role is held by one person alone:** each has a holder and a deputy. A role whose deputy slot is open is a gap, and the table says so (a deputy who is the holder counts as open: `slots` lists it): today every slot is open, so **every role is a gap**.

| Role | What the role does | Holder | Deputy |
|---|---|---|---|
| Monero watcher | reads Monero's repository, releases, hard-fork table and open pull requests; runs the release check against the testnet and stagenet; writes the first page of any change | <named by the founder> | <named by the founder> |
| P2Pool watcher | reads P2Pool's releases and `docs/MERGE_MINING.MD`; reads the diff of the merge-mining files at each release; keeps the pin | <named by the founder> | <named by the founder> |
| Release owner | builds the AGC release, runs the release check on the server before it ships, holds the release if the check is not green | <named by the founder> | <named by the founder> |
| Release reader | reads the consensus diff of a release before it ships (a person who did not write it; D-837 R2 lets the Story 17.29 reader and this role be one person) | <named by the founder> | <named by the founder> |
| Announcer | tells miners, pools and node operators what to upgrade and by when; **a public statement is the founder's to approve** | <named by the founder> | <named by the founder> |
| Decider | decides what a change costs and which response to take: the project's director (founder). Not a slot | the project's director (founder) | none exists: the project has one director, which is a gap this table says aloud |

The decider's choices are limited to the list in section 6: a release only, a release with a per-height entry, a hard fork, a ruling by the room, or nothing. For a change of a rule the room (Ege, Jean, Heiko) is asked first and the founder decides (D-837).

## 3. What is watched, where, how often

Each source was read for this page on 2026-12-11. **The cadence of the release check on the testnet and the stagenet is: weekly, daily once a notice is inside `L`, before every AGC release, and on the day a Monero release names a fork height.** The sources below are read weekly, and daily once a notice is inside `L`. A notice is inside `L` when a release names a fork height and the fork is `L` days away or nearer (section 4).

| What | Where | Who | What to look for |
|---|---|---|---|
| Monero releases and their notes | https://github.com/monero-project/monero/releases (API: https://api.github.com/repos/monero-project/monero/releases) | Monero watcher | the words "network upgrade" or "hard fork" and a date, as in the v0.15.0.0, v0.17.0.0 and v0.18.0.0 notes (`testnet/results/story-19-21/lead-time.md`) |
| Monero's hard-fork table | https://raw.githubusercontent.com/monero-project/monero/master/src/hardforks/hardforks.cpp, and the commits of that file (https://api.github.com/repos/monero-project/monero/commits?path=src/hardforks/hardforks.cpp) | Monero watcher | a new version row on any of the three networks: **the commit that sets a height is the earliest public sign** (43 to 45 days before the mainnet fork in the three cases read, but the three commits are not like for like: which network's height each set is in section 4) |
| Open pull requests that change the proof of work or the formats | https://github.com/monero-project/monero/pulls; today https://github.com/monero-project/monero/pull/10038 (RandomX v2 and commitments in v17, open, not merged, read 2026-12-11) `[UNVERIFIED]` as a plan: it is a proposal | Monero watcher | a merge, a hard-fork-table edit, or a release candidate that carries it |
| Monero's testnet and stagenet | the release check (section 9), `--network testnet` and `--network stagenet`, each on the cadence above | Monero watcher, run on the watcher's behalf by the release owner | the network's `major_version` against `MONERO_MAJOR_VERSION_KNOWN_MAX`; any block the `monero` crate's decoder refuses |
| P2Pool releases | https://github.com/SChernykh/p2pool/releases | P2Pool watcher | a release that touches merge mining: its notes, and the diff of `src/merkle.cpp`, `src/pool_block.h`, `src/merge_mining_client_json_rpc.cpp` and `docs/MERGE_MINING.MD` against the pin |
| The two pins | `toolchain/pins.env:62-66` (monerod v0.18.5.1) and `:72-73` (P2Pool v4.18.1, commit abc83359...) | release owner | a pin more than one release behind (on 2026-12-11 the monerod pin is three releases behind v0.18.5.5, and P2Pool's newest release is the beta v5.0-beta, 2026-10-01) |

## 4. The lead time

Read from Monero's own history on 2026-12-11; every row has its source in `testnet/results/story-19-21/lead-time.md`.

<!-- machine-read by testnet/scripts/test_story_19_21.py -->

| fork | release | release date | fork date | days | what it changed | source |
|---|---|---|---|---|---|---|
| v12 | v0.15.0.0 | 2019-11-12 | 2019-11-30 | 18 | a new proof of work, RandomX | https://api.github.com/repos/monero-project/monero/releases/tags/v0.15.0.0 |
| v13 and v14 | v0.17.0.0 | 2020-09-29 | 2020-10-17 | 18 | a network upgrade of October 17th | https://api.github.com/repos/monero-project/monero/releases/tags/v0.17.0.0 |
| v15 and v16 | v0.18.0.0 | 2022-07-20 | 2022-08-13 | 24 | a network upgrade of August 13th | https://api.github.com/repos/monero-project/monero/releases/tags/v0.18.0.0 |

**`L = 18` days.** The planning rule: **the procedure assumes the shortest notice seen, `L` days, counted from the first tagged release that names the fork to the fork. A notice shorter than `L` is an emergency (section 8).** The earlier public sign is the commit that sets a height in `src/hardforks/hardforks.cpp` on the main branch. It is **not the same event in each row**: v12, commit `0136bf7448` (its title, "v12 fork heights", names no network), 43 days before the fork; v13 and v14, commit `b09cc3d03d` (a TESTNET height; the commit that set the mainnet height was not read), 45 days; v15 and v16, commit `2ba391f02c` (the MAINNET and stagenet heights), 44 days. Only the last is read as a mainnet-height commit. The testnet's own date in the file was 45 to 89 days before the fork. That is the margin the watcher is for, not the margin the plan counts on.

What the sample does not show: three forks are three data points; the testnet's actual fork block time was not read `[UNVERIFIED]`; "the stagenet forks before mainnet" is **not established** (only one commit says so, for v13/v14); and nothing says the next fork will give as much notice as the last. If Monero ever gives less than `L`, the table is extended and `L` is lowered the same day.

## 5. The clock

**When the clock starts.** The clock starts at the earliest signal the watcher sees: the commit that sets the fork height in Monero's hard-fork table (recorded 43 to 45 days ahead of the fork in `testnet/results/story-19-21/lead-time.md`, with the per-row caveat of section 4). `L` is not the start of the clock. `L` is the floor the plan must survive: the shortest notice between a release and its fork. If the watcher catches the commit, the plan below has the extra days as margin.

The plan is the floor case: counted back from the fork date `F`, in fractions of `L` = 18 days, from a release that names the fork. Every figure is `[ESTIMATE]`: **the first rehearsal is what confirms them**, and a rehearsal has not happened.

| Step | Counted from a release that names the fork | Day, if `L` = 18 |
|---|---|---|
| Triage: the watcher's first page, the ledger entry, the decider told | within 1/9 of `L` | notice + 2 |
| Decision: the room asked, the decider decides the response (section 6) | by 1/3 of `L` | notice + 6 |
| The release built, reviewed by the release reader, and the release check green against the network that has the change | by 2/3 of `L` | notice + 12 |
| The release published, the announcer's notice out | by 5/6 of `L` | notice + 15 |
| Operators upgraded (the node's rewind cap is one day, `docs/mechanisms.md` section 2, so an operator who has not upgraded by the fork may need the resync of `docs/operations/incident-runbook.md` section 2.2) | by `F` minus 1 day | notice + 17 |

**Where this plan can already fail.** A change of the proof of work needs a RandomX v2 verifier. AGC's RandomX comes through `randomx-rs` 1.6 (`node/base_layer/core/Cargo.toml:131`), which has no v2 `[UNVERIFIED]`: if it still has none when the notice arrives, no schedule inside 18 days is written here, and the section 8 options are the plan.

## 6. The path for each kind of change

One row per kind. "Breaks today" is the code as it is (read, `file:line`). The decision column names the choices and who decides; **it decides none of them.**

| Kind of change | Owner role | First action | Decision, and who decides | What breaks in AGC today | The AGC change | Check before it ships |
|---|---|---|---|---|---|---|
| The block or coinbase format (a new output type, a new transaction version) | Monero watcher | Write one page: which bytes change, from which Monero version, on which networks; open a ledger entry; tell the decider | The room rules whether accepting a new shape is a hard fork (Jean's dissent of D-912 question 2 says it is); the choices are a height-gated entry or a release only; the decider decides | The verifier refuses an output target tag other than 0x02 and 0x03 as `UnknownOutputTargetTag`, with no ban (`pow_data.rs:260-289`, `error.rs:104`); a new shape that parses to different bytes fails as bad data and bans its sender (`error.rs:84-97`); the merge-mining RPC refuses the same block at decode and cannot build a template with the new type (`merge_mining_rpc.rs:3402`, DW-448); how wide the no-ban escape is is not pinned (DW-2062) | A decoder in the verifier AND in the merge-mining RPC (DW-448: the procedure must cover both), the `monero` crate raised if it is the crate that lacks it (`Cargo.toml:127`), a test with a real block of the new shape | The release check green on the network that carries the new shape; the release reader has read the decoder and both ban tables. **The check's real-block step tests the `monero` crate's decoder only, not AGC's own coinbase output decoder** (section 9, DW-2331) |
| The proof of work (RandomX v2 or any change of the hash) | Monero watcher | Confirm from Monero's RELEASED fork code (never a pull request) what changes; ask the release owner whether `randomx-rs` carries it | The decider, after the room: a release with a per-height entry (`pow_variant`, `randomx_v2_first_major_version`) or a hard fork; the number that names v2 is set only from Monero's released fork code (D-905 question 4 item 3) | A scheduled `RandomXv2` is `UnsupportedPowVariant` (`helpers.rs:183`); no shipped entry names a number (`consensus_constants.rs:223`, `:1072`), so a v2-mined header is judged as v1 work and fails as bad work, its sender banned (D-905 question 4; DW-448's update of 2026-12-10); the builder refuses at construction an entry that schedules RandomX v1 and names a first v2 number at or below the known maximum (`base_node_consensus_manager.rs:377`: the node would not build its rules) | The verifier first (the variant read from the entry for the header's own height, `consensus_constants.rs:764`), then the entry, in one AGC release that also carries the verifier for what it names. **Order of edits: the entry comes first, and `MONERO_MAJOR_VERSION_KNOWN_MAX` stays below the entry's number.** Raising the maximum to that number first, or in the same release, makes the builder refuse any entry that still schedules v1 and names it, so the node would not start; the maximum is raised only in a later release, once no entry that schedules v1 names a number at or below it (the last row) | The release check green against the stagenet or testnet where the fork is live; a header of the new work accepted and the old refused at the height; the release reader has read the entry |
| The block time or the seed rules | Monero watcher | Read the change; list the three `external` rows and `max_randomx_seed_height` it touches | A hard fork: a `consensus` row is a genesis input (`docs/consensus-register.md:296`). The room rules; the founder decides | `MONERO_BLOCK_TARGET_SECONDS` 120, `MONERO_SEED_EPOCH_BLOCKS` 2,048 and `MONERO_SEED_LAG_BLOCKS` 64 are typed into the register test and into `consensus_constants.rs:309-323` (`docs/consensus-register.md:111-113`); `max_randomx_seed_height` (8,256 on MainNet and TestNet, `:163`) is derived from them, so a Monero change refuses honest blocks as too old a seed or too young | New values in the register and the derivation, a new genesis input, a new release | The register's own test; the release check; the release reader reads the derivation |
| The merge-mining tag | P2Pool watcher | Read P2Pool's change to the tag layout (`docs/MERGE_MINING.MD`, `src/merkle.cpp`); compare with `docs/operations/merge-mining-beside-tari.md` | The room: a change of the tag AGC reads is a change of what AGC accepts; the decider decides between a release only and a hard fork | `check_aux_chains` and the tag decoder judge the tag as P2Pool's v4.18.1 builds it (`helpers.rs:388`; the committed fixture's tag was built by P2Pool's pinned code, Story 19.12); AGC ignores the tag's size byte, which Monero reads (DW-2019) | The decoder and the RPC at the new layout; the pin moved; the Story 19.12 fixture remade (`testnet/scripts/make_floor_fixture.sh`) | The release check with a driver built from the new pin; the fixture's tests; the release reader |
| A P2Pool release | P2Pool watcher | Read the release notes and the diff of the merge-mining files against the pin; write one page | The release owner re-pins, or does not (a release only); a change that touches the tag is the row above | `toolchain/pins.env:72-73`, `testnet/scripts/fetch_p2pool.sh`, `testnet/tools/p2pool_mm_driver/`; the RPC's field names were read at the pin (`merge_mining_rpc.rs:1-30`) | Re-pin (commit, tarball hash and source digest), rebuild the driver, re-read the RPC's fields at the new revision | The release check run with the new driver; the RPC's fields compared with the new source |
| A Monero release with no consensus change | Monero watcher | Record it in the weekly page; compare the release's signed hash with the download if the binary is to be used | Nothing, or a re-pin of the regtest `monerod` by the release owner | Nothing: the pinned monerod is only the regtest binary of the tests (`toolchain/pins.env:62-66`, `testnet/scripts/fetch_monerod.sh`) | Optionally the pin | The release check run once with the new binary (its hash compared by a person with Monero's signed list) |
| A Monero block `major_version` above `MONERO_MAJOR_VERSION_KNOWN_MAX` | Monero watcher | Read what the new version changes: from Monero's released fork code or notes, not from the number | The decider: nothing (the node only warns), or a release that raises the known maximum, which is node policy and never a verdict | The node warns once per version, at most 8 versions, and refuses nothing for the number (`helpers.rs:66`, `:82`, `:125`); a version-17 header with v1 work is accepted | Raise `MONERO_MAJOR_VERSION_KNOWN_MAX` only after the notes are read, and **never before the proof-of-work row's entry**: if the version changes the work or the formats, that row's entry comes first and the maximum waits (its order of edits); if the version changes nothing AGC reads, the maximum is raised alone | The release check prints both numbers; a stagenet version above the known maximum holds the release until the watcher has read the change |

## 7. D-905's rule, as an ordered list

1. **AGC ships its release BEFORE a Monero fork that changes the proof of work or the formats.** AGC must ship first (D-905 question 4, `docs/decisions/decision-record.md:9165`), which needs someone watching: this document and its roles.
2. The watcher raises the alarm on the first public sign (a merged height or a release), not on the fork date.
3. The release owner ships a release that carries the verifier or decoder for what the change names, and, for a change of the proof of work, an entry whose number is set from Monero's released fork code.
4. The announcer tells miners, pools and operators the upgrade height or date; the operators upgrade before `F`.
5. The release check is green on the network where the fork is live, before the release ships.

**What "before" means, and what this document cannot promise.** AGC's height cannot be timed to Monero's fork instant: AGC's blocks and Monero's fork are on different clocks, and an AGC node's behaviour changes at an AGC height or at the first header it sees of the new kind. The choices, none decided here: **(a)** a release that carries the new verifier with no height gate, so it accepts both forms from the day it is installed (no fork of AGC, but whether accepting a new shape is one is the room's ruling, section 6, row 1); **(b)** a release with a per-height entry, set to an AGC height chosen from Monero's schedule (the entry is exact in AGC blocks and only approximate against Monero's instant: a miner who follows Monero early or late meets the other form for some blocks); **(c)** no release in time, and the section 8 emergency. **A release before `F` is a promise of readiness, not of agreement at the instant.**

**What happens to honest merge-mined blocks in the window.** For a change of the proof of work, a header mined the new way fails as bad work and its sender is banned (D-905 question 4; DW-448's update). For an unknown output tag, a header is refused with no ban (`error.rs:104`). In both, a miner who keeps the old form mines on alone: the chain continues on the hashpower that remains, and AGC's difficulty adjustment follows it, slowly after a large drop (`docs/security/launch-security.md`, Part E). **A founder checkpoint cannot restart a stalled chain**: it pins and does not re-point or lower a target (`docs/security/launch-security.md:413`; D-231 section 4).

## 8. An emergency

An emergency is a notice shorter than `L`, or a fork already live.

- **What the node does alone.** It warns once per Monero `major_version` above the known maximum, at most eight versions, with the words "Look for a new AGC release" (`helpers.rs:82`); it judges the work as it always did and refuses nothing for the number. It does not stop, and it does not find the problem for the operator.
- **What the operator does.** Read the log line; ask the announcer's channel for the release (the announcer role's slot in section 2, `<named by the founder>` today, so no channel is named yet); do not mine against a Monero node on the new fork until the release is out.
- **Who is woken.** The Monero watcher and the release owner, then the decider and the announcer. All four are `<named by the founder>` today: **nobody can be woken by name**.
- **The remedies found.** A release (the verifier, the decoder or the entry of section 6) or more hashpower mining the old form. Nothing else is on the record: no switch turns the check off, a founder checkpoint does not re-point a node, and a hard fork needs the room and the founder.

## 9. The release check

`python3 testnet/scripts/monero_release_check.py run --network stagenet|testnet --monerod PATH --monerod-sha256 HEX --hash-source TEXT --address ADDRESS` (the Python file does all of it; there is no shell half). **It runs on the server only** (a daemon sync and a RandomX solve are not for the working machine), with `CARGO_BUILD_JOBS=4`, `free -g` first, and nothing else running.

**When it runs**, by the release owner, against the testnet and the stagenet: weekly, daily once a notice is inside `L`, before every AGC release, and on the day a Monero release names a fork height. **A failed run holds the release.** A run is never green unless it reached step 6: a wrong binary hash or a daemon that did not synchronise reads RED (the release is held), and any other stop before step 6 (a busy port, the wrong network, no template, a driver that did not build, an error) reads NOT RUN.

**What it does.** (1) Refuses unless the binary's sha256 is the one passed (a human compared that hash with Monero's signed list: the check never trusts a download). (2) Starts the daemon on the named network and waits until it is synchronised, recording the time and the disk. (3) Asks it for a block template. (4) Copies the committed Story 19.12 fixture directory to a scratch directory; the committed one is never written. (5) Builds P2Pool's own merge-mining driver from the pin and runs the Story 19.12 generator on that template at TestNet's floor. (6) Reads the node's own accept of the header. (7) Submits two copies of the solved block with the aux proof damaged, each of which the node must refuse, and the same proof with one bit of the nonce flipped, which must miss the target. (8) Decodes the last real blocks of the daemon, and the blocks at its latest fork height, with the `monero` crate's block decoder (`deserialize_monero_block_from_hex`). (9) Writes `monero-release-check.json` and prints one verdict line.

**The controls are judged by the reason.** A negative control counts as refused only when the node's refusal text names the aux-proof check ("Aux chain merkle proof rejected", `check_aux_chains` in `helpers.rs`, compared without regard to case). The coinbase merkle-root refusal ("did not contain a valid merkle root", `error.rs:47`) does NOT count: it runs only after the aux check passed, so a control refused with it means the aux check let the damage through. A refusal for any other reason, a transport error say, reads RED, naming the control and the text it was refused with, because it proves nothing about the aux-proof check. If the gRPC status does not carry the node's reason text, the first run will read RED, and that is a finding, not a green: file it, and do not loosen the judge.

**What it shows.** AGC accepts a header whose Monero part is a current testnet or stagenet block template, solved at AGC's own TestNet floor (60,000, `docs/consensus-register.md:166`): today's Monero block and coinbase format decode; the tag and aux proof, built by P2Pool's own pinned code, verify; the hash of the work is the RandomX hash under the seed the template names; the negative controls are refused by name; and the daemon's latest blocks decode with the `monero` crate.

**What it does NOT show.** That AGC's own coinbase output decoder (`pow_data.rs`, `decode_coinbase_outputs`, which refuses an unknown output target tag as `UnknownOutputTargetTag`) accepts the daemon's real blocks: step (8) tests the `monero` crate's decoder only, and only the solved template's coinbase passes AGC's own decoder (inside the node's accept of the header); that decoder is private to the node crate and no file under `node/base_layer` may be edited here, so a real block that the crate decodes and AGC's decoder refuses would read GREEN (DW-2331). That a Monero fork whose rules are not yet on the network it ran against will be accepted. That a real pool mines AGC (Story 19.16). That mainnet and the stagenet agree. Anything about the merge-mining RPC under a new P2Pool. Anything about RandomX v2 while there is no v2 verifier. No Monero block is mined or submitted: the work is judged against AGC's difficulty, not Monero's. `[CANDIDATE]`; nothing clears I-9. **A run with the pinned monerod shows the pinned release's network only;** a run against a newer release needs a candidate binary whose hash a person has compared.

## 10. The known maximum

`MONERO_MAJOR_VERSION_KNOWN_MAX` (`node/base_layer/core/src/proof_of_work/monero_rx/helpers.rs:66`, 16 today) is re-read at every check against the network's current `major_version`; the check prints both and **holds the release when the network's number is above the maximum**, until the watcher has read what the new number changes. The maximum is node policy (D-905 question 4 item 5): raising it is an edit of one constant and never a verdict; this story does not edit it.

## 11. What this document is not

It is not a rehearsal (the first one is the day the check runs for a release), not a ruling, and **not staffed until the slots are filled**. DW-1070 is "ADDRESSED, slots open" until `python3 testnet/scripts/monero_release_check.py slots --require-names` exits 0; that command exits 1 while any slot is open and is the hold the Verification of Stories 1.12 and 6.1 should carry (Open Question 1 of Story 19.21).

Open slots when this was written: 10 (five roles, a holder and a deputy each). Regenerate with `python3 testnet/scripts/monero_release_check.py slots`.

## 12. Sources

Read on 2026-12-11:

- Monero releases (v0.15.0.0, v0.16.0.0, v0.17.0.0, v0.18.0.0 and the list to v0.18.5.5): https://api.github.com/repos/monero-project/monero/releases
- Monero's hard-fork table: https://raw.githubusercontent.com/monero-project/monero/master/src/hardforks/hardforks.cpp; its history: https://api.github.com/repos/monero-project/monero/commits?path=src/hardforks/hardforks.cpp
- Monero pull request 10038: https://api.github.com/repos/monero-project/monero/pulls/10038
- P2Pool releases: https://api.github.com/repos/SChernykh/p2pool/releases
- In the tree: `testnet/results/story-19-21/lead-time.md`, `docs/decisions/decision-record.md` D-905 (question 4), D-912, D-914, D-919 item 8, `docs/consensus-register.md`, `docs/operations/merge-mining-beside-tari.md`, `docs/operations/incident-runbook.md`, `docs/security/launch-security.md`, `docs/decisions/ledger.md` (DW-448, DW-1070, DW-2062).
