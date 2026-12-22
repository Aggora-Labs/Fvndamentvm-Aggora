# Privacy and anonymity: ideas not adopted

This file records the privacy designs, protections and claims that AggoraCoin (AGC) considered and did not adopt, including those from its earlier Monero-based design. The adopted design hides less than a reader might assume, and its privacy statement is in section 7 of the design document; nothing in it, or here, has been externally audited.

| ID | Idea | Status | Date | Reason in one line |
|---|---|---|---|---|
| PRI-1 | Hiding which city receives a holder's demurrage | Removed | 2026-08-28 | About 7.2 GB a transaction in the prototype |
| PRI-2 | Encrypted or committed city counters | Rejected | 2026-08-28 | Hidden amounts, a readable total and no secret holder: any two, never three |
| PRI-3 | Blind credentials for payouts | Superseded | 2026-10-04 | Ended with the awards design, in which the payer knows the payee |
| PRI-4 | Ring signatures with city-aware decoys | Superseded | 2026-09-18 | A public city shrinks every ring; small towns could not form one |
| PRI-5 | Mandatory monthly refresh transactions | Removed | 2026-09-18 | Upkeep for every holder, and a behavioural fingerprint |
| PRI-6 | Publishing the age of the spent note | Removed | 2026-12-09 | The age and the amount owed together pin the note's amount |
| PRI-7 | Letting the chain age before people use it | Superseded | 2026-09-18 | Tied to the refresh design; made moot by zero upkeep |
| PRI-8 | A city payout that looks like an ordinary payment | Rejected | 2026-10-21 | The chain must know the key and blinding value to create the note |
| PRI-9 | The claim that a payout cannot be followed after the sweep | Retracted | 2026-12-09 | In a model, 31 to 53% of payees were followed one payment further |
| PRI-10 | Merging or paying directly from a payout note | Not adopted | 2026-12-09 | Improves the modelled figure by only 1 to 10 points |
| PRI-11 | Changing the coinbase stamp so mined coins can be swept at once | Rejected | 2026-11-27 | The sweep it enables is followed one payment later anyway |
| PRI-12 | Marking the change output | Removed | 2026-12-09 | It told every observer which output returned to the payer |
| PRI-13 | Sending change to a separate key | Not adopted | 2026-12-07 | Change could not be spent together with the wallet's other notes |
| PRI-14 | Several addresses for one wallet | Deferred | 2026-12-07 | Little gain at launch; coins would split by address |
| PRI-15 | Hiding a payment's origin with a relay stem phase (Dandelion++) | Not adopted | 2026-12-07 | Not built; AGC gives no origin privacy |
| PRI-16 | Tor in the default node build | Removed | 2026-12-05 | Never tested, and it looked private while it was not |
| PRI-17 | Building every payment with two inputs | Deferred | 2026-11-28 | Hides one fact at a cost to every payment |
| PRI-18 | Spending freshly received notes first | Not adopted | 2026-12-09 | It announces that the note arrived this month |
| PRI-19 | Refusing fees above the minimum | Rejected | 2026-11-27 | Fees above the floor are the only way to get priority |
| PRI-20 | Fetching only the ciphertexts that match a wallet's tag | Superseded | 2026-11-15 | The requests show a node which outputs may be the wallet's |
| PRI-21 | Giving a scanning server the wallet's viewing key | Rejected | 2026-09-27 | The server would see every payment received |
| PRI-22 | A fully public payment | Rejected | 2026-11-06 | The founder ruled that privacy stays |
| ATP-1 | Rounding the published demurrage amount | Rejected | 2026-08-28 | Bands that hide wealth cost holders far too much |
| ATP-2 | A key holder who can open a city's total | Rejected | 2026-08-28 | A holder can be compelled, and can lie about totals |
| ATP-3 | Not publishing a city's total | Rejected | 2026-08-28 | A city cannot plan with a fund nobody can see |
| ARCH-8 | A second chain recording who paid demurrage | Rejected | Not dated | Described in [city-treasury-and-payouts.md](city-treasury-and-payouts.md#arch-8-a-side-chain-recording-demurrage-paid-by-each-wallet) |
| ARCH-9 | A demurrage history that consensus verifies | Rejected | Not dated | Proving a full history links all of a person's outputs |
| ARCH-10 | Giving the platform the worker's payment key | Removed | 2026-08-10 | Described in [city-treasury-and-payouts.md](city-treasury-and-payouts.md#arch-10-the-wallet-gives-its-payout-address-to-the-platform) |
| ARCH-11 | The claim that one-time keys alone make payouts private | Retracted | 2026-08-10 | Described in [city-treasury-and-payouts.md](city-treasury-and-payouts.md#arch-11-the-claim-that-one-time-keys-alone-make-payouts-private) |
| BSC-2 | Paying demurrage to a city's stealth address | Rejected | 2026-08-22 | Someone must hold a view key for every city |
| BSC-5 | A readable city tag on every output | Rejected | 2026-08-28 | Described in [scaling-and-transactions.md](scaling-and-transactions.md#bsc-5-a-plain-city-tag-on-every-output) |
| BSC-6 | Separate transaction classes for settlements and payments | Rejected | 2026-08-28 | Described in [scaling-and-transactions.md](scaling-and-transactions.md#bsc-6-separate-classes-for-demurrage-settlements-and-payments) |
| CT-12 | Two ways to attribute a payout to a city | Not adopted | Not dated | Batching all cities' payouts made the choice unnecessary |
| FCMP-1 | Launching with full-chain membership proofs (FCMP++) | Rejected | 2026-08-21 | Not live or audited on Monero at the time |
| FCMP-2 | Dummy outputs to enlarge a young anonymity set | Rejected | 2026-08-21 | Demurrage makes dummies recognisable |
| FCMP-3 | Encouraging users to churn | Rejected | 2026-08-21 | More of a behaviour already rated as a fingerprint |
| FCMP-4 | Automatic churning of dummy outputs by the protocol | Rejected | 2026-08-21 | Somebody must hold the dummies' keys, or everyone can recognise them |

## PRI-1: Hiding which city receives a holder's demurrage

**Status.** Removed, 2026-08-28.

**What it was.** The Monero-based design hid the destination city from everyone, including full nodes. Each output carried a hidden city tag, and each deposit updated every city treasury so that nobody could tell which one grew.

**Why it was considered.** A payer's city is personal information, and in a small town it narrows down who paid.

**Why it was not adopted.** The proofs cost 937 KB an output and about 7.2 GB a transaction at 15,000 cities (measured and extrapolated), against Monero's roughly 2 KB. The founder withdrew the requirement on 2026-08-28. Hiding the city also conflicts with a public total for each city unless somebody holds a secret (ATP-2).

**What replaced it.** The holder chooses a city and the spend publishes it. This is the adopted item BSC-4, and it is an accepted cost, recorded as K-2 and amended in D-923.

**What would reopen it.** A construction that keeps city totals public, names no secret holder and adds well under a kilobyte. The nearest attempt is CRY-46 in [proof-systems-and-cryptography.md](proof-systems-and-cryptography.md).

**Sources.** BSC-4 in `archive/eras/monero/rejected-ideas.md`; `archive/eras/monero/Block-size-constraints.md` sections 2 and 7F; K-2 in `docs/design.md` section 7; D-923 in `docs/decisions/decision-record.md`

## PRI-2: Encrypted or committed city counters

**Status.** Rejected, 2026-08-28.

**What it was.** Keep each city's demurrage income as a sum of hidden commitments, so that individual payments stay private while the city's total can still be read.

**Why it was considered.** It would have given private amounts and public finances for cities.

**Why it was not adopted.** It is an arithmetic limit. A sum of commitments opens only with the sum of the payers' secrets. If all publish their secrets, every amount is readable; if none do, the total is not; if a trustee collects them, the trustee sees everything. Publishing each blinding factor as a curve point fails too, because the same small search that opens the total opens each amount. On AGC's own chain, D-54 restates it: a publicly checked running total with no secret holder cannot be hidden.

**What replaced it.** Each spend publishes the exact demurrage owed and its city, and nodes add it to a public counter.

**What would reopen it.** An opening of the total that is shared among many parties and never reconstructed. The search for one was not exhaustive.

**Sources.** `archive/eras/monero/amount-privacy-trilemma.md` sections 2 and 3; `archive/eras/monero/Block-size-constraints.md` section 7D; D-54 in `docs/decisions/decision-record.md`

## PRI-3: Blind credentials for payouts

**Status.** Superseded. Adopted for the Monero-based design 2026-08-10; replaced by the award design of D-45, 2026-10-04.

**What it was.** On approval the platform would blindly sign a credential. The worker's wallet would later claim the money with a zero-knowledge proof tied to a commitment registered long before, so that nobody could connect the claim to the task.

**Why it was considered.** It made the separation between worker and wallet structural, repairing ARCH-10.

**Why it was not adopted.** It needed anonymous credentials with threshold blind issuance, which the project rated research-grade, together with verifiers who approve work. D-45 removed the verifiers. A city now signs one award with one key, and each later stage is released by a link of a hash chain. The award, its amount and its progress are public.

**What replaced it.** The award mechanism, in which the wallet binds a payee key at the first claim.

**What would reopen it.** A decision that a city's payments to people should be private from the organisation that awards them.

**Sources.** `archive/eras/monero/architecture.md` section 7.3; D-45 in `docs/decisions/decision-record.md`; `docs/decisions/payout-design-statement.md`

## PRI-4: Ring signatures with city-aware decoys

**Status.** Superseded by the zero-knowledge chain (D-8).

**What it was.** Keep Monero's rings of 16 and repair the damage done by a public destination city, by choosing decoys from a group of nearby cities or from the same city.

**Why it was considered.** With decoys from the whole chain, an observer who infers each output's city could discard almost all of them. The inference was put at about 82% reliable (computed from assumed demand).

**Why it was not adopted.** In simulation, decoys from a group left 2.04 plausible members of 16, because the observer filters by city and not by group. Decoys from the same city kept all 16, but the smallest listed city could not form a ring at all below about 0.2 wallets per 1,000 residents. The exposure was therefore greatest at launch, when mandatory monthly refreshes forced people to transact.

**What replaced it.** A zero-knowledge proof that the spent note is somewhere in the tree of all notes. What a spend publishes can still narrow the candidates; see PRI-6.

**What would reopen it.** Nothing, while AGC does not use rings.

**Sources.** `archive/eras/monero/deanonymization-review.md` (D-8 and its check); `archive/eras/monero/architecture.md` section 4.3.7; D-8 in `docs/decisions/decision-record.md`

## PRI-5: Mandatory monthly refresh transactions

**Status.** Removed, 2026-09-18.

**What it was.** Every wallet sent its coins to itself about once a month to settle demurrage. A later refinement derived each refresh time from the output's public key, to spread refreshes evenly over the month.

**Why it was considered.** Monero outputs cannot change value, so settling by a new output was the way to charge demurrage. The steady traffic was also seen as cover for real payments.

**Why it was not adopted.** It cost a transaction for each output each month whether or not anyone was trading. Refresh times could reveal time zone and wealth, a risk the internal review rated high, and users could not avoid transacting while the chain was young and offered least cover. D-7 found that a flat decay needs no upkeep at all.

**What replaced it.** Demurrage is computed and paid when a coin next moves. A holder who does nothing pays nothing until then and publishes nothing.

**What would reopen it.** A decay rate that rises with age would need upkeep again, which is one reason the rate must stay flat.

**Sources.** D-7 in `docs/decisions/decision-record.md`; `archive/eras/monero/deanonymization-review.md` (D-2, D-4); `archive/eras/monero/FCMP-and-launch-anonymity.md` section 8.4

## PRI-6: Publishing the age of the spent note

**Status.** Removed. Accepted 2026-09-18 (K-2), reversed 2026-11-27 (D-837), live in the code since 2026-12-09.

**What it was.** Each spend published its city, the demurrage owed and the note's age in months, and the node checked the sum itself.

**Why it was considered.** It kept the circuit small and made the accounting plain to audit. The founder accepted the loss of privacy at first.

**Why it was not adopted.** With both values public, any age of one month or more fixes the amount to within 200 base units, 0.0000002 AGC (computed). Hiding the age also saves 2 B for each input. The gain in unlinkability is modest: in a model with 10,000 payments a month the share an observer could match fell from 36.8% to 31.5%, and at 100 payments a month almost nothing changed. One of the three internal review positions dissented for that reason. The approved wording is fewer links as traffic grows, never linkage removed.

**What replaced it.** The circuit proves the amount owed against the frozen decay table. The city, the amount owed, the epoch and the fee remain public. An amount owed of zero still shows that the note was received this month.

**What would reopen it.** Nothing recorded.

**Sources.** K-2 in `docs/design.md` section 7; D-837 item 1, D-904, D-923 in `docs/decisions/decision-record.md`; `bench/owed_age_pinning/README.md`; `bench/linkage_observer/README.md`

## PRI-7: Letting the chain age before people use it

**Status.** Superseded, 2026-09-18.

**What it was.** Two launch measures in the Monero-based design: wallets would do no background refresh before a set height, and mining would run for months before the wider launch so that real outputs filled the tree.

**Why it was considered.** Both used genuine outputs, with none of the problems of FCMP-2. Mining alone would have added about 130,000 outputs in six months (computed).

**Why it was not adopted.** Deferring refreshes would have starved the city counters that another launch mechanism read, and coinbase outputs are recognisable until miners spend them. The first measure lost its purpose when refresh was abolished. The record gives no separate ruling on the second.

**What replaced it.** No refresh at all (D-7).

**What would reopen it.** A launch plan that treats early privacy as a goal. The general caution still applies: the fewer the payments, the less each one hides.

**Sources.** `archive/eras/monero/FCMP-and-launch-anonymity.md` sections 8.2 and 8.3; D-7 in `docs/decisions/decision-record.md`

## PRI-8: A city payout that looks like an ordinary payment

**Status.** Rejected as unachievable for the release form in use (D-203, ruled in D-205).

**What it was.** D-54 required that the note created by a city payout be indistinguishable from any other note.

**Why it was considered.** The payee may be publicly known as the winner of a task, so linking the payout to a wallet could expose that wallet.

**Why it was not adopted.** To insert a payout note the chain computes its commitment, so it must know the payee key and the blinding value, both of which are public block data. Adding a fake tag and ciphertext would change nothing, because the payout item points to the note. The alternative, a note whose content only the payee knows, needs a new circuit and was estimated at 13 points or more of work.

**What replaced it.** The payout note is public. The wallet uses a fresh key for each award and sweeps the note in the month it arrives. PRI-9 records what the sweep does not achieve.

**What would reopen it.** A decision to build a payout circuit of its own, with a new verification key and review.

**Sources.** D-54, D-203, D-205 in `docs/decisions/decision-record.md`; `docs/design.md` section 10 (I-7)

## PRI-9: The claim that a payout cannot be followed after the sweep

**Status.** Retracted (D-913 on 2026-12-09, and the amended wording of D-923 on 2026-12-11).

**What it was.** The design stated that sweeping a public payout note to oneself made later spending unlinkable, and that the protection strengthened with use.

**Why it was considered.** A sweep in the month of receipt publishes an amount owed of zero, as every such spend does, so it seemed to break the trail.

**Why it was not adopted.** The payout amount is public, so someone who does the arithmetic can look for a later pair of spends that adds up to it. In the project's model, such an observer followed 31 to 53% of payees into their next ordinary payment, and was wrong in 0.1 to 13% of cases. All figures come from modelled behaviour and not from real traffic.

**What replaced it.** The present statement: a payout is public with its amount, and the sweep delays the link to the next payment without breaking it.

**What would reopen it.** Measured behaviour of real payees that differs from the model.

**Sources.** D-205, D-906 item 3, D-913, D-923 in `docs/decisions/decision-record.md`; `testnet/results/story-22-13/FOR-THE-ROOM.md`

## PRI-10: Merging or paying directly from a payout note

**Status.** Not adopted, 2026-12-09.

**What it was.** Two replacements for the sweep in PRI-9: (a) merge the payout with another note, or (b) spend it directly in a real payment. A strict form of (b) never spends the payout in any other way.

**Why it was considered.** Both add an unknown amount to the arithmetic an observer relies on.

**Why it was not adopted.** In the model, merging lowered the share followed by 1 to 4 points and was possible for only 4.5 to 10% of payees. Paying directly lowered it by 2 to 10 points, from 52.8 to 42.8% in the best case, and was possible for 17 to 33%. Both raised false matches, and the gain vanishes if the payout arrives at the end of a month. The strict form reached about 0% only by leaving 67 to 83% of payouts unspent, which was rejected as a cost to the worker.

**What replaced it.** The plain sweep, described as a delay and never as protection.

**What would reopen it.** Wallets that usually hold other notes received in the same month, or a measured change in how payees spend.

**Sources.** D-906 item 3, D-913 in `docs/decisions/decision-record.md`; `testnet/results/story-22-13/FOR-THE-ROOM.md`

## PRI-11: Changing the coinbase stamp so mined coins can be swept at once

**Status.** Rejected, 2026-11-27.

**What it was.** Alter how a mined coin's month is recorded so that a coin mined late in a month can still be swept at age zero.

**Why it was considered.** A public note created in a month's last 1,440 blocks cannot be swept in that month, so its first spend reveals more.

**Why it was not adopted.** It would have changed a consensus rule before the format freeze for a benefit that had not been measured, given that the link reappears one payment after the sweep (PRI-9). The remaining exposure was accepted and stated.

**What replaced it.** The stamp rule as it is.

**What would reopen it.** New evidence that an immediate sweep protects miners. After the freeze it would need a hard fork.

**Sources.** D-837 item 3 in `docs/decisions/decision-record.md`

## PRI-12: Marking the change output

**Status.** Removed. Ruled 2026-11-27 (D-837), live in the code since 2026-12-09.

**What it was.** The circuit required one fixed output of each payment to belong to the payer.

**Why it was considered.** It was a simple guarantee that change came back to the spender.

**Why it was not adopted.** No safety property depended on it: value conservation and ownership of the input hold without it. It identified the change to everybody, which makes following a wallet easier. An internal AI-assisted reading of the new circuit confirmed that nothing else rested on the binding.

**What replaced it.** The circuit ties neither output to the payer. The wallet still sends change to its own key and places it in a random slot, and both view tags have the same width.

**What would reopen it.** Nothing recorded.

**Sources.** D-837 item 2, D-904, D-907 items 1 and 2 in `docs/decisions/decision-record.md`

## PRI-13: Sending change to a separate key

**Status.** Not adopted, 2026-12-07.

**What it was.** Give the wallet's change its own key, or let the two-input circuit take two different spending keys.

**Why it was considered.** If a wallet's key were revealed, for instance in the quantum emergency mode, less of its history would be exposed.

**Why it was not adopted.** The two-input circuit takes one spending key for both inputs, so change under another key could not be merged with other notes. Two keys in that circuit would solve this but need a new circuit. Both changes touch only circuits and can arrive after genesis in a new payment list, so they were not added before the freeze.

**What replaced it.** One spending key for a wallet's ordinary notes. Adding the blinding value to the nullifier reduces what a revealed key exposes (CRY-38 in [proof-systems-and-cryptography.md](proof-systems-and-cryptography.md)).

**What would reopen it.** The design of any new payment circuit.

**Sources.** D-849 item 2, D-907 item 2 in `docs/decisions/decision-record.md`

## PRI-14: Several addresses for one wallet

**Status.** Deferred, 2026-12-07.

**What it was.** Give each payer a different address so that two payers cannot tell they paid the same wallet.

**Why it was considered.** A wallet has one address today, and anyone who has it can also list coinbase and Foundation payments made to its key.

**Why it was not adopted.** It would prevent only the comparison of addresses. Coins under different addresses cannot be spent together, because the two-input circuit takes one key, and moving them together can link them again. Scanning work would grow with the number of addresses.

**What replaced it.** One address for each wallet, stated plainly in the privacy statement. A user can run two wallets, whose coins cannot be combined.

**What would reopen it.** Any of three: users or merchants ask for it; the wallet gains scanning for several keys; a new payment circuit is designed. Independent keys can be added after genesis in the wallet alone. Addresses whose coins can be spent together need a new circuit.

**Sources.** D-906 item 2 in `docs/decisions/decision-record.md`; `docs/research/address-research-note.md`

## PRI-15: Hiding a payment's origin with a relay stem phase (Dandelion++)

**Status.** Not adopted. AGC gives no origin privacy, and this is not a claim that the leak is small.

**What it was.** Pass each new payment along a short random path of nodes before broadcasting it to all.

**Why it was considered.** On a test network of ten nodes on one machine, with no network latency, a spy connected to all ten named the sending node of 351 of 360 payments. This says nothing about a real network or about a spy that reaches only some nodes.

**Why it was not adopted.** It changes node behaviour and not consensus, so it can follow genesis. Its cover is a crowd of honest nodes, which a launch will lack. It does not help against someone who watches the payer's own connection, or against a borrowed node. It adds delay and was estimated at 8 points of work. Simpler measures were examined and not adopted: sending to one peer, random delays, not relaying to inbound peers, submitting through a proxy, and pinned peers.

**What replaced it.** A plain statement that a node's network address can be tied to the payments it sends.

**What would reopen it.** Any of five: evidence of spying or harm on a live network; before any text promises network privacy; a request from an outside privacy reader; about 100 reachable independent nodes in 25 address ranges with an own-node default (estimate); or a measurement showing that a stem helps against a partial spy.

**Sources.** D-906 item 1 in `docs/decisions/decision-record.md`; `docs/research/relay-origin-research-note.md`

## PRI-16: Tor in the default node build

**Status.** Removed, 2026-12-05.

**What it was.** The node inherited Tor support from the Tari code base, built in by default although not switched on.

**Why it was considered.** Tor can hide a node's network address from its peers.

**Why it was not adopted.** No AGC test had ever run it. As inherited, a node switched to Tor kept its old identity key and clear addresses and could still dial peers directly, so its hidden and real addresses could be linked. It also added a large C dependency to every release. The internal review judged an untested privacy feature worse than none.

**What replaced it.** Plain TCP as the only supported transport, documented as giving no address privacy. The code remains as an unsupported build option, and the default build refuses Tor settings at start.

**What would reopen it.** A request for it, followed by its own piece of work: a separate identity, no clear address advertised, nothing bypassing the proxy, and a real test run.

**Sources.** D-853 in `docs/decisions/decision-record.md`; `docs/research/tor-research-note.md`

## PRI-17: Building every payment with two inputs

**Status.** Deferred. D-234 chose no padding on 2026-11-06; whether to pad later was left to the founder (DW-1325).

**What it was.** Add an empty second input to payments that need only one note, so that all payments look alike.

**Why it was considered.** A payment's length shows whether it has one input or two, and two inputs tell an observer that no single note was large enough.

**Why it was not adopted.** Every payment would use the larger circuit, with about twice the proving time on a slow phone (27.3 s against 13.9 s, measured) and 42 B more (793 B against 751 B). That runs against both of the project's stated priorities: small transactions first, then fast ones.

**What replaced it.** One-input payments by default, with the two-input form only when needed. The documents state what the second form reveals.

**What would reopen it.** A ruling by the founder, or proving fast enough on cheap phones that the cost no longer matters.

**Sources.** D-234 section 3 in `docs/decisions/decision-record.md`; `docs/note-encryption.md`; DW-1325 in `docs/decisions/ledger.md`; `bench/plonk_spike/README.md`

## PRI-18: Spending freshly received notes first

**Status.** Not adopted, 2026-12-09.

**What it was.** Make the wallet prefer notes received in the current month, which owe no demurrage.

**Why it was considered.** Such a spend publishes an amount owed of zero, which says nothing about the note's value.

**Why it was not adopted.** The same zero tells everybody that the note was received this month, which limits the candidates to one month's outputs. A spend of an older note publishes a value that depends on its amount and age. The two leaks have not been measured against each other, and the choice affects neither size nor speed.

**What replaced it.** Older notes are spent first by default. The option `--prefer-age-zero` is available to users who prefer the other trade-off.

**What would reopen it.** A run of the linkage model under both policies.

**Sources.** D-33 item 6, D-911 in `docs/decisions/decision-record.md`; `bench/linkage_observer/README.md`

## PRI-19: Refusing fees above the minimum

**Status.** Rejected, 2026-11-27.

**What it was.** Have nodes refuse any payment whose fee is higher than the floor, so that fees cannot distinguish payers.

**Why it was considered.** An unusual fee is public and can mark a wallet's payments.

**Why it was not adopted.** Paying more is the only way to gain priority when blocks are full, and it is part of what pays a miner to build a larger block under the block-size rule. The mark it leaves was accepted and is stated.

**What replaced it.** The wallet pays the floor by default, and a higher fee remains possible.

**What would reopen it.** The record gives no trigger.

**Sources.** D-25, D-30, D-837 item 4, D-923 in `docs/decisions/decision-record.md`

## PRI-20: Fetching only the ciphertexts that match a wallet's tag

**Status.** Superseded by whole-block fetching (Story 16.9, November 2026); confirmed 2026-11-27 (D-837) and 2026-12-11 (D-923).

**What it was.** A wallet first downloaded short tags and then asked the node only for the outputs whose tag matched.

**Why it was considered.** It cut the download about 2.6 times, to 33 B an output against 88 B (measured).

**Why it was not adopted.** The second request tells the node which outputs may belong to the wallet. Fetching whole blocks hides that, at about three times the download. At present volumes the bytes were judged to matter less than the privacy.

**What replaced it.** The wallet downloads every output of each block and tests them itself. City counters are handled in the same way: the wallet reads all cities and picks its own locally.

**What would reopen it.** A month of scanning above 1 GB for one wallet. D-837 put that at about nine million payments a month on the whole chain; the newer D-923 corrects it to between 0.9 and 4.5 million (derived).

**Sources.** D-837 item 5, D-923 in `docs/decisions/decision-record.md`; `docs/note-encryption.md`; DW-522 in `docs/decisions/ledger.md`

## PRI-21: Giving a scanning server the wallet's viewing key

**Status.** Rejected, 2026-09-27.

**What it was.** Let a server scan the chain for a light wallet, using the incoming viewing key.

**Why it was considered.** Local scanning at a billion wallets was estimated at 2.3 to 3.4 core-hours and 2.21 GB a day under the format of the time.

**Why it was not adopted.** With that key the server reads every payment the wallet receives. The requirement for the format forbade any scheme in which a recipient must trust a server to find payments. Schemes that avoid it were too costly or leaked in another way (CRY-31 in [proof-systems-and-cryptography.md](proof-systems-and-cryptography.md)).

**What replaced it.** The wallet scans for itself. Since the pair-key format, repeat payments are recognised by tags computed in advance.

**What would reopen it.** A detection method that tells the server nothing, at practical cost.

**Sources.** D-17, D-32 in `docs/decisions/decision-record.md`; `docs/note-encryption.md`

## PRI-22: A fully public payment

**Status.** Rejected, 2026-11-06.

**What it was.** Drop privacy: name the spent note, sign, and publish the recipients and amounts.

**Why it was considered.** It is the smallest possible payment, about 162 B (derived), against 778 B for the format being chosen at the time. It was priced so that the cost of privacy would be known.

**Why it was not adopted.** The founder rejected it on the spot. Everyone's balances and counterparties would have been readable by anyone for ever.

**What replaced it.** A zero-knowledge payment that hides spender, recipient and note amounts, except for what the public city and amount owed allow an observer to infer.

**What would reopen it.** Nothing. The figure is recorded so that nobody needs to derive it again.

**Sources.** `docs/design.md` section 3.3a; D-233 in `docs/decisions/decision-record.md`

## ATP-1: Rounding the published demurrage amount

**Status.** Rejected 2026-08-28; reopened in part the same day for a different purpose, with no design made.

**What it was.** Publish demurrage in rounded steps, or exactly for small holders and rounded for large ones.

**Why it was considered.** One month's demurrage is 0.5% of a balance, so an exact amount reveals the balance by one multiplication.

**Why it was not adopted.** A band of 10% is affordable but does not stop anyone ranking holders by wealth. A band wide enough to do so, a factor of three, would cost up to 200% extra. A flat step is regressive: a holder of 1 AGC would pay 0.1 where 0.005 is due. Rounding only for the rich would leave the poor exposed. Later that day it was found that rounding does help against a different problem, the linking of a passive holder's monthly payments, which fall by a constant ratio of 0.995.

**What replaced it.** Exact amounts. The monthly payments that made the linking possible ended when upkeep transactions were removed (D-7).

**What would reopen it.** A return of regular automatic payments, for which a band design was recorded as wanted and missing.

**Sources.** ATP-1 in `archive/eras/monero/rejected-ideas.md`; `archive/eras/monero/amount-privacy-trilemma.md` section 7; J-15 in `archive/eras/monero/deanonymization-review.md`; D-7 in `docs/decisions/decision-record.md`

## ATP-2: A key holder who can open a city's total

**Status.** Rejected, 2026-08-28.

**What it was.** Name a person, or a threshold group, who knows the combined secret of a city's hidden balance and publishes its total.

**Why it was considered.** It is the one way to keep amounts hidden and totals public, and it is how secret ballots are counted.

**Why it was not adopted.** The treasury was designed so that no person or server holds its key. A named holder is a point of coercion, and 15,000 of them would be an administration layer. A softer form, a group able to open only totals, could not identify payers but could still be compelled or publish false totals.

**What replaced it.** No holder, with public amounts and public totals.

**What would reopen it.** The record gives no trigger.

**Sources.** ATP-2 in `archive/eras/monero/rejected-ideas.md`; `archive/eras/monero/amount-privacy-trilemma.md` section 4

## ATP-3: Not publishing a city's total

**Status.** Rejected, 2026-08-28.

**What it was.** Keep individual amounts hidden and accept that nobody can read how much a city has collected.

**Why it was considered.** It is the remaining way out of the conflict in PRI-2, and the best for payers' privacy.

**Why it was not adopted.** The founder rejected it because a city must know what it can spend and residents must be able to see it. One adopted mechanism of the time also limited a treasury by its past income, which nobody could have checked against a hidden balance. A variant that publishes only what a city spends was raised and not ruled on.

**What replaced it.** Public income and spending counters for each city.

**What would reopen it.** Nothing recorded for the main idea. The spending-only variant was left open in the Monero-based design and has not been raised since.

**Sources.** ATP-3 in `archive/eras/monero/rejected-ideas.md`; `archive/eras/monero/amount-privacy-trilemma.md` section 4

## ARCH-9: A demurrage history that consensus verifies

**Status.** Rejected; the source marks it as impossible to build. The record gives no date.

**What it was.** Let the chain verify the total demurrage each wallet has paid, so that a holder could prove their contribution.

**Why it was considered.** The wallet's local record can be forged, so it proves nothing to others.

**Why it was not adopted.** To prove a complete history is to prove that a set of outputs has one owner, which stealth addresses exist to prevent. A verified total for a wallet equals holdings multiplied by time, so it discloses wealth exactly. Known contributions could also be subtracted from a small city's total to isolate the remaining payers. The social platform could not attest it either, since it must never learn which outputs belong to whom.

**What replaced it.** A record kept locally by the wallet, for its owner only.

**What would reopen it.** The same test as ARCH-8.

**Sources.** ARCH-9 in `archive/eras/monero/rejected-ideas.md`; `archive/eras/monero/architecture.md` section 3.4

## BSC-2: Paying demurrage to a city's stealth address

**Status.** Rejected, 2026-08-22.

**What it was.** Make demurrage an ordinary private payment to each city's stealth address and delete the city tag and its proofs.

**Why it was considered.** It uses standard Monero cryptography, gives every transaction one shape and adds no new proof.

**Why it was not adopted.** A stealth payment is detected with a private view key. If the key is public, anyone can group all holders by city; if a person holds it, that person can do so; if nobody does, the city cannot know it was paid. A treasury made of outputs could also not refresh itself without a spend key, and exempting it would make it recognisable. Finally, whoever generated 15,000 key pairs at genesis would own every treasury.

**What replaced it.** City treasuries as public counters in consensus state, holding no coins and no keys.

**What would reopen it.** The record gives no trigger.

**Sources.** BSC-2 in `archive/eras/monero/rejected-ideas.md`; `archive/eras/monero/Block-size-constraints.md` section 7B

## CT-12: Two ways to attribute a payout to a city

**Status.** Not adopted, neither model. The record gives no date.

**What it was.** In the Monero-based design, either each payout names its treasury openly, or every treasury is debited obliviously with a proof that one debit is real.

**Why it was considered.** Cities' spending counters are public, so the design had to say how a payout reaches a counter. Open attribution splits recipients into small groups by city; in one example of 25 payouts one recipient stood alone.

**Why it was not adopted.** The oblivious form was research-grade and costly. A global pool that released all cities' payouts together gave the same privacy with no proof, because it never recorded which output came from which city.

**What replaced it.** The global batch pool. That pool did not survive the change of base, and D-54 records that its loss went unnoticed for a time. Releases today are public (PRI-8). D-54 also declined to batch releases again, since at the expected rate a worker would wait hours or days.

**What would reopen it.** Enough simultaneous payouts that a batch would fill quickly.

**Sources.** CT-12 in `archive/eras/monero/rejected-ideas.md`; `archive/eras/monero/city-treasury.md` section 4.7; D-54 in `docs/decisions/decision-record.md`

## FCMP-1: Launching with full-chain membership proofs (FCMP++)

**Status.** Rejected, 2026-08-21.

**What it was.** Start AGC on Monero's planned replacement for ring signatures, in which each spend hides among all outputs of the chain.

**Why it was considered.** It would have avoided a later upgrade and given the strongest anonymity Monero had planned.

**Why it was not adopted.** FCMP++ was not live on Monero's main network and important parts were still drafts. AGC would have rested its privacy on unaudited code from another project. Adopting it early also risked the redesign it was meant to avoid, had the drafts changed.

**What replaced it.** At the time, a fork of the stable release with a planned merge later. After the change of base, AGC's own circuit proves membership in the whole note tree. That circuit is unaudited as well.

**What would reopen it.** Moot since AGC left the Monero code base.

**Sources.** FCMP-1 in `archive/eras/monero/rejected-ideas.md`; `archive/eras/monero/FCMP-and-launch-anonymity.md` section 2; D-1, D-8 in `docs/decisions/decision-record.md`

## FCMP-2: Dummy outputs to enlarge a young anonymity set

**Status.** Rejected, 2026-08-21.

**What it was.** Create many artificial outputs at launch so that early users hide among them.

**Why it was considered.** A young chain has few outputs, so the first users have little cover.

**Why it was not adopted.** Four objections were recorded. Real outputs have to settle demurrage and dummies do not, so dummies identify themselves. Creating them at genesis conflicts with the rule against a premine. They count against a measured limit on how many outputs the chain could carry. And each output had to name a city, for which a dummy has no honest answer.

**What replaced it.** Nothing artificial. One alternative was to let miners fill the tree before the economy opened (PRI-7).

**What would reopen it.** The record gives no trigger. The first objection rested on monthly settlement, which no longer exists; the objection to creating outputs at genesis still holds.

**Sources.** FCMP-2 in `archive/eras/monero/rejected-ideas.md`; `archive/eras/monero/FCMP-and-launch-anonymity.md` section 3

## FCMP-3: Encouraging users to churn

**Status.** Rejected as specified, 2026-08-21.

**What it was.** Ask users to send coins to themselves often, to add outputs and hide the trail.

**Why it was considered.** More traffic raises the number of outputs, which was taken to mean a larger anonymity set.

**Why it was not adopted.** The internal review had already rated refresh behaviour as a high risk: when and how often a wallet refreshes can identify it. Uniform churn also narrows the spread of output ages, so it raises the number of outputs while making each a less plausible decoy. The design already forced this traffic through its monthly refresh.

**What replaced it.** No recommendation to churn.

**What would reopen it.** The record gives no trigger. PRI-9 and PRI-10 describe the only self-payment AGC uses and what it does not achieve.

**Sources.** FCMP-3 in `archive/eras/monero/rejected-ideas.md`; `archive/eras/monero/FCMP-and-launch-anonymity.md` section 4; `archive/eras/monero/deanonymization-review.md` (D-2, D-4)

## FCMP-4: Automatic churning of dummy outputs by the protocol

**Status.** Rejected 2026-08-21; the source marks it as impossible to build.

**What it was.** Have the protocol itself move dummy outputs so that they look alive.

**Why it was considered.** It answers the first objection to FCMP-2, that dummies never move.

**Why it was not adopted.** Spending an output needs its secret key. If nobody holds the keys, the dummies cannot move. If an operator holds them, that operator can rule out every dummy and so identify real users by elimination. If consensus moves them by a rule, nodes must be able to recognise them, and then so can any observer.

**What replaced it.** Nothing.

**What would reopen it.** The record gives none; the argument does not depend on the Monero base.

**Sources.** FCMP-4 in `archive/eras/monero/rejected-ideas.md`; `archive/eras/monero/FCMP-and-launch-anonymity.md` section 7.2
