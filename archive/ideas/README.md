# Ideas

373 ideas that AGC examined and did not adopt, adopted and later removed, or has left open. Each entry has the same parts: what it was, why it was not adopted, what is used instead, what would reopen it, and its sources.

**Looking for something to work on?** Start with [future ideas](future-ideas.md): open problems, with a first step for each.

| Topic | Entries |
|---|---|
| [Base chain and consensus](base-chain-and-consensus.md) | 55 |
| [City treasuries and payouts](city-treasury-and-payouts.md) | 47 |
| [Economy and issuance](economy-and-issuance.md) | 41 |
| [The Foundation and the element mechanisms](foundation-and-elements.md) | 33 |
| [Future ideas](future-ideas.md) | 30 |
| [Privacy and anonymity](privacy-and-anonymity.md) | 32 |
| [Proof systems and cryptography](proof-systems-and-cryptography.md) | 48 |
| [Scaling and transactions](scaling-and-transactions.md) | 56 |
| [Wallet and network](wallet-and-network.md) | 31 |

## What the statuses mean

| Status | Meaning |
|---|---|
| **Rejected** | Examined and refused. The entry says what would reopen it |
| **Not adopted** | Set aside without a formal refusal |
| **Superseded** | Used for a time, then replaced by something better |
| **Removed** | Built or specified, then taken out |
| **Retracted** | A claim or finding that turned out to be wrong |
| **Deferred** | Still possible, waiting for a stated condition |
| **Open research** | Nobody has the answer yet |

## Adding an entry

Use the next free number in the matching file and the same parts as its neighbours. Describe the idea fairly enough that its author would agree with the description. If an idea fails because of a weakness that still exists in AGC, report the weakness privately first ([`SECURITY.md`](../../SECURITY.md)).

## Full index

| Id | Idea | Status | Reason |
|---|---|---|---|
| [CON-1](base-chain-and-consensus.md#con-1-a-fork-of-monero-as-the-base-chain) | A fork of Monero as the base chain | Removed | Hiding the city among 15,000 cities inside each payment cost about 937 KB an output |
| [CON-2](base-chain-and-consensus.md#con-2-the-finding-that-changing-the-base-chain-offers-nothing) | The finding that changing the base chain offers nothing | Retracted | It compared replacement chains only and missed the value of a different proof system |
| [CON-3](base-chain-and-consensus.md#con-3-agc-as-a-program-on-aleo-written-in-leo) | AGC as a program on Aleo, written in Leo | Superseded | Every fee would be paid in Aleo's currency to Aleo's validators |
| [CON-4](base-chain-and-consensus.md#con-4-a-second-layer-on-aleo-operated-by-agc) | A second layer on Aleo operated by AGC | Rejected | Its operator would see every payment, and whoever holds the data could freeze users |
| [CON-5](base-chain-and-consensus.md#con-5-agc-as-a-contract-on-aztec) | AGC as a contract on Aztec | Not adopted | Alpha software, too slow for the target, and fees paid in another currency |
| [CON-6](base-chain-and-consensus.md#con-6-noir-alone-as-the-base) | Noir alone as the base | Rejected | Noir is a circuit language, not a chain |
| [CON-7](base-chain-and-consensus.md#con-7-writing-the-node-from-scratch) | Writing the node from scratch | Not adopted | About 53,000 lines would have to be rebuilt to reach what a fork already had |
| [CON-8](base-chain-and-consensus.md#con-8-forking-the-tari-commit-used-in-the-spike) | Forking the Tari commit used in the spike | Superseded | The next release already contained a merged security fix |
| [CON-9](base-chain-and-consensus.md#con-9-following-upstream-tari-continuously) | Following upstream Tari continuously | Rejected | Tari changes daily and AGC replaces its core rules; rebases must be deliberate |
| [CON-10](base-chain-and-consensus.md#con-10-taris-other-proof-of-work-algorithms) | Tari's other proof-of-work algorithms | Removed | AGC takes its security from merge-mining with Monero and needs one algorithm |
| [CON-11](base-chain-and-consensus.md#con-11-the-mimblewimble-transaction-model-inherited-from-tari) | The Mimblewimble transaction model inherited from Tari | Removed | AGC needs notes, nullifiers and a public city amount, which Mimblewimble does not provide |
| [CON-12](base-chain-and-consensus.md#con-12-taris-validator-node-and-template-layer) | Tari's validator-node and template layer | Removed | It serves Tari's own second layer, which AGC does not have |
| [CON-13](base-chain-and-consensus.md#con-13-validators-or-proof-of-stake-instead-of-proof-of-work) | Validators or proof of stake instead of proof of work | Rejected | They create identifiable, privileged holders and a stake that conflicts with demurrage |
| [CON-14](base-chain-and-consensus.md#con-14-standalone-proof-of-work) | Standalone proof of work | Rejected | A new chain alone would have little hashrate and be cheap to attack |
| [CON-15](base-chain-and-consensus.md#con-15-masternodes-and-chainlocks) | Masternodes and ChainLocks | Deferred | A collateral-backed class of nodes concentrates power and shelters coins from demurrage |
| [CON-16](base-chain-and-consensus.md#con-16-finality-by-voting-block-graphs-and-weak-blocks) | Finality by voting, block graphs and weak blocks | Not adopted | Each needs stake, a different chain model, or research-grade rules |
| [CON-17](base-chain-and-consensus.md#con-17-a-120-s-block-target) | A 120 s block target | Superseded | It doubled the wait for a first confirmation |
| [CON-18](base-chain-and-consensus.md#con-18-a-30-s-or-10-s-block-target) | A 30 s or 10 s block target | Rejected | Stale blocks cancel most of the gain and node cost doubles again |
| [CON-19](base-chain-and-consensus.md#con-19-the-assumption-that-merge-mining-ties-agcs-pace-to-moneros) | The assumption that merge-mining ties AGC's pace to Monero's | Retracted | Measurement showed AGC's difficulty responds only to AGC's own blocks |
| [CON-20](base-chain-and-consensus.md#con-20-tuning-the-target-so-the-mean-interval-is-exact) | Tuning the target so the mean interval is exact | Rejected | The drift is small, harmless to the arithmetic and close to a calendar month |
| [CON-21](base-chain-and-consensus.md#con-21-a-consensus-cap-on-the-size-of-p2pools-coinbase) | A consensus cap on the size of P2Pool's coinbase | Not adopted | A useful cap would shut out the small-miner pools AGC wants |
| [CON-22](base-chain-and-consensus.md#con-22-a-rewind-cap-of-720-blocks-after-the-move-to-60-s) | A rewind cap of 720 blocks after the move to 60 s | Rejected | It would have halved the protected time from a day to half a day |
| [CON-23](base-chain-and-consensus.md#con-23-no-rewind-cap-or-a-cap-with-no-recovery-path) | No rewind cap, or a cap with no recovery path | Rejected | One removes a safeguard; the other leaves operators without a remedy |
| [CON-24](base-chain-and-consensus.md#con-24-automatic-resynchronisation-past-the-rewind-cap) | Automatic resynchronisation past the rewind cap | Rejected | It would undo the protection the cap gives |
| [CON-25](base-chain-and-consensus.md#con-25-using-a-founder-checkpoint-to-move-a-node-to-another-chain) | Using a founder checkpoint to move a node to another chain | Rejected | A checkpoint may forbid leaving a chain, not order a node onto one |
| [CON-26](base-chain-and-consensus.md#con-26-moneros-checkpoint-model-unchanged) | Monero's checkpoint model unchanged | Rejected | It is warn-only by default and has no rule for ending |
| [CON-27](base-chain-and-consensus.md#con-27-other-rules-for-retiring-checkpoints) | Other rules for retiring checkpoints | Rejected | They could not be computed, could be reset, or had no deadline |
| [CON-28](base-chain-and-consensus.md#con-28-checkpoints-that-select-a-branch-or-may-only-name-old-blocks) | Checkpoints that select a branch, or may only name old blocks | Superseded | Limiting the power by block age did not price the abuse it was meant to stop |
| [CON-29](base-chain-and-consensus.md#con-29-a-checkpoint-as-a-block-list) | A checkpoint as a block list | Rejected | It would refuse valid blocks instead of restricting reorganisation |
| [CON-30](base-chain-and-consensus.md#con-30-an-opt-in-flag-to-enforce-retired-checkpoints-and-an-unverified-waiting-list) | An opt-in flag to enforce retired checkpoints, and an unverified waiting list | Removed | One was never usable; the other stored data before checking it |
| [CON-31](base-chain-and-consensus.md#con-31-a-minimum-chain-work-rule) | A minimum-chain-work rule | Deferred | No honest value can be set before real hashrate exists |
| [CON-32](base-chain-and-consensus.md#con-32-a-founder-multisig-or-a-second-key-in-consensus) | A founder multisig, or a second key in consensus | Superseded | The founder chose one key with a backup copy |
| [CON-33](base-chain-and-consensus.md#con-33-raising-the-difficulty-rules-solve-time-cap) | Raising the difficulty rule's solve-time cap | Not adopted | Faster recovery from a stop made blocks far too fast afterwards |
| [CON-34](base-chain-and-consensus.md#con-34-emergency-difficulty-cuts-and-late-block-discounts) | Emergency difficulty cuts and late-block discounts | Not adopted | None met every line of the simulation, and some depended on a stamp the miner chooses |
| [CON-35](base-chain-and-consensus.md#con-35-asert-difficulty-with-time-constants-of-30-min-1-h-and-4-h) | ASERT difficulty with time constants of 30 min, 1 h and 4 h | Not adopted | Accurate pace, but many extra blocks when mining power arrives suddenly |
| [CON-36](base-chain-and-consensus.md#con-36-asert-4-h-combined-with-the-1010-rise-cap) | ASERT 4 h combined with the 1.010 rise cap | Not adopted | It made the launch hour and sudden joins worse than the cap alone |
| [CON-37](base-chain-and-consensus.md#con-37-other-sizes-and-additions-to-the-difficulty-rise-cap) | Other sizes and additions to the difficulty rise cap | Not adopted | Looser caps failed lines, and a second bound was costly at launch |
| [CON-38](base-chain-and-consensus.md#con-38-other-limits-on-block-time-stamps-in-the-future) | Other limits on block time stamps in the future | Superseded | 240 s was the largest value tried that met the pace line |
| [CON-39](base-chain-and-consensus.md#con-39-a-lower-time-bound-to-stop-back-dating-after-a-gap) | A lower time bound to stop back-dating after a gap | Not adopted | Later nodes cannot tell a back-dated header from an honest one |
| [CON-40](base-chain-and-consensus.md#con-40-limiting-the-number-of-randomx-keys-in-a-window-of-blocks) | Limiting the number of RandomX keys in a window of blocks | Rejected | One miner could use up a shared allowance and exclude honest miners |
| [CON-41](base-chain-and-consensus.md#con-41-refusing-headers-from-a-guessed-monero-version) | Refusing headers from a guessed Monero version | Superseded | An unconfirmed number could have refused honest blocks |
| [CON-42](base-chain-and-consensus.md#con-42-a-private-agreement-with-a-large-mining-pool) | A private agreement with a large mining pool | Rejected | It would hand the pool most early coins, a premine in effect |
| [CON-43](base-chain-and-consensus.md#con-43-a-consensus-limit-on-each-pools-share-of-blocks) | A consensus limit on each pool's share of blocks | Rejected | A pool can appear as many identities |
| [CON-44](base-chain-and-consensus.md#con-44-launching-without-a-readiness-gate-in-secret-or-with-a-planned-restart) | Launching without a readiness gate, in secret, or with a planned restart | Rejected | Each weakens the claim that outsiders could mine from the start |
| [CON-45](base-chain-and-consensus.md#con-45-anchoring-the-genesis-to-a-bitcoin-block) | Anchoring the genesis to a Bitcoin block | Superseded | A Monero block serves the same purpose and AGC already depends on Monero |
| [CON-46](base-chain-and-consensus.md#con-46-a-rule-binding-the-first-block-to-a-launch-window) | A rule binding the first block to a launch window | Rejected | If no block arrived in the window, the chain could not start |
| [CON-47](base-chain-and-consensus.md#con-47-a-short-payout-address-for-p2pool-miners) | A short payout address for P2Pool miners | Rejected | A public short address cannot derive AGC's one-time keys |
| [CON-48](base-chain-and-consensus.md#con-48-the-claim-that-p2pool-shares-agc-rewards-among-its-miners) | The claim that P2Pool shares AGC rewards among its miners | Retracted | A run with the real software showed that it does not |
| [CON-49](base-chain-and-consensus.md#con-49-city-keys-that-can-never-be-replaced) | City keys that can never be replaced | Superseded | A lost or stolen key would have ended or endangered a city for ever |
| [CON-50](base-chain-and-consensus.md#con-50-other-designs-for-replacing-a-city-key) | Other designs for replacing a city key | Rejected | Each was slower in an emergency, easier to abuse, or harder to operate |
| [CON-51](base-chain-and-consensus.md#con-51-accepting-that-a-payment-could-be-valid-on-two-networks) | Accepting that a payment could be valid on two networks | Rejected | A distinguishing first leaf removes it at no cost in payment bytes |
| [CON-52](base-chain-and-consensus.md#con-52-earlier-designs-for-the-block-body-root) | Earlier designs for the block body root | Superseded | They left some block contents outside the header, or were more complex than needed |
| [CON-53](base-chain-and-consensus.md#con-53-taris-decreasing-coinbase-maturity) | Tari's decreasing coinbase maturity | Rejected | A falling maturity lets later blocks mature before earlier ones |
| [CON-54](base-chain-and-consensus.md#con-54-a-founder-power-to-delete-or-prune-other-peoples-transactions) | A founder power to delete or prune other people's transactions | Rejected | No party may remove data from other people's nodes |
| [CON-55](base-chain-and-consensus.md#con-55-a-deterministic-network-simulator) | A deterministic network simulator | Not adopted | The founder ruled it out when choosing small testing investments |
| [CT-1](city-treasury-and-payouts.md#ct-1-charging-demurrage-on-treasuries-and-paying-it-to-residents) | Charging demurrage on treasuries and paying it to residents | Rejected | The chain cannot know who lives in a city |
| [CT-2](city-treasury-and-payouts.md#ct-2-a-civic-pension-for-older-members) | A civic pension for older members | Rejected | Age is an identity claim, and payments per head invite recruitment schemes |
| [CT-3](city-treasury-and-payouts.md#ct-3-a-live-public-balance-that-changes-with-every-payout) | A live public balance that changes with every payout | Superseded | First refused because it reveals each payment; later accepted as unavoidable |
| [CT-4](city-treasury-and-payouts.md#ct-4-trusting-the-social-layer-to-publish-city-balances) | Trusting the social layer to publish city balances | Rejected | The figure people need for an audit would depend on the party being audited |
| [CT-5](city-treasury-and-payouts.md#ct-5-paying-the-three-oldest-pending-payouts-first) | Paying the three oldest pending payouts first | Rejected | It told observers who was in the batch |
| [CT-6](city-treasury-and-payouts.md#ct-6-holding-back-payouts-until-other-tasks-are-finished) | Holding back payouts until other tasks are finished | Rejected | It gave verifiers a reason to approve poor work |
| [CT-7](city-treasury-and-payouts.md#ct-7-a-hard-limit-on-one-citys-share-of-a-payout-batch) | A hard limit on one city's share of a payout batch | Rejected | It slowed honest cities and barely touched an attacker |
| [CT-8](city-treasury-and-payouts.md#ct-8-collecting-less-demurrage-for-a-city-whose-fund-is-full) | Collecting less demurrage for a city whose fund is full | Rejected | Everyone would name that city and pay nothing |
| [CT-9](city-treasury-and-payouts.md#ct-9-destroying-a-citys-excess-funds) | Destroying a city's excess funds | Not adopted | It contradicted the rule that no coins are destroyed |
| [CT-10](city-treasury-and-payouts.md#ct-10-giving-an-idle-citys-excess-to-active-cities) | Giving an idle city's excess to active cities | Rejected | Value raised by one city must never become another city's money |
| [CT-11](city-treasury-and-payouts.md#ct-11-publishing-what-a-city-receives-but-not-what-it-spends) | Publishing what a city receives but not what it spends | Superseded | A city cannot govern a fund whose balance it cannot see |
| [CT-13](city-treasury-and-payouts.md#ct-13-not-collecting-for-a-city-that-cannot-spend-yet) | Not collecting for a city that cannot spend yet | Rejected | Naming a dead city would have been a free exemption |
| [CT-14](city-treasury-and-payouts.md#ct-14-the-claim-that-people-would-abandon-small-cities-for-active-ones) | The claim that people would abandon small cities for active ones | Retracted | It confused where money goes with where a person may work |
| [CT-15](city-treasury-and-payouts.md#ct-15-the-claim-that-small-cities-were-pooled-for-privacy) | The claim that small cities were pooled for privacy | Retracted | The real reason was computing cost |
| [ARCH-3](city-treasury-and-payouts.md#arch-3-consensus-limits-on-changing-the-city-a-wallet-names) | Consensus limits on changing the city a wallet names | Rejected | The chain cannot tell a payment from a transfer to oneself |
| [ARCH-4](city-treasury-and-payouts.md#arch-4-five-ways-of-handling-the-payout-key) | Five ways of handling the payout key | Rejected | Each gave the platform or the public a power it must not have |
| [ARCH-8](city-treasury-and-payouts.md#arch-8-a-side-chain-recording-demurrage-paid-by-each-wallet) | A side chain recording demurrage paid by each wallet | Rejected | A wallet identifier would be the deanonymisation itself |
| [ARCH-10](city-treasury-and-payouts.md#arch-10-the-wallet-gives-its-payout-address-to-the-platform) | The wallet gives its payout address to the platform | Removed | Privacy depended on the operator keeping a promise |
| [ARCH-11](city-treasury-and-payouts.md#arch-11-the-claim-that-one-time-keys-alone-make-payouts-private) | The claim that one-time keys alone make payouts private | Retracted | True against chain observers, not against the platform |
| [SOC-1](city-treasury-and-payouts.md#soc-1-rewards-for-completion-that-run-through-verification) | Rewards for completion that run through verification | Rejected | A verifier waiting for payment would approve anything |
| [SOC-2](city-treasury-and-payouts.md#soc-2-a-public-list-of-rejected-membership-claims-with-reasons) | A public list of rejected membership claims, with reasons | Rejected | It would publish who was refused, and where they are |
| [PAY-1](city-treasury-and-payouts.md#pay-1-blind-signed-credentials-for-payouts) | Blind-signed credentials for payouts | Superseded | Replaced by a simpler scheme based on city keys |
| [PAY-2](city-treasury-and-payouts.md#pay-2-approval-on-the-chain-by-drawn-members-or-appointed-judges) | Approval on the chain by drawn members or appointed judges | Removed | The founder found it unnecessary, and changing judges was the largest operational risk |
| [PAY-3](city-treasury-and-payouts.md#pay-3-payouts-mixed-in-batches-and-streamed-over-days) | Payouts mixed in batches and streamed over days | Superseded | Built for hidden payments; the present design pays by public checkpoints |
| [PAY-4](city-treasury-and-payouts.md#pay-4-merging-the-funds-of-small-cities-with-their-neighbours) | Merging the funds of small cities with their neighbours | Superseded | Each city's value must stay its own |
| [PAY-5](city-treasury-and-payouts.md#pay-5-the-chain-asking-the-social-layer-whether-to-pay) | The chain asking the social layer whether to pay | Rejected | Nodes that receive different answers would build different chains |
| [PAY-6](city-treasury-and-payouts.md#pay-6-proving-a-checkpoint-by-sending-a-key-or-part-of-one) | Proving a checkpoint by sending a key, or part of one | Rejected | A key that is sent is no longer secret, and a partial key can be guessed |
| [PAY-7](city-treasury-and-payouts.md#pay-7-a-city-signature-for-every-checkpoint) | A city signature for every checkpoint | Rejected | If the city's site is seized, workers could not be paid for work in progress |
| [PAY-8](city-treasury-and-payouts.md#pay-8-other-ways-to-bind-the-person-who-is-paid) | Other ways to bind the person who is paid | Rejected | They cost more, or did not stop a miner who reads a waiting claim |
| [PAY-9](city-treasury-and-payouts.md#pay-9-one-shared-signing-key-for-all-cities) | One shared signing key for all cities | Rejected | One theft would reach every treasury |
| [PAY-10](city-treasury-and-payouts.md#pay-10-several-signers-for-each-citys-key) | Several signers for each city's key | Deferred | Not needed for the first version; hardware custody was chosen instead |
| [PAY-11](city-treasury-and-payouts.md#pay-11-other-rules-for-replacing-a-citys-key) | Other rules for replacing a city's key | Rejected | Slower recovery, or exceptions that cannot be checked |
| [PAY-12](city-treasury-and-payouts.md#pay-12-the-lowest-bid-wins-automatically) | The lowest bid wins automatically | Rejected | Anyone could win every task for almost nothing and never do the work |
| [PAY-13](city-treasury-and-payouts.md#pay-13-a-deposit-long-membership-or-a-task-limit-as-conditions-for-bidding) | A deposit, long membership or a task limit as conditions for bidding | Rejected | A deposit shuts out people who have no money yet |
| [PAY-14](city-treasury-and-payouts.md#pay-14-a-minimum-monthly-allowance-under-the-commitment-cap) | A minimum monthly allowance under the commitment cap | Removed | The founder chose one plain rule |
| [PAY-15](city-treasury-and-payouts.md#pay-15-saving-up-unused-monthly-allowance) | Saving up unused monthly allowance | Rejected | It would enlarge the biggest possible theft as much as the biggest task |
| [PAY-16](city-treasury-and-payouts.md#pay-16-setting-money-aside-only-when-it-is-claimed-or-paid) | Setting money aside only when it is claimed or paid | Superseded | Two awards could otherwise count on the same money |
| [PAY-17](city-treasury-and-payouts.md#pay-17-taking-back-or-cancelling-payments-off-the-chain) | Taking back or cancelling payments off the chain | Rejected | An off-chain decision cannot free reserved money, and clawback is a power to seize |
| [PAY-18](city-treasury-and-payouts.md#pay-18-paying-each-stage-as-a-separate-fixed-amount) | Paying each stage as a separate fixed amount | Superseded | Adding rounded parts loses value, and each stage would need its own replay protection |
| [PAY-19](city-treasury-and-payouts.md#pay-19-other-ways-to-pay-the-fee-of-a-citys-transactions) | Other ways to pay the fee of a city's transactions | Rejected | The miner had no reason to include an award, or the worker or signer had to pay |
| [PAY-20](city-treasury-and-payouts.md#pay-20-a-scheduled-sweep-to-expire-old-awards) | A scheduled sweep to expire old awards | Rejected | It would make every node do work that no user caused |
| [PAY-21](city-treasury-and-payouts.md#pay-21-looser-limits-on-awards) | Looser limits on awards | Rejected | Stored state could have grown to many gigabytes |
| [PAY-22](city-treasury-and-payouts.md#pay-22-treasuries-that-lose-value-with-time) | Treasuries that lose value with time | Rejected | A city holds no coins, so there is nothing to charge |
| [PAY-23](city-treasury-and-payouts.md#pay-23-removing-a-city-only-if-it-has-spent-nothing-for-a-whole-term) | Removing a city only if it has spent nothing for a whole term | Superseded | Replaced by a decision with a public reason |
| [PAY-24](city-treasury-and-payouts.md#pay-24-a-separate-social-layer-address-for-each-city) | A separate social-layer address for each city | Deferred | Three problems are unsolved, and it was postponed until after launch |
| [PAY-25](city-treasury-and-payouts.md#pay-25-one-fixed-city-per-wallet-or-a-choice-at-every-spend) | One fixed city per wallet, or a choice at every spend | Rejected | One forces extra wallets, the other makes every payment a decision |
| [PAY-26](city-treasury-and-payouts.md#pay-26-forbidding-holders-from-naming-a-city-they-control) | Forbidding holders from naming a city they control | Rejected | The chain does not know who controls a city |
| [ARCH-1](economy-and-issuance.md#arch-1-growth-bonus-for-a-record-inflow) | Growth bonus for a record inflow | Removed | Paid a large city 1,000 times more than a small one for the same relative growth |
| [ARCH-2](economy-and-issuance.md#arch-2-cumulative-inflow-milestones) | Cumulative inflow milestones | Removed | Needed vesting state and four tuned constants for at most 5,550,000 AGC a city |
| [ARCH-5](economy-and-issuance.md#arch-5-four-subsidies-that-need-to-count-people) | Four subsidies that need to count people | Rejected | The chain has no identity layer, so it cannot count people honestly |
| [ARCH-6](economy-and-issuance.md#arch-6-issuance-as-a-percentage-of-supply) | Issuance as a percentage of supply | Not adopted | It compounds without limit, and a fixed amount can still be raised later |
| [ECO-1](economy-and-issuance.md#eco-1-growth-peg-of-078--a-year-after-year-100) | Growth peg of 0.78 % a year after year 100 | Rejected | Compounds to 65.7 trillion AGC by year 1,000 and moves value from holders and cities to miners |
| [ARCH-7](economy-and-issuance.md#arch-7-bootstrap-subsidy-a-tenth-of-the-block-reward-redirected-to-cities) | Bootstrap subsidy: a tenth of the block reward redirected to cities | Removed | It took most from miners in the first years, when the chain is weakest |
| [ECO-2](economy-and-issuance.md#eco-2-eligibility-tests-for-receiving-the-city-mint) | Eligibility tests for receiving the city mint | Removed | At genesis no city could pass, so all of the money would have gone to miners |
| [ARCH-12](economy-and-issuance.md#arch-12-sharing-the-city-mint-by-lifetime-inflow-bands) | Sharing the city mint by lifetime-inflow bands | Rejected | It ranked cities by throughput |
| [PURP-1](economy-and-issuance.md#purp-1-not-creating-a-dormant-citys-share-at-all) | Not creating a dormant city's share at all | Superseded | First rejected as making supply unpredictable; later adopted in another form |
| [PURP-2](economy-and-issuance.md#purp-2-withholding-the-mint-until-a-city-has-a-member-quorum) | Withholding the mint until a city has a member quorum | Rejected | Consensus cannot read a membership count |
| [ECO-3](economy-and-issuance.md#eco-3-one-yearly-pot-divided-by-the-number-of-cities) | One yearly pot divided by the number of cities | Superseded | Every new city would have cut the income of all the others |
| [ECO-4](economy-and-issuance.md#eco-4-the-same-flat-deposit-for-every-city) | The same flat deposit for every city | Superseded | Replaced by five population zones |
| [ECO-5](economy-and-issuance.md#eco-5-zones-by-each-citys-own-population-on-34100-cities) | Zones by each city's own population, on 34,100 cities | Superseded | The source populations were uneven, and a later roster measured every city on one grid |
| [ECO-6](economy-and-issuance.md#eco-6-the-roster-of-28536-cities) | The roster of 28,536 cities | Superseded | 122 entries were duplicates or parts of another city |
| [BSC-3](economy-and-issuance.md#bsc-3-a-higher-population-floor-to-make-deposits-cheaper) | A higher population floor to make deposits cheaper | Rejected | It removed cities and still left 620 MB a transaction |
| [ECO-7](economy-and-issuance.md#eco-7-splitting-the-mint-between-countries-by-population-and-land-area) | Splitting the mint between countries by population and land area | Rejected | It moved money towards territory rather than people |
| [ECO-8](economy-and-issuance.md#eco-8-a-flat-9--cap-on-any-countrys-share) | A flat 9 % cap on any country's share | Superseded | Judged still unfair, because it looked at population alone |
| [ECO-9](economy-and-issuance.md#eco-9-other-zone-and-cap-rules-weighed-with-d-809) | Other zone and cap rules weighed with D-809 | Rejected | They used mixed sources, or raised small zones only by redistributing the capped excess |
| [ECO-10](economy-and-issuance.md#eco-10-other-country-adjustments-weighed-with-d-843) | Other country adjustments weighed with D-843 | Not adopted | One cut 187 of 210 countries and one blocked increases; no reason is recorded for the others |
| [ECO-11](economy-and-issuance.md#eco-11-correcting-or-updating-a-citys-zone-after-genesis) | Correcting or updating a city's zone after genesis | Rejected | Permanence was chosen over correctability |
| [ECO-12](economy-and-issuance.md#eco-12-a-rounded-monthly-deposit-rate) | A rounded monthly deposit rate | Rejected | It would lose a few base units for each city every year, forever |
| [ECO-13](economy-and-issuance.md#eco-13-creating-each-citys-deposit-as-coins-when-it-accrues) | Creating each city's deposit as coins when it accrues | Rejected | It would inflate supply for money no city has spent |
| [ECO-14](economy-and-issuance.md#eco-14-miners-paid-by-fees-only) | Miners paid by fees only | Superseded | No coin could have existed until a city's first payout |
| [ECO-15](economy-and-issuance.md#eco-15-premine-genesis-endowment-or-airdrop) | Premine, genesis endowment or airdrop | Rejected | It would break a fair launch, and an airdrop needs identity |
| [ECO-16](economy-and-issuance.md#eco-16-faster-emission-factors-20-and-21) | Faster emission: factors 20 and 21 | Superseded | They put more of the supply into the first years |
| [ECO-17](economy-and-issuance.md#eco-17-a-120-second-block-with-a-600-agc-tail) | A 120-second block with a 600 AGC tail | Superseded | A 60-second block halves the wait at the same yearly issuance |
| [ECO-18](economy-and-issuance.md#eco-18-twelve-decimal-places) | Twelve decimal places | Superseded | Ordinary balances would have been small fractions of a coin |
| [ECO-19](economy-and-issuance.md#eco-19-coins-that-expire) | Coins that expire | Superseded | Losing everything at a missed deadline was judged cruel |
| [ECO-20](economy-and-issuance.md#eco-20-a-yearly-loss-of-exactly-6-) | A yearly loss of exactly 6 % | Rejected | The rounder monthly step was preferred, and a second rate needs a second table |
| [ECO-21](economy-and-issuance.md#eco-21-a-floor-under-demurrage-at-half-of-face-value) | A floor under demurrage at half of face value | Not adopted | The adopted table decays to zero |
| [ECO-22](economy-and-issuance.md#eco-22-dormancy-surcharge-2--a-month-for-coins-left-untouched) | Dormancy surcharge: 2 % a month for coins left untouched | Removed | A rising rate pays people to send coins to themselves |
| [ECO-23](economy-and-issuance.md#eco-23-monthly-refresh-transactions) | Monthly refresh transactions | Removed | A billion wallets would need 386 transactions a second only to stand still |
| [ECO-24](economy-and-issuance.md#eco-24-computing-the-decay-factor-step-by-step-at-run-time) | Computing the decay factor step by step at run time | Superseded | The oldest coins would have cost most to settle, up to 7,909 steps |
| [ECO-25](economy-and-issuance.md#eco-25-a-faster-formula-for-the-decay-factor) | A faster formula for the decay factor | Rejected | It gives different numbers, and a different number is a fork |
| [ECO-26](economy-and-issuance.md#eco-26-floating-point-decay) | Floating-point decay | Rejected | Results differ between processors and compilers |
| [ECO-27](economy-and-issuance.md#eco-27-transaction-costs-paid-in-another-chains-coin) | Transaction costs paid in another chain's coin | Rejected | AGC users would have had to hold and pay a foreign currency |
| [ECO-28](economy-and-issuance.md#eco-28-a-block-width-fixed-at-the-maximum-or-raised-later-by-fork) | A block width fixed at the maximum, or raised later by fork | Rejected | One lets a miner impose storage on everyone; the other gives someone a valve on throughput |
| [ECO-29](economy-and-issuance.md#eco-29-charging-block-growth-against-the-block-reward) | Charging block growth against the block reward | Superseded | With a fixed fee per byte, no miner would ever have widened a block |
| [ECO-30](economy-and-issuance.md#eco-30-moneros-floating-minimum-fee) | Monero's floating minimum fee | Not adopted | A payment would have cost 0.16 to 2.34 AGC, most at launch |
| [ECO-31](economy-and-issuance.md#eco-31-letting-the-block-width-surge-50-or-10-times) | Letting the block width surge 50 or 10 times | Superseded | A smaller surge lowers the worst cost that can be put on a node |
| [ECO-32](economy-and-issuance.md#eco-32-refusing-any-fee-above-the-minimum) | Refusing any fee above the minimum | Rejected | A higher fee is the only way to ask for priority when blocks are full |
| [FDN-1](foundation-and-elements.md#fdn-1-air-draining-over-full-city-treasuries-to-miners) | Air: draining over-full city treasuries to miners | Removed | City funds must never shrink, and miners would have gained when cities did badly |
| [AIR-1](foundation-and-elements.md#air-1-a-rule-that-cities-must-spend-70--of-their-income) | A rule that cities must spend 70 % of their income | Rejected | It limits the speed of accumulation, never the amount |
| [AIR-2](foundation-and-elements.md#air-2-draining-every-city-including-those-that-cannot-spend) | Draining every city, including those that cannot spend | Rejected | It turns frozen money into confiscated money |
| [AIR-3](foundation-and-elements.md#air-3-treating-the-drains-pool-as-a-city) | Treating the drain's pool as a city | Rejected | It would have drawn a city's income and been run by twenty people |
| [AIR-4](foundation-and-elements.md#air-4-sending-drained-money-to-other-cities) | Sending drained money to other cities | Rejected | One city's money must not become another's |
| [FDN-2](foundation-and-elements.md#fdn-2-water-demurrage-from-newly-mined-coins-shared-by-all-cities) | Water: demurrage from newly mined coins shared by all cities | Superseded | It worked for about a month per coin, and choosing a city does the same job |
| [FDN-3](foundation-and-elements.md#fdn-3-earth-the-same-new-money-for-every-city) | Earth: the same new money for every city | Superseded | Replaced by amounts that depend on population |
| [EARTH-1](foundation-and-elements.md#earth-1-taking-back-an-inactive-citys-money-above-a-three-year-floor) | Taking back an inactive city's money above a three-year floor | Removed | It took money from communities that had not organised yet |
| [FND-1](foundation-and-elements.md#fnd-1-the-first-foundation) | The first Foundation | Removed | It died three times: its ledger, its funding rule, and then the whole |
| [FND-2](foundation-and-elements.md#fnd-2-lessons-kept-from-the-first-foundation) | Lessons kept from the first Foundation | Superseded | The mechanism went; its analysis still applies |
| [FND-3](foundation-and-elements.md#fnd-3-five-ways-of-sizing-the-first-foundation) | Five ways of sizing the first Foundation | Rejected | They were unbounded, tied to a removed subsidy, or too small |
| [FND-4](foundation-and-elements.md#fnd-4-doubling-the-miners-contribution-to-20--for-the-foundation) | Doubling the miners' contribution to 20 % for the Foundation | Rejected | It would have cost miners twice as much |
| [FND-5](foundation-and-elements.md#fnd-5-foundation-demurrage-paid-into-the-miners-pool) | Foundation demurrage paid into the miners' pool | Superseded | A compulsory yearly payout already limited the balance |
| [FDN-4](foundation-and-elements.md#fdn-4-fire-a-foundation-funded-with-50-million-agc-every-five-years) | Fire: a Foundation funded with 50 million AGC every five years | Superseded | Set aside with the move away from Monero, then replaced by a smaller yearly design |
| [FDN-5](foundation-and-elements.md#fdn-5-options-refused-inside-fire) | Options refused inside Fire | Rejected | Each added a key, a constant or a new target |
| [FDN-6](foundation-and-elements.md#fdn-6-a-compulsory-yearly-payout-of-70-) | A compulsory yearly payout of 70 % | Not adopted | It ended with the first Foundation and was never rejected itself |
| [FDN-7](foundation-and-elements.md#fdn-7-a-10-million-agc-base-with-gentler-payout-rules) | A 10 million AGC base with gentler payout rules | Superseded | Its balance would have kept growing for a thousand years |
| [FDN-8](foundation-and-elements.md#fdn-8-who-should-hold-the-first-foundations-keys) | Who should hold the first Foundation's keys | Superseded | Every arrangement traded loss of a key against its misuse |
| [FDN-9](foundation-and-elements.md#fdn-9-choosing-the-receiving-cities-at-random-each-month) | Choosing the receiving cities at random each month | Rejected | A miner could influence the draw |
| [FDN-10](foundation-and-elements.md#fdn-10-100-200-600-or-all-cities-a-month) | 100, 200, 600 or all cities a month | Superseded | 100 was too slow, and paying everyone gives dust |
| [FDN-11](foundation-and-elements.md#fdn-11-uneven-shares-by-zone-or-a-short-last-group) | Uneven shares: by zone, or a short last group | Rejected | Every selected city should receive the same |
| [FDN-12](foundation-and-elements.md#fdn-12-the-foundation-as-an-ordinary-private-holder) | The Foundation as an ordinary private holder | Rejected | The chain cannot take a share of a balance it cannot see |
| [FDN-13](foundation-and-elements.md#fdn-13-a-decay-of-exactly-6--a-year-for-the-foundation) | A decay of exactly 6 % a year for the Foundation | Rejected | The same rate applies to everyone |
| [FDN-14](foundation-and-elements.md#fdn-14-other-ways-to-fund-the-present-foundation) | Other ways to fund the present Foundation | Rejected | Miners keep their whole reward, and one simple rule is safer to freeze |
| [FDN-15](foundation-and-elements.md#fdn-15-several-signers-or-a-council-from-the-start) | Several signers, or a council, from the start | Deferred | The format allows it; the founder directs alone in the first version |
| [FDN-16](foundation-and-elements.md#fdn-16-a-monthly-or-yearly-limit-on-foundation-payments) | A monthly or yearly limit on Foundation payments | Rejected | The director's ability to pay for work should not be restricted |
| [FDN-17](foundation-and-elements.md#fdn-17-ending-the-city-deposits-after-100-years) | Ending the city deposits after 100 years | Superseded | Replaced by a decision every 25 years |
| [FDN-18](foundation-and-elements.md#fdn-18-ending-the-city-deposits-after-25-years) | Ending the city deposits after 25 years | Superseded | Adopted and replaced on the same day |
| [FDN-19](foundation-and-elements.md#fdn-19-term-decisions-that-are-final-at-once-or-announced-late) | Term decisions that are final at once, or announced late | Rejected | Cities need notice, and mistakes need a remedy |
| [FDN-20](foundation-and-elements.md#fdn-20-passing-a-removed-citys-monthly-share-to-someone-else) | Passing a removed city's monthly share to someone else | Rejected | The order of cities stays exactly as fixed at genesis |
| [FDN-21](foundation-and-elements.md#fdn-21-looser-limits-on-what-a-term-decision-may-set) | Looser limits on what a term decision may set | Rejected | A decision could have moved too much money to a few new cities |
| [FDN-22](foundation-and-elements.md#fdn-22-a-founders-power-to-delete-or-prune-transactions) | A founder's power to delete or prune transactions | Rejected | It would be a power of censorship, and spam cannot be told from use |
| [FDN-23](foundation-and-elements.md#fdn-23-names-taken-from-the-four-elements) | Names taken from the four elements | Superseded | Two mechanisms cannot carry a scheme of four names |
| [FUT-1](future-ideas.md#fut-1-asert-difficulty-rule-on-top-of-the-rise-cap) | ASERT difficulty rule on top of the rise cap | Deferred | Named successor to the current rule; failed three of six simulated tests |
| [FUT-2](future-ideas.md#fut-2-faster-confirmation-than-a-60-second-block) | Faster confirmation than a 60-second block | Open research | 60 s was frozen; the stale window that would justify less was never measured |
| [FUT-3](future-ideas.md#fut-3-relaying-double-spend-notices-for-unconfirmed-payments) | Relaying double-spend notices for unconfirmed payments | Open research | The wallet state exists; relaying proof of a conflict would be new work |
| [FUT-4](future-ideas.md#fut-4-note-tree-rollover) | Note-tree rollover | Deferred | Documented escape hatch; depth 40 lasts decades |
| [FUT-5](future-ideas.md#fut-5-one-input-many-output-payment) | One-input, many-output payment | Deferred | Candidate circuit for payroll and refunds; not scheduled |
| [FUT-6](future-ideas.md#fut-6-per-city-social-layer-pointers) | Per-city social-layer pointers | Deferred | A city could name its own social layer; three trust problems unsolved |
| [FUT-7](future-ideas.md#fut-7-dormant-quantum-emergency-spend-mode) | Dormant quantum emergency spend mode | Deferred | Rules written before genesis, to be built after it |
| [FUT-8](future-ideas.md#fut-8-hash-based-post-quantum-payment-or-migration-proof) | Hash-based post-quantum payment or migration proof | Open research | Two prototypes measured; both far too large for an ordinary block |
| [FUT-9](future-ideas.md#fut-9-hybrid-key-for-each-award) | Hybrid key for each award | Deferred | The short-lived award key stays classical until a stated threat level |
| [FUT-10](future-ideas.md#fut-10-a-smaller-or-stronger-payment-proof) | A smaller or stronger payment proof | Deferred | A replacement route exists; no better candidate has been measured |
| [FUT-11](future-ideas.md#fut-11-batch-verification-of-a-blocks-proofs) | Batch verification of a block's proofs | Deferred | Estimated 1.5 to 2 times faster; consensus-critical, so it waits for evidence |
| [FUT-12](future-ideas.md#fut-12-machine-checked-proofs-about-the-circuits) | Machine-checked proofs about the circuits | Open research | A Lean extractor for gnark exists; the circuits have not been put through it |
| [FUT-13](future-ideas.md#fut-13-payment-channels-for-everyday-payments) | Payment channels for everyday payments | Open research | Demurrage permits them; channel privacy and safety are unsolved |
| [FUT-14](future-ideas.md#fut-14-city-scoped-netting-pool) | City-scoped netting pool | Open research | A local settlement pool; custody unsolved and its first motive is gone |
| [FUT-15](future-ideas.md#fut-15-one-aggregated-proof-for-each-block) | One aggregated proof for each block | Open research | The only idea that shrinks download and verification together; not practical yet |
| [FUT-16](future-ideas.md#fut-16-snapshot-sync-and-a-proof-of-history) | Snapshot sync and a proof of history | Open research | A new node could skip replaying the chain; not needed for launch |
| [FUT-17](future-ideas.md#fut-17-lean-node) | Lean node | Deferred | Decided in principle, never built; saves about 95% of storage |
| [FUT-18](future-ideas.md#fut-18-bounding-the-nullifier-set) | Bounding the nullifier set | Open research | Grows for ever by 32 B a spent note; affordable for decades |
| [FUT-19](future-ideas.md#fut-19-wallet-that-checks-proof-of-work) | Wallet that checks proof of work | Deferred | A wallet trusts a node about work; three checking methods are costed |
| [FUT-20](future-ideas.md#fut-20-several-addresses-in-one-wallet) | Several addresses in one wallet | Deferred | Independent addresses can come at any time; spending them together needs a new circuit |
| [FUT-21](future-ideas.md#fut-21-cheaper-wallet-scanning) | Cheaper wallet scanning | Open research | Phones cope to about 10 million wallets, not 100 million |
| [FUT-22](future-ideas.md#fut-22-proving-on-budget-phones-iphones-and-in-the-background) | Proving on budget phones, iPhones and in the background | Open research | One mid-range Android phone measured; the rest is unknown |
| [FUT-23](future-ideas.md#fut-23-hiding-which-node-sent-a-payment) | Hiding which node sent a payment | Deferred | AGC gives no origin privacy; a stem phase was costed and not built |
| [FUT-24](future-ideas.md#fut-24-tor-transport) | Tor transport | Deferred | Removed from the default build until it can be done properly |
| [FUT-25](future-ideas.md#fut-25-announce-payments-before-sending-them) | Announce payments before sending them | Deferred | Nodes send every payment whole to every peer; the cheapest large saving |
| [FUT-26](future-ideas.md#fut-26-hardware-signing-for-authority-keys) | Hardware signing for authority keys | Deferred | Authority signing uses a sealed file on an offline machine today |
| [FUT-27](future-ideas.md#fut-27-trimming-inherited-code-before-the-consensus-audit) | Trimming inherited code before the consensus audit | Deferred | Less code in scope means a cheaper audit |
| [FUT-28](future-ideas.md#fut-28-funding-the-external-audits) | Funding the external audits | Open research | Mainnet requires outside audits; no funding is recorded |
| [FUT-29](future-ideas.md#fut-29-modelling-the-fee-market-with-honest-demand) | Modelling the fee market with honest demand | Open research | The attack cases are modelled; ordinary congestion is not |
| [FUT-30](future-ideas.md#fut-30-naming-a-limit-for-unspent-city-balances) | Naming a limit for unspent city balances | Open research | City balances never decay; no size is named at which that becomes a problem |
| [PRI-1](privacy-and-anonymity.md#pri-1-hiding-which-city-receives-a-holders-demurrage) | Hiding which city receives a holder's demurrage | Removed | About 7.2 GB a transaction in the prototype |
| [PRI-2](privacy-and-anonymity.md#pri-2-encrypted-or-committed-city-counters) | Encrypted or committed city counters | Rejected | Hidden amounts, a readable total and no secret holder: any two, never three |
| [PRI-3](privacy-and-anonymity.md#pri-3-blind-credentials-for-payouts) | Blind credentials for payouts | Superseded | Ended with the awards design, in which the payer knows the payee |
| [PRI-4](privacy-and-anonymity.md#pri-4-ring-signatures-with-city-aware-decoys) | Ring signatures with city-aware decoys | Superseded | A public city shrinks every ring; small towns could not form one |
| [PRI-5](privacy-and-anonymity.md#pri-5-mandatory-monthly-refresh-transactions) | Mandatory monthly refresh transactions | Removed | Upkeep for every holder, and a behavioural fingerprint |
| [PRI-6](privacy-and-anonymity.md#pri-6-publishing-the-age-of-the-spent-note) | Publishing the age of the spent note | Removed | The age and the amount owed together pin the note's amount |
| [PRI-7](privacy-and-anonymity.md#pri-7-letting-the-chain-age-before-people-use-it) | Letting the chain age before people use it | Superseded | Tied to the refresh design; made moot by zero upkeep |
| [PRI-8](privacy-and-anonymity.md#pri-8-a-city-payout-that-looks-like-an-ordinary-payment) | A city payout that looks like an ordinary payment | Rejected | The chain must know the key and blinding value to create the note |
| [PRI-9](privacy-and-anonymity.md#pri-9-the-claim-that-a-payout-cannot-be-followed-after-the-sweep) | The claim that a payout cannot be followed after the sweep | Retracted | In a model, 31 to 53% of payees were followed one payment further |
| [PRI-10](privacy-and-anonymity.md#pri-10-merging-or-paying-directly-from-a-payout-note) | Merging or paying directly from a payout note | Not adopted | Improves the modelled figure by only 1 to 10 points |
| [PRI-11](privacy-and-anonymity.md#pri-11-changing-the-coinbase-stamp-so-mined-coins-can-be-swept-at-once) | Changing the coinbase stamp so mined coins can be swept at once | Rejected | The sweep it enables is followed one payment later anyway |
| [PRI-12](privacy-and-anonymity.md#pri-12-marking-the-change-output) | Marking the change output | Removed | It told every observer which output returned to the payer |
| [PRI-13](privacy-and-anonymity.md#pri-13-sending-change-to-a-separate-key) | Sending change to a separate key | Not adopted | Change could not be spent together with the wallet's other notes |
| [PRI-14](privacy-and-anonymity.md#pri-14-several-addresses-for-one-wallet) | Several addresses for one wallet | Deferred | Little gain at launch; coins would split by address |
| [PRI-15](privacy-and-anonymity.md#pri-15-hiding-a-payments-origin-with-a-relay-stem-phase-dandelion) | Hiding a payment's origin with a relay stem phase (Dandelion++) | Not adopted | Not built; AGC gives no origin privacy |
| [PRI-16](privacy-and-anonymity.md#pri-16-tor-in-the-default-node-build) | Tor in the default node build | Removed | Never tested, and it looked private while it was not |
| [PRI-17](privacy-and-anonymity.md#pri-17-building-every-payment-with-two-inputs) | Building every payment with two inputs | Deferred | Hides one fact at a cost to every payment |
| [PRI-18](privacy-and-anonymity.md#pri-18-spending-freshly-received-notes-first) | Spending freshly received notes first | Not adopted | It announces that the note arrived this month |
| [PRI-19](privacy-and-anonymity.md#pri-19-refusing-fees-above-the-minimum) | Refusing fees above the minimum | Rejected | Fees above the floor are the only way to get priority |
| [PRI-20](privacy-and-anonymity.md#pri-20-fetching-only-the-ciphertexts-that-match-a-wallets-tag) | Fetching only the ciphertexts that match a wallet's tag | Superseded | The requests show a node which outputs may be the wallet's |
| [PRI-21](privacy-and-anonymity.md#pri-21-giving-a-scanning-server-the-wallets-viewing-key) | Giving a scanning server the wallet's viewing key | Rejected | The server would see every payment received |
| [PRI-22](privacy-and-anonymity.md#pri-22-a-fully-public-payment) | A fully public payment | Rejected | The founder ruled that privacy stays |
| [ATP-1](privacy-and-anonymity.md#atp-1-rounding-the-published-demurrage-amount) | Rounding the published demurrage amount | Rejected | Bands that hide wealth cost holders far too much |
| [ATP-2](privacy-and-anonymity.md#atp-2-a-key-holder-who-can-open-a-citys-total) | A key holder who can open a city's total | Rejected | A holder can be compelled, and can lie about totals |
| [ATP-3](privacy-and-anonymity.md#atp-3-not-publishing-a-citys-total) | Not publishing a city's total | Rejected | A city cannot plan with a fund nobody can see |
| [ARCH-9](privacy-and-anonymity.md#arch-9-a-demurrage-history-that-consensus-verifies) | A demurrage history that consensus verifies | Rejected | Proving a full history links all of a person's outputs |
| [BSC-2](privacy-and-anonymity.md#bsc-2-paying-demurrage-to-a-citys-stealth-address) | Paying demurrage to a city's stealth address | Rejected | Someone must hold a view key for every city |
| [CT-12](privacy-and-anonymity.md#ct-12-two-ways-to-attribute-a-payout-to-a-city) | Two ways to attribute a payout to a city | Not adopted | Batching all cities' payouts made the choice unnecessary |
| [FCMP-1](privacy-and-anonymity.md#fcmp-1-launching-with-full-chain-membership-proofs-fcmp) | Launching with full-chain membership proofs (FCMP++) | Rejected | Not live or audited on Monero at the time |
| [FCMP-2](privacy-and-anonymity.md#fcmp-2-dummy-outputs-to-enlarge-a-young-anonymity-set) | Dummy outputs to enlarge a young anonymity set | Rejected | Demurrage makes dummies recognisable |
| [FCMP-3](privacy-and-anonymity.md#fcmp-3-encouraging-users-to-churn) | Encouraging users to churn | Rejected | More of a behaviour already rated as a fingerprint |
| [FCMP-4](privacy-and-anonymity.md#fcmp-4-automatic-churning-of-dummy-outputs-by-the-protocol) | Automatic churning of dummy outputs by the protocol | Rejected | Somebody must hold the dummies' keys, or everyone can recognise them |
| [CRY-1](proof-systems-and-cryptography.md#cry-1-the-noir-ultrahonk-and-barretenberg-proof-stack) | The Noir, UltraHonk and Barretenberg proof stack | Removed | Payments of 6,920 B; PLONK gives 512 B proofs on the same trusted setup |
| [CRY-2](proof-systems-and-cryptography.md#cry-2-the-poseidon2-proof-transcript) | The Poseidon2 proof transcript | Superseded | 14,656 B proof, padded for recursion that AGC never uses |
| [CRY-3](proof-systems-and-cryptography.md#cry-3-the-keccak-proof-transcript-for-ultrahonk) | The Keccak proof transcript for UltraHonk | Superseded | Cut the proof to 8,000 B, then ended with the UltraHonk stack |
| [CRY-4](proof-systems-and-cryptography.md#cry-4-patching-barretenbergs-fixed-proof-size-constant) | Patching Barretenberg's fixed proof-size constant | Not adopted | A private fork of the prover was not needed once Keccak was chosen |
| [CRY-5](proof-systems-and-cryptography.md#cry-5-compressed-points-and-an-omitted-pairing-object-for-ultrahonk-proofs) | Compressed points and an omitted pairing object for UltraHonk proofs | Superseded | Reached 6,528 B on the wire; the codec ended with the stack |
| [CRY-6](proof-systems-and-cryptography.md#cry-6-ultraplonk-as-a-small-proof-fallback) | UltraPlonk as a small-proof fallback | Rejected | 2,144 B proof, but removed from the maintained toolchain |
| [CRY-7](proof-systems-and-cryptography.md#cry-7-an-ipa-or-stark-proof-with-no-trusted-setup) | An IPA or STARK proof with no trusted setup | Rejected | 15,360 B and about 12 times slower to verify, or larger still |
| [CRY-8](proof-systems-and-cryptography.md#cry-8-groth16) | Groth16 | Rejected | Smallest proof, but needs a trusted ceremony for every circuit |
| [CRY-9](proof-systems-and-cryptography.md#cry-9-recursive-aggregation-one-proof-per-block) | Recursive aggregation: one proof per block | Rejected | About 29,400 cores at 350 transactions a second, with no bandwidth saved in relay |
| [CRY-10](proof-systems-and-cryptography.md#cry-10-a-batcher-that-re-proves-everyones-payments) | A batcher that re-proves everyone's payments | Not adopted | Cheap to run, but the batcher sees every payment |
| [CRY-11](proof-systems-and-cryptography.md#cry-11-folding-schemes-nova-hypernova-protogalaxy-chonk) | Folding schemes (Nova, HyperNova, ProtoGalaxy, Chonk) | Rejected | The party that folds holds the payments' private data |
| [CRY-12](proof-systems-and-cryptography.md#cry-12-proof-variants-without-zero-knowledge) | Proof variants without zero knowledge | Rejected | Smaller, but may leak private inputs |
| [CRY-13](proof-systems-and-cryptography.md#cry-13-halo2-kzg-fflonk-and-a-noir-to-gnark-route) | halo2-KZG, fflonk, and a Noir-to-gnark route | Not adopted | Unmeasured, larger, or without a maintained tool |
| [CRY-14](proof-systems-and-cryptography.md#cry-14-byte-trims-to-keep-ultrahonk) | Byte trims to keep UltraHonk | Not adopted | An estimated 21% saving, made moot by PLONK |
| [CRY-15](proof-systems-and-cryptography.md#cry-15-bls12-381-in-place-of-bn254) | BLS12-381 in place of BN254 | Not adopted | More security margin, but larger points; not measured |
| [CRY-16](proof-systems-and-cryptography.md#cry-16-calling-the-go-verifier-or-a-third-party-rust-verifier-from-the-node) | Calling the Go verifier, or a third-party Rust verifier, from the node | Not adopted | No Go in consensus code; the existing Rust crate failed on current proofs |
| [CRY-17](proof-systems-and-cryptography.md#cry-17-one-combined-circuit-for-all-payments) | One combined circuit for all payments | Not adopted | Would double proving time for every payment |
| [CRY-18](proof-systems-and-cryptography.md#cry-18-a-proof-version-byte-in-every-payment) | A proof-version byte in every payment | Not adopted | A version byte does not solve the problem; the body list is the version |
| [CRY-19](proof-systems-and-cryptography.md#cry-19-ending-support-for-a-sound-proof-version-after-a-migration) | Ending support for a sound proof version after a migration | Rejected | Closing a pool confiscates the coins in it |
| [CRY-20](proof-systems-and-cryptography.md#cry-20-gnarks-default-blinding-mode) | gnark's default blinding mode | Superseded | Nine blinding scalars against eleven observable values |
| [CRY-21](proof-systems-and-cryptography.md#cry-21-proving-the-note-encryption-inside-the-circuit) | Proving the note encryption inside the circuit | Rejected | AES-128 costs about 42 times the whole payment circuit |
| [CRY-22](proof-systems-and-cryptography.md#cry-22-folding-ciphertext-digests-into-the-note-commitments) | Folding ciphertext digests into the note commitments | Rejected | Makes a note's identity depend on its encryption |
| [CRY-23](proof-systems-and-cryptography.md#cry-23-the-first-note-encryption-format-aead-tag-memo-and-a-32-byte-tag-field) | The first note-encryption format: AEAD tag, memo and a 32-byte tag field | Superseded | 120 B an output, most of it not needed |
| [CRY-24](proof-systems-and-cryptography.md#cry-24-a-fresh-elliptic-curve-key-exchange-in-every-payment) | A fresh elliptic-curve key exchange in every payment | Superseded | A future quantum computer could read every past payment |
| [CRY-25](proof-systems-and-cryptography.md#cry-25-a-post-quantum-ciphertext-on-every-payment-or-ml-kem-alone) | A post-quantum ciphertext on every payment, or ML-KEM alone | Rejected | About 768 B more for each payment; one young assumption |
| [CRY-26](proof-systems-and-cryptography.md#cry-26-a-one-byte-tag-for-the-change-output) | A one-byte tag for the change output | Superseded | Different tag widths show which output is the change |
| [CRY-27](proof-systems-and-cryptography.md#cry-27-a-handshake-trailer-outside-the-proof-with-seed-derived-randomness) | A handshake trailer outside the proof, with seed-derived randomness | Superseded | A relay could have altered an unbound trailer |
| [CRY-28](proof-systems-and-cryptography.md#cry-28-the-claim-that-a-view-tag-makes-scanning-256-times-cheaper) | The claim that a view tag makes scanning 256 times cheaper | Retracted | Measured saving was about 1% of CPU time |
| [CRY-29](proof-systems-and-cryptography.md#cry-29-an-uncompressed-ephemeral-key) | An uncompressed ephemeral key | Rejected | Saves about 11% of scan CPU for 32 B more an output |
| [CRY-30](proof-systems-and-cryptography.md#cry-30-x25519-for-note-encryption) | X25519 for note encryption | Not adopted | Faster outside a circuit, but not native to the proof field |
| [CRY-31](proof-systems-and-cryptography.md#cry-31-oblivious-message-retrieval-and-fuzzy-message-detection) | Oblivious message retrieval and fuzzy message detection | Rejected | Too costly for one; the other tells a server too much |
| [CRY-32](proof-systems-and-cryptography.md#cry-32-ml-dsa-and-other-signature-choices-for-authority-keys) | ML-DSA and other signature choices for authority keys | Not adopted | ML-DSA's public key would make the city table about 37 MB |
| [CRY-33](proof-systems-and-cryptography.md#cry-33-a-hybrid-key-for-each-individual-award) | A hybrid key for each individual award | Deferred | Short-lived keys; waits for a public quantum estimate |
| [CRY-34](proof-systems-and-cryptography.md#cry-34-a-post-quantum-proof-for-payments-or-migration) | A post-quantum proof for payments or migration | Deferred | The smallest candidates measured 67 KB and about 324 KB |
| [CRY-35](proof-systems-and-cryptography.md#cry-35-a-quantum-emergency-mode-built-before-genesis) | A quantum emergency mode built before genesis | Deferred | Rules written now; built only after genesis |
| [CRY-36](proof-systems-and-cryptography.md#cry-36-the-claim-that-counterfeits-minted-by-a-break-are-detectable) | The claim that counterfeits minted by a break are detectable | Retracted | Hidden amounts hide the forgery; only a crossing bounds it |
| [CRY-37](proof-systems-and-cryptography.md#cry-37-a-switch-that-halts-payments-if-the-proof-system-breaks) | A switch that halts payments if the proof system breaks | Rejected | One key could then stop every payment |
| [CRY-38](proof-systems-and-cryptography.md#cry-38-a-nullifier-that-does-not-bind-the-notes-blinding-value) | A nullifier that does not bind the note's blinding value | Superseded | A revealed wallet key would have exposed past spends |
| [CRY-39](proof-systems-and-cryptography.md#cry-39-sha-256-for-the-award-checkpoint-chain) | SHA-256 for the award checkpoint chain | Superseded | It contradicted an earlier decision and added a primitive |
| [CRY-40](proof-systems-and-cryptography.md#cry-40-a-note-tree-of-depth-32) | A note tree of depth 32 | Superseded | Would fill in about 64 days at a billion wallets |
| [CRY-41](proof-systems-and-cryptography.md#cry-41-a-ternary-tree-or-a-lookup-argument-for-the-demurrage-table) | A ternary tree or a lookup argument for the demurrage table | Not adopted | More hashing than the binary tree; the lookup needs a commitment |
| [CRY-42](proof-systems-and-cryptography.md#cry-42-further-trims-of-note-fields) | Further trims of note fields | Not adopted | Small savings against permanent hiding or reorganisation safety |
| [CRY-43](proof-systems-and-cryptography.md#cry-43-monero-era-a-linear-membership-proof-for-the-city-tag) | Monero era: a linear membership proof for the city tag | Removed | 937 KB and 1.8 s for each output |
| [CRY-44](proof-systems-and-cryptography.md#cry-44-monero-era-the-oblivious-treasury-deposit) | Monero era: the oblivious treasury deposit | Removed | About 7.2 GB and hours of verification for each transaction |
| [CRY-45](proof-systems-and-cryptography.md#cry-45-monero-era-a-logarithmic-one-of-many-proof) | Monero era: a logarithmic one-of-many proof | Superseded | Shrinks the proof but leaves 480 KB of state updates |
| [CRY-46](proof-systems-and-cryptography.md#cry-46-monero-era-window-batched-deposits-with-one-generator-per-city) | Monero era: window-batched deposits with one generator per city | Superseded | Nobody can open the batch total without a secret holder |
| [CRY-47](proof-systems-and-cryptography.md#cry-47-monero-era-the-ring-based-demurrage-spend-proof) | Monero era: the ring-based demurrage spend proof | Superseded | Ended with the Monero base; its security proof was never settled |
| [ARCH-13](proof-systems-and-cryptography.md#arch-13-the-integer-decay-loop-proved-in-an-arithmetic-circuit) | The integer decay loop proved in an arithmetic circuit | Rejected | About 35% of capacity to remove an error of at most 12 nano-AGC |
| [BSC-1](scaling-and-transactions.md#bsc-1-a-compressed-fixed-width-city-index) | A compressed fixed-width city index | Rejected | It saves zero bytes, because the cost was a proof over all cities |
| [BSC-4](scaling-and-transactions.md#bsc-4-hiding-the-destination-city-and-the-long-delay-before-giving-it-up) | Hiding the destination city, and the long delay before giving it up | Superseded | Publishing the city reduced a transaction from gigabytes to about 2.46 KB |
| [BSC-5](scaling-and-transactions.md#bsc-5-a-plain-city-tag-on-every-output) | A plain city tag on every output | Rejected | It weakened ring signatures to save about 200 bytes |
| [BSC-6](scaling-and-transactions.md#bsc-6-separate-classes-for-demurrage-settlements-and-payments) | Separate classes for demurrage settlements and payments | Rejected | It would have moved private payments into the smaller crowd |
| [SCA-1](scaling-and-transactions.md#sca-1-a-logarithmic-size-proof-that-a-deposit-goes-to-one-of-the-cities) | A logarithmic-size proof that a deposit goes to one of the cities | Superseded | It removed one large term and left a transaction of about 494 KB |
| [SCA-2](scaling-and-transactions.md#sca-2-settling-hidden-city-deposits-in-batches-by-window) | Settling hidden city deposits in batches by window | Superseded | Nobody could be found to open the city totals without a new trusted holder |
| [SCA-3](scaling-and-transactions.md#sca-3-a-fixed-large-block-size-from-the-first-block) | A fixed large block size from the first block | Rejected | A miner could fill its own blocks at no net cost and burden every node |
| [SCA-4](scaling-and-transactions.md#sca-4-a-small-launch-limit-raised-later-by-hard-fork) | A small launch limit raised later by hard fork | Rejected | Whoever schedules the fork would control the chain's throughput |
| [SCA-5](scaling-and-transactions.md#sca-5-moneros-block-size-rule-copied-without-change) | Monero's block-size rule copied without change | Superseded | With an empty history, a majority miner could reach the ceiling on the first day |
| [SCA-6](scaling-and-transactions.md#sca-6-surge-factors-of-50-and-10) | Surge factors of 50 and 10 | Superseded | A factor of 3 limits how far a majority can widen blocks quickly |
| [SCA-7](scaling-and-transactions.md#sca-7-a-shorter-long-term-window-or-a-tighter-clamp) | A shorter long-term window, or a tighter clamp | Not adopted | One let blocks grow too fast; the other could not serve real growth |
| [SCA-8](scaling-and-transactions.md#sca-8-charging-the-block-size-penalty-against-the-block-reward) | Charging the block-size penalty against the block reward | Superseded | With a fixed low fee, no rational miner would ever have widened a block |
| [SCA-9](scaling-and-transactions.md#sca-9-a-reward-penalty-measured-against-the-long-term-median) | A reward penalty measured against the long-term median | Not adopted | It would price holding wide blocks but alter the validity and reward rules |
| [SCA-10](scaling-and-transactions.md#sca-10-a-floating-or-much-higher-fee-floor) | A floating or much higher fee floor | Not adopted | It would have made a payment cost 0.16 to 2.3 AGC |
| [SCA-11](scaling-and-transactions.md#sca-11-other-settings-of-the-price-per-byte) | Other settings of the price per byte | Not adopted | Ten percent was the chosen balance between low fees and the cost of spam |
| [SCA-12](scaling-and-transactions.md#sca-12-lowering-fees-because-payments-became-smaller) | Lowering fees because payments became smaller | Not adopted | The saving was assigned to node operators |
| [SCA-13](scaling-and-transactions.md#sca-13-higher-block-size-ceilings) | Higher block-size ceilings | Not adopted | The ceiling follows the payment size and block time, and larger limits raise the worst case |
| [SCA-14](scaling-and-transactions.md#sca-14-halving-the-penalty-free-floor-with-the-block-time) | Halving the penalty-free floor with the block time | Rejected | Half the floor would not hold the space reserved for city payouts |
| [SCA-15](scaling-and-transactions.md#sca-15-a-limit-on-payments-per-wallet) | A limit on payments per wallet | Rejected | The chain cannot see wallets, and enforcing it would need identification |
| [SCA-16](scaling-and-transactions.md#sca-16-fees-weighted-by-permanent-state) | Fees weighted by permanent state | Not adopted | It changes who pays, not how much is stored |
| [SCA-17](scaling-and-transactions.md#sca-17-a-note-tree-of-depth-32) | A note tree of depth 32 | Superseded | It would fill in about 64 days at one billion wallets paying monthly |
| [SCA-18](scaling-and-transactions.md#sca-18-a-note-tree-deeper-than-40-levels) | A note tree deeper than 40 levels | Not adopted | Other limits bind before a tree of depth 40 is full |
| [SCA-19](scaling-and-transactions.md#sca-19-rolling-over-to-a-second-note-tree) | Rolling over to a second note tree | Deferred | Depth 40 makes it unnecessary for decades |
| [SCA-20](scaling-and-transactions.md#sca-20-updating-the-note-tree-once-per-block) | Updating the note tree once per block | Deferred | It matters only at loads far above the first release |
| [SCA-21](scaling-and-transactions.md#sca-21-validators-that-hold-no-nullifier-set) | Validators that hold no nullifier set | Rejected | Every payment would grow by 576 to 680 bytes |
| [SCA-22](scaling-and-transactions.md#sca-22-expiry-of-old-notes-to-bound-the-nullifier-set) | Expiry of old notes to bound the nullifier set | Rejected | It would confiscate money that still has more than half its value after ten years |
| [SCA-23](scaling-and-transactions.md#sca-23-storing-only-half-of-each-nullifier) | Storing only half of each nullifier | Deferred | It halves one table and can be added later by soft fork |
| [SCA-24](scaling-and-transactions.md#sca-24-cryptographic-accumulators-for-spent-or-unspent-notes) | Cryptographic accumulators for spent or unspent notes | Rejected | They need new cryptography, and an unspent-set version reveals which note was spent |
| [SCA-25](scaling-and-transactions.md#sca-25-nullifiers-that-change-each-epoch-after-zcash-tachyon) | Nullifiers that change each epoch, after Zcash Tachyon | Deferred | It needs recursive proofs that AGC does not have |
| [SCA-26](scaling-and-transactions.md#sca-26-a-frozen-snapshot-of-the-nullifier-set-for-each-epoch) | A frozen snapshot of the nullifier set for each epoch | Retracted | Old notes would have carried proofs that grow with age |
| [SCA-27](scaling-and-transactions.md#sca-27-dividing-the-nullifier-set-among-nodes) | Dividing the nullifier set among nodes | Rejected | Each node would have to trust others or receive larger payments |
| [SCA-28](scaling-and-transactions.md#sca-28-one-proof-for-a-whole-block) | One proof for a whole block | Deferred | The provers examined were too slow, or had to see users' secrets |
| [SCA-29](scaling-and-transactions.md#sca-29-checking-a-blocks-proofs-together-in-one-batch) | Checking a block's proofs together in one batch | Deferred | A faulty batch check could split the network, for a modest estimated gain |
| [SCA-30](scaling-and-transactions.md#sca-30-joining-from-a-snapshot-of-the-state) | Joining from a snapshot of the state | Deferred | It is not needed at launch, and a trustless form needs another commitment |
| [SCA-31](scaling-and-transactions.md#sca-31-a-lean-node) | A lean node | Deferred | Decided in principle, but its user would need another node's help to spend |
| [SCA-32](scaling-and-transactions.md#sca-32-announcing-payments-before-sending-them) | Announcing payments before sending them | Deferred | Sending whole payments is acceptable at early loads |
| [SCA-33](scaling-and-transactions.md#sca-33-reusing-taris-compact-block-relay) | Reusing Tari's compact block relay | Rejected | Its messages identify payments by a part AGC payments do not have |
| [SCA-34](scaling-and-transactions.md#sca-34-nullifiers-or-6-byte-values-as-short-payment-identifiers) | Nullifiers or 6-byte values as short payment identifiers | Superseded | One did not bind the proof; the other left too little room for collisions |
| [SCA-35](scaling-and-transactions.md#sca-35-learning-of-new-blocks-by-polling-or-by-a-second-gossip-system) | Learning of new blocks by polling, or by a second gossip system | Superseded | Polling was slow, and a second transport was unnecessary |
| [SCA-36](scaling-and-transactions.md#sca-36-raising-the-message-limit-to-carry-very-large-blocks) | Raising the message limit to carry very large blocks | Not adopted | Pieces keep memory use bounded; one larger message does not |
| [SCA-37](scaling-and-transactions.md#sca-37-pruning-to-the-100-block-root-window) | Pruning to the 100-block root window | Rejected | A pruned node could not have recovered from a refused reorganisation |
| [SCA-38](scaling-and-transactions.md#sca-38-other-pruning-policies) | Other pruning policies | Not adopted | Home nodes prune by default, by free choice, and archives are counted |
| [SCA-39](scaling-and-transactions.md#sca-39-deleting-old-blocks-altogether) | Deleting old blocks altogether | Deferred | New nodes would have to trust a published hash or find an archive |
| [SCA-40](scaling-and-transactions.md#sca-40-adding-a-second-input-to-every-payment) | Adding a second input to every payment | Rejected | Every payment would have paid for an uncommon need |
| [SCA-41](scaling-and-transactions.md#sca-41-leaving-notes-unable-to-merge) | Leaving notes unable to merge | Superseded | Holders could have enough money and still be unable to pay |
| [SCA-42](scaling-and-transactions.md#sca-42-one-payment-with-many-recipients) | One payment with many recipients | Deferred | It needs another circuit and review, and is not needed for launch |
| [SCA-43](scaling-and-transactions.md#sca-43-a-monthly-refresh-transaction-for-every-note) | A monthly refresh transaction for every note | Removed | It would have been most of the chain's traffic |
| [L2-1](scaling-and-transactions.md#l2-1-payment-channels) | Payment channels | Deferred | First thought impossible, later found compatible with flat demurrage; privacy is unsolved |
| [L2-2](scaling-and-transactions.md#l2-2-a-rollup) | A rollup | Deferred | It needs a new consensus construct and an operator |
| [L2-3](scaling-and-transactions.md#l2-3-a-federated-sidechain) | A federated sidechain | Rejected | It relies on named parties who hold the coins |
| [L2-4](scaling-and-transactions.md#l2-4-a-pool-for-each-city-that-settles-net-to-the-chain) | A pool for each city that settles net to the chain | Superseded | The upkeep it was designed to share no longer exists |
| [L2-5](scaling-and-transactions.md#l2-5-a-forced-return-from-the-second-layer) | A forced return from the second layer | Superseded | No acceptable action existed when the deadline passed |
| [L2-6](scaling-and-transactions.md#l2-6-sending-second-layer-demurrage-to-miners) | Sending second-layer demurrage to miners | Rejected | The more a city used the layer, the less income it would receive |
| [L2-7](scaling-and-transactions.md#l2-7-using-the-epoch-boundary-as-the-settlement-deadline) | Using the epoch boundary as the settlement deadline | Superseded | It supported the city pool, which lost its purpose |
| [L2-8](scaling-and-transactions.md#l2-8-an-entry-epoch-for-each-balance-in-a-pool) | An entry epoch for each balance in a pool | Superseded | It answered how to divide a pool's demurrage, not who holds the money |
| [L2-9](scaling-and-transactions.md#l2-9-a-published-commitment-to-a-pools-balances) | A published commitment to a pool's balances | Superseded | It makes theft detectable but not impossible |
| [WAL-1](wallet-and-network.md#wal-1-taris-wallet) | Tari's wallet | Removed | It is built for a different transaction model |
| [WAL-2](wallet-and-network.md#wal-2-a-wallet-that-checks-every-header-and-its-proof-of-work) | A wallet that checks every header and its proof of work | Deferred | Too much data, time and duplicated consensus code for a phone |
| [WAL-3](wallet-and-network.md#wal-3-checking-a-random-sample-of-headers) | Checking a random sample of headers | Deferred | A sample does not show total work or reliably find a short false ending |
| [WAL-4](wallet-and-network.md#wal-4-checking-work-only-after-a-founder-checkpoint) | Checking work only after a founder checkpoint | Deferred | The checkpoint half is built; the work check is not |
| [WAL-5](wallet-and-network.md#wal-5-an-inclusion-proof-as-sufficient-evidence-of-payment) | An inclusion proof as sufficient evidence of payment | Rejected | Without a check of the work, a node can invent the header as well |
| [WAL-6](wallet-and-network.md#wal-6-a-default-node-or-a-default-second-node) | A default node, or a default second node | Rejected | It would be a single point of trust that the user never chose |
| [WAL-7](wallet-and-network.md#wal-7-a-published-list-of-public-nodes) | A published list of public nodes | Deferred | No independent operators have been named yet |
| [WAL-8](wallet-and-network.md#wal-8-showing-a-payment-simply-as-final) | Showing a payment simply as final | Rejected | The wallet cannot know that on the word of one node |
| [WAL-9](wallet-and-network.md#wal-9-giving-a-scanning-server-the-viewing-key) | Giving a scanning server the viewing key | Rejected | The server would see every payment the wallet receives |
| [WAL-10](wallet-and-network.md#wal-10-oblivious-message-retrieval) | Oblivious message retrieval | Rejected | About 6.4 server-hours a day for each recipient at the target scale |
| [WAL-11](wallet-and-network.md#wal-11-fuzzy-message-detection) | Fuzzy message detection | Rejected | The server learns a set of outputs that contains the user's own |
| [WAL-12](wallet-and-network.md#wal-12-finding-all-payments-by-predictable-tags) | Finding all payments by predictable tags | Deferred | It cannot find a first payment from a stranger, and lookups inform the node |
| [WAL-13](wallet-and-network.md#wal-13-the-claim-that-view-tags-greatly-reduce-scanning-work) | The claim that view tags greatly reduce scanning work | Retracted | Measurement showed about a 1% difference in computation |
| [WAL-14](wallet-and-network.md#wal-14-fetching-only-the-outputs-whose-tag-matches) | Fetching only the outputs whose tag matches | Superseded | The list of requests showed the node which outputs interested the wallet |
| [WAL-15](wallet-and-network.md#wal-15-x25519-for-note-encryption) | X25519 for note encryption | Not adopted | Faster in a control measurement, but a change to every address |
| [WAL-16](wallet-and-network.md#wal-16-uncompressed-ephemeral-keys-on-chain) | Uncompressed ephemeral keys on chain | Rejected | It added 32 B to every output to save about 11% of scan time |
| [WAL-17](wallet-and-network.md#wal-17-several-addresses-for-one-wallet) | Several addresses for one wallet | Deferred | Limited benefit, more scanning, and coins that could not be spent together |
| [WAL-18](wallet-and-network.md#wal-18-one-set-of-keys-on-every-network) | One set of keys on every network | Superseded | A key used in testing would also have controlled real money |
| [WAL-19](wallet-and-network.md#wal-19-tor-in-the-standard-node) | Tor in the standard node | Removed | The inherited support could reveal the address it was meant to hide |
| [WAL-20](wallet-and-network.md#wal-20-hiding-which-node-first-sent-a-payment) | Hiding which node first sent a payment | Not adopted | Its protection needs many honest nodes, which a new network lacks |
| [WAL-21](wallet-and-network.md#wal-21-taris-automatic-update-notice) | Tari's automatic update notice | Removed | It trusted a signing key held outside the project |
| [WAL-22](wallet-and-network.md#wal-22-founder-checkpoints-delivered-by-dns) | Founder checkpoints delivered by DNS | Rejected | A third party could suppress or control delivery |
| [WAL-23](wallet-and-network.md#wal-23-founder-checkpoints-spread-by-gossip-or-carried-in-blocks) | Founder checkpoints spread by gossip, or carried in blocks | Rejected | Gossip gives strangers a way to make nodes do costly checks |
| [WAL-24](wallet-and-network.md#wal-24-proving-on-a-server-for-phones) | Proving on a server for phones | Not adopted | The server would see the payment, and a mid-range phone can prove by itself |
| [WAL-25](wallet-and-network.md#wal-25-reducing-a-phones-scanning-load-by-service-or-schedule) | Reducing a phone's scanning load by service or schedule | Deferred | The present scan meets its budget only for a smaller network |
| [WAL-26](wallet-and-network.md#wal-26-downloading-a-ready-made-prover-program) | Downloading a ready-made prover program | Rejected | The prover handles the spending key and could leak it inside a valid proof |
| [WAL-27](wallet-and-network.md#wal-27-a-network-sandbox-as-the-defence-against-a-bad-prover) | A network sandbox as the defence against a bad prover | Not adopted | The leak would travel in the published proof, not over the prover's connection |
| [WAL-28](wallet-and-network.md#wal-28-asking-for-different-seed-words-after-a-wrong-answer) | Asking for different seed words after a wrong answer | Rejected | Repeated tries would eventually pass a user who had not saved the seed |
| [WAL-29](wallet-and-network.md#wal-29-a-default-city-after-recovering-a-wallet) | A default city after recovering a wallet | Rejected | It would misdirect demurrage and mark recovered wallets |
| [WAL-30](wallet-and-network.md#wal-30-warning-users-who-choose-a-small-city) | Warning users who choose a small city | Removed | It would steer people to large cities and reduce the privacy of those who stay |
| [WAL-31](wallet-and-network.md#wal-31-two-other-rules-for-private-network-addresses) | Two other rules for private network addresses | Rejected | One was too permissive, the other left some local networks without connections |
