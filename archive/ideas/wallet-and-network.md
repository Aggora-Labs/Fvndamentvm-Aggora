# Wallet and network: ideas not adopted

This file records the wallet designs, node-trust models, scanning methods, privacy measures, phone-proving plans and network-delivery ideas that AggoraCoin (AGC) considered and did not adopt. For orientation, an AGC wallet today makes its own proofs, scans blocks from a node chosen by its user, and says whose word each answer rests on; nothing described here has been externally audited.

| ID | Idea | Status | Date | Reason in one line |
|---|---|---|---|---|
| WAL-1 | Tari's wallet | Removed | 2026-09-28 | It is built for a different transaction model |
| WAL-2 | A wallet that checks every header and its proof of work | Deferred | 2026-12-09 | Too much data, time and duplicated consensus code for a phone |
| WAL-3 | Checking a random sample of headers | Deferred | 2026-12-09 | A sample does not show total work or reliably find a short false ending |
| WAL-4 | Checking work only after a founder checkpoint | Deferred | 2026-12-11 | The checkpoint half is built; the work check is not |
| WAL-5 | An inclusion proof as sufficient evidence of payment | Rejected | 2026-11-13 | Without a check of the work, a node can invent the header as well |
| WAL-6 | A default node, or a default second node | Rejected | 2026-11-13 | It would be a single point of trust that the user never chose |
| WAL-7 | A published list of public nodes | Deferred | 2026-12-11 | No independent operators have been named yet |
| WAL-8 | Showing a payment simply as final | Rejected | 2026-11-13 | The wallet cannot know that on the word of one node |
| WAL-9 | Giving a scanning server the viewing key | Rejected | 2026-09-27 | The server would see every payment the wallet receives |
| WAL-10 | Oblivious message retrieval | Rejected | 2026-09-22 | About 6.4 server-hours a day for each recipient at the target scale |
| WAL-11 | Fuzzy message detection | Rejected | 2026-09-22 | The server learns a set of outputs that contains the user's own |
| WAL-12 | Finding all payments by predictable tags | Deferred | 2026-09-27 | It cannot find a first payment from a stranger, and lookups inform the node |
| WAL-13 | The claim that view tags greatly reduce scanning work | Retracted | 2026-09-27 | Measurement showed about a 1% difference in computation |
| WAL-14 | Fetching only the outputs whose tag matches | Superseded | 2026-11-15 | The list of requests showed the node which outputs interested the wallet |
| WAL-15 | X25519 for note encryption | Not adopted | 2026-09-27 | Faster in a control measurement, but a change to every address |
| WAL-16 | Uncompressed ephemeral keys on chain | Rejected | 2026-09-27 | It added 32 B to every output to save about 11% of scan time |
| WAL-17 | Several addresses for one wallet | Deferred | 2026-12-07 | Limited benefit, more scanning, and coins that could not be spent together |
| WAL-18 | One set of keys on every network | Superseded | 2026-12-07 | A key used in testing would also have controlled real money |
| WAL-19 | Tor in the standard node | Removed | 2026-12-05 | The inherited support could reveal the address it was meant to hide |
| WAL-20 | Hiding which node first sent a payment | Not adopted | 2026-12-07 | Its protection needs many honest nodes, which a new network lacks |
| WAL-21 | Tari's automatic update notice | Removed | 2026-11-14 | It trusted a signing key held outside the project |
| WAL-22 | Founder checkpoints delivered by DNS | Rejected | 2026-10-30 | A third party could suppress or control delivery |
| WAL-23 | Founder checkpoints spread by gossip, or carried in blocks | Rejected | 2026-10-30 | Gossip gives strangers a way to make nodes do costly checks |
| WAL-24 | Proving on a server for phones | Not adopted | 2026-11-15 | The server would see the payment, and a mid-range phone can prove by itself |
| WAL-25 | Reducing a phone's scanning load by service or schedule | Deferred | 2026-11-15 | The present scan meets its budget only for a smaller network |
| WAL-26 | Downloading a ready-made prover program | Rejected | 2026-11-14 | The prover handles the spending key and could leak it inside a valid proof |
| WAL-27 | A network sandbox as the defence against a bad prover | Not adopted | 2026-11-14 | The leak would travel in the published proof, not over the prover's connection |
| WAL-28 | Asking for different seed words after a wrong answer | Rejected | 2026-10-06 | Repeated tries would eventually pass a user who had not saved the seed |
| WAL-29 | A default city after recovering a wallet | Rejected | 2026-10-06 | It would misdirect demurrage and mark recovered wallets |
| WAL-30 | Warning users who choose a small city | Removed | 2026-10-06 | It would steer people to large cities and reduce the privacy of those who stay |
| WAL-31 | Two other rules for private network addresses | Rejected | 2026-12-12 | One was too permissive, the other left some local networks without connections |

## WAL-1: Tari's wallet

**Status.** Removed (2026-09-28).

**What it was.** The fork included Tari's wallet, about 28,726 lines, with its console program and mobile interface.

**Why it was considered.** Reusing it would have provided storage, networking and a user interface.

**Why it was not adopted.** It creates and tracks Mimblewimble outputs. AGC needs notes, nullifiers, proofs, demurrage and a chosen city. Little of the logic could be kept, and an unused crate that still compiles could be imported into consensus code by accident.

**What replaced it.** The wallet crates were excluded from the build (D-41), and AGC has its own separate wallet, which imports nothing from the node.

**What would reopen it.** Nothing recorded.

**Sources.** D-41; `docs/research/spike-tari.md`, `docs/wallet/wallet-ux.md`

## WAL-2: A wallet that checks every header and its proof of work

**Status.** Deferred (2026-12-09).

**What it was.** The wallet would download full headers and verify the Monero merge-mining data, the RandomX hash and the difficulty from the genesis.

**Why it was considered.** It would no longer need a node's word that the chain it sees carries real work.

**Why it was not adopted.** Each header carries Monero coinbase data, giving an estimated 0.9 to 16.5 GB a year. Hashing one year took a calculated 105 minutes on a desktop with just-in-time compilation and 36.9 hours without. No phone figure exists. About 2,500 lines of consensus code would have to be written a second time and agree exactly with the node.

**What replaced it.** The wallet trusts its own node and says so (D-803). It checks that scanned blocks link back to the genesis and that a payment is included.

**What would reopen it.** A measured median RandomX time on a phone of 50 ms or less (a proposed line), a wallet offered to people without their own node, a new ruling, or evidence from use.

**Sources.** D-803; `docs/research/wallet-checks-headers-and-work-research-note.md`, `bench/randomx_verify/README.md`

## WAL-3: Checking a random sample of headers

**Status.** Deferred (2026-12-09).

**What it was.** The wallet would verify the work of a random selection of headers instead of all of them.

**Why it was considered.** If 1% of headers were false, 300 samples would miss them only about 5% of the time. Hashing 300 takes about 3.6 s on a desktop.

**Why it was not adopted.** The likely falsehood is a short ending, which random samples find poorly. For the last 1,440 blocks of a year about 1,095 samples are needed. Each sample also needs the window of headers before it to know its required difficulty, a cost not included above. Sampling gives no total work, which is what decides between two chains.

**What replaced it.** As in WAL-2.

**What would reopen it.** The triggers in WAL-2. The note suggests checking the newest headers fully and sampling the older ones.

**Sources.** D-803; `docs/research/wallet-checks-headers-and-work-research-note.md` section 4

## WAL-4: Checking work only after a founder checkpoint

**Status.** Deferred (2026-12-11).

**What it was.** The wallet would accept a signed founder checkpoint for old history and verify proof of work only for later headers.

**Why it was considered.** With monthly checkpoints it would hash at most 43,200 headers, about 8.6 minutes on a desktop.

**Why it was not adopted.** It still needs the duplicated verification code described in WAL-2. It also gives the founder's key a larger role in a wallet than in a node, because a wallet that checks no work cannot apply the node's rule that a checkpointed branch must carry at least half of the known work.

**What replaced it.** The wallet can hold a founder checkpoint and refuse a scanned chain that contradicts it (Story 21.31). It states that it checks no work. On the main and test networks no checkpoint can be made until the final founder keys exist.

**What would reopen it.** The triggers in WAL-2, after the final keys have been created.

**Sources.** D-801, D-803, D-837, D-915; `docs/research/wallet-checks-headers-and-work-research-note.md`, `docs/wallet/wallet-ux.md` section 6.7b

## WAL-5: An inclusion proof as sufficient evidence of payment

**Status.** Rejected (2026-11-13).

**What it was.** The wallet would accept a payment as confirmed when its node returned a hash path from the payment to a block header.

**Why it was considered.** The proof is small and the wallet can verify it at once.

**Why it was not adopted.** The path shows only that the payment belongs to the given header. A dishonest node can make up a header and a matching path. The proof is useful, but it is not evidence that the network accepted the block.

**What replaced it.** The node returns the block hash and path, and the wallet checks them against the chain it scanned. The wording remains "confirmed by your node" or "confirmed by two nodes" (D-803).

**What would reopen it.** It would gain strength in a wallet that also checks work (WAL-2).

**Sources.** D-803; `docs/wallet/wallet-ux.md` sections 6.5 and 6.7

## WAL-6: A default node, or a default second node

**Status.** Rejected (2026-11-13).

**What it was.** The wallet would connect to a node provided by the project, and perhaps compare answers with another provided node.

**Why it was considered.** New users could begin without running or finding a node.

**Why it was not adopted.** Whoever runs a default node could mislead or observe most users. Two default nodes with one operator are not independent, so their agreement means nothing. A default would also hide the fact that trust is being placed.

**What replaced it.** The user must name a node. A second node, also chosen by the user, can cross-check confirmations. A guide explains what makes it independent (D-803, Story 21.32).

**What would reopen it.** The record gives no trigger for a default. A labelled public list is a separate question (WAL-7).

**Sources.** D-803; `docs/operations/second-node.md`, `docs/wallet/wallet-ux.md` section 6.5

## WAL-7: A published list of public nodes

**Status.** Deferred (2026-12-11).

**What it was.** The project would publish addresses of nodes that wallets may use.

**Why it was considered.** The second-node check is useful only if people can find an independent node.

**Why it was not adopted.** A list implies that the project knows who runs each node and that they are separate from one another. No operators have been named. A node run by the project may be offered one day, but it would be labelled as the project's and could not count as independent.

**What replaced it.** Advice to use a node run by a person the user can name.

**What would reopen it.** Named operators running public nodes on different hosts and networks. Entries would then carry a date, the operator's own statement and the words "named by the project", never "vetted".

**Sources.** D-803, D-837; `docs/operations/second-node.md` section 5

## WAL-8: Showing a payment simply as final

**Status.** Rejected (2026-11-13).

**What it was.** After enough blocks the wallet would display "final" or "confirmed" without saying who reported it. Related habits were deleting the stored copy of a sent payment when a node reported success, and allowing unencrypted connections to remote nodes without notice.

**Why it was considered.** Short messages are easier to read, and deleting old data keeps the wallet tidy.

**Why it was not adopted.** Each gives one node more authority than it has. A false report could make a user release goods, or lose the bytes needed to send the payment again.

**What replaced it.** The wallet names its source, archives sent payments, and requires an explicit option for a plain connection beyond the same machine (D-803). A payment that nodes have received but not mined is shown as "seen by the network", which is never described as a confirmation.

**What would reopen it.** Nothing recorded.

**Sources.** D-803, D-805; `docs/wallet/wallet-ux.md` sections 6.5 and 7

## WAL-9: Giving a scanning server the viewing key

**Status.** Rejected (2026-09-27).

**What it was.** A phone would give its incoming viewing key to a server, which would find its notes and report them.

**Why it was considered.** Scanning is the main running cost of a wallet. At one billion wallets it was measured and extrapolated at 2.3 to 3.4 core-hours a day.

**Why it was not adopted.** The server would learn every incoming payment and its amount. The project rejected any scheme in which the recipient must trust a server to find payments.

**What replaced it.** The wallet fetches the encrypted outputs of each block and tests them locally.

**What would reopen it.** Nothing recorded for a server that sees payments. Detection without that knowledge is covered by WAL-10 and WAL-11.

**Sources.** D-17, D-32; `docs/note-encryption.md`, `docs/decisions/open-questions.md`

## WAL-10: Oblivious message retrieval

**Status.** Rejected (2026-09-22).

**What it was.** A server finds a wallet's messages without learning which they are, using homomorphic encryption.

**Why it was considered.** In principle it gives exactly the property AGC wants.

**Why it was not adopted.** Using published figures, each transaction would carry an extra clue of 956 bytes, more than a whole AGC payment today and about 31 GB a day at the target volume. Detection costs about 0.00035 s for each message and each recipient, or 6.4 server-hours a day for one user.

**What replaced it.** Local scanning.

**What would reopen it.** Research track R-S6 on detection at scale: a wallet budget beyond what a phone can accept.

**Sources.** `docs/note-encryption.md`, `docs/research/transaction-constraint-future.md` section 5A.10

## WAL-11: Fuzzy message detection

**Status.** Rejected (2026-09-22).

**What it was.** A wallet gives a server a detection key that matches its own outputs and a chosen proportion of others. The server returns all matches.

**Why it was considered.** It is inexpensive and well suited to phones.

**Why it was not adopted.** The privacy depends on false matches acting as decoys, and the literature describes that notion of security as relatively weak. A server watching over time holds a persistent set that includes the user's payments. The founder had ruled recipient privacy non-negotiable.

**What replaced it.** Local scanning. An earlier format reserved 31 bytes for detection data, but this was never wide enough for fuzzy or oblivious detection and was removed (D-234, D-815).

**What would reopen it.** Research track R-S6. A later format would arrive as a new kind of transaction.

**Sources.** D-234, D-815; `docs/note-encryption.md`

## WAL-12: Finding all payments by predictable tags

**Status.** Deferred (2026-09-27).

**What it was.** Sender and recipient share a secret from which both derive a tag for each payment. The recipient asks a node only for expected tags. A hybrid would scan for first contacts and look up tags afterwards.

**Why it was considered.** It avoids testing every output on the chain for repeat payments, which are the majority.

**Why it was not adopted.** A recipient cannot expect a payment from an unknown sender, so scanning remains necessary for the first one. A node that answers tag lookups learns which tags a wallet asks for.

**What replaced it.** Scanning. The pair-key format of December 2026 (D-848) sends one handshake for each payer and payee and uses a shared pair key afterwards, but the wallet still fetches whole blocks rather than asking for its own tags.

**What would reopen it.** Research track R-S6: a wallet budget beyond what a phone can accept.

**Sources.** D-17, D-848; `docs/note-encryption.md`, `docs/decisions/open-questions.md`

## WAL-13: The claim that view tags greatly reduce scanning work

**Status.** Retracted (2026-09-27).

**What it was.** A one-byte view tag lets a wallet reject most foreign outputs early. Planning text estimated about 2 minutes of phone work a day with tags and 3.7 hours without at 100 million wallets.

**Why it was considered.** Monero had reported scan reductions of 30% to 40% or more from its view tags.

**Why it was not adopted.** In AGC's scheme the key agreement for each output dominates, and it must be done before the tag can be checked. The measured difference in processor time was about 1%. The tag did reduce downloads, from 5.9 to 2.2 GB a day at one billion wallets.

**What replaced it.** Corrected figures (D-32). The download saving was itself given up later, for privacy (WAL-14).

**What would reopen it.** Nothing. The lesson is to measure the expensive operation rather than transfer another system's percentage.

**Sources.** D-32; `docs/note-encryption.md`

## WAL-14: Fetching only the outputs whose tag matches

**Status.** Superseded (2026-11-15).

**What it was.** The wallet would download the short tags of a block and then request ciphertexts only for matching outputs.

**Why it was considered.** It reduced daily download by a measured factor of about 2.6.

**Why it was not adopted.** The set of requested outputs always contained the wallet's own, so its node could learn from the pattern. Privacy from the node was judged more valuable than the saving.

**What replaced it.** Since Story 16.9 the wallet fetches every ciphertext of each scanned block, 122 B an output. A later review kept this cost deliberately (D-837). At 100 million wallets it is derived at about 830 MB a day, above the project's 120 MB target, which is met up to about 14 million wallets.

**What would reopen it.** D-837 names one: a month of scanning for one wallet above 1 GB.

**Sources.** D-837; `docs/note-encryption.md`, `docs/research/phone-proving.md`

## WAL-15: X25519 for note encryption

**Status.** Not adopted (2026-09-27).

**What it was.** Replace the Grumpkin curve, used in agreeing a note's key, by X25519.

**Why it was considered.** In a control measurement X25519 needed 47.5 microseconds against 128.7 for the Grumpkin operation, 2.7 times faster.

**Why it was not adopted.** The comparison was between a highly optimised library and a generic one, so part of the difference is implementation quality. Grumpkin had been chosen because its arithmetic is efficient inside AGC's circuits, although the circuit binds only a hash of the ciphertext. The curve is part of every address, so changing it requires every wallet to migrate.

**What replaced it.** Grumpkin stayed (D-17). In December 2026 the format gained a hybrid handshake with a post-quantum part (D-848).

**What would reopen it.** The founder reopening D-17.

**Sources.** D-17, D-32, D-33, D-848; `docs/note-encryption.md`

## WAL-16: Uncompressed ephemeral keys on chain

**Status.** Rejected (2026-09-27).

**What it was.** Store both coordinates of the ephemeral key in each output, so that a scanning wallet need not recompute one of them.

**Why it was considered.** It avoids a square root of about 14 microseconds for each output.

**Why it was not adopted.** The size of an encrypted output would have risen from 152 to 184 B with its commitment. Transaction size is the first priority and the time saving was modest.

**What replaced it.** Compressed keys (D-33). A node may send the second coordinate separately, and the wallet checks it against the first. This keeps the time saving without bytes on the chain.

**What would reopen it.** Nothing recorded.

**Sources.** D-33; `docs/note-encryption.md`

## WAL-17: Several addresses for one wallet

**Status.** Deferred (2026-12-07).

**What it was.** A wallet could give a different address to each payer.

**Why it was considered.** Two payers with the same address can tell that they paid the same wallet.

**Why it was not adopted.** Independent addresses prevent only that comparison. The two-input circuit accepts one spending key, so coins received at different addresses could not be combined, and joining them by a payment can link them again. Scanning work would grow with each address. Addresses whose coins combine need a new circuit.

**What replaced it.** One address, with the limitation stated. Two separate wallets give two addresses today.

**What would reopen it.** Reports that payers compared addresses, a merchant or payroll need, a wallet that scans for several keys, or any new payment circuit. Independent addresses can be added after launch without a fork.

**Sources.** D-906; `docs/research/address-research-note.md`

## WAL-18: One set of keys on every network

**Status.** Superseded (2026-12-07).

**What it was.** The wallet derived the same spending and viewing keys from a seed for the test and main networks; only the address prefix differed.

**Why it was considered.** It was simpler, and no main network existed.

**Why it was not adopted.** Keys exposed during testing would remain valid keys on the main network. The wallet file did not record its network, so a forgotten option could create main-network keys in a test.

**What replaced it.** Every network has its own derivation labels, and a wallet file records its network and refuses another (D-902).

**What would reopen it.** Nothing recorded. One seed still covers all networks, so testing should use a separate seed.

**Sources.** D-902; `docs/wallet/wallet-ux.md`

## WAL-19: Tor in the standard node

**Status.** Removed (2026-12-05).

**What it was.** The Tari fork included a Tor library in its default build. An alternative to removing it was to repair the integration and support it.

**Why it was considered.** Tor can hide a node's network address from its peers.

**Why it was not adopted.** The inherited setup reused the node's identity and clear addresses and, by default, dialled other nodes directly. No AGC test had exercised it. A privacy feature that appears to work but does not was judged worse than none. It also added a large C build to every release.

**What replaced it.** Plain TCP is the only supported transport, and the documentation says it gives no address privacy. The old setting is refused at start-up. An optional build feature remains (D-853).

**What would reopen it.** A request from users, followed by work on separate identities, no direct connections by default, inbound limits, protection against isolation, and a real test.

**Sources.** D-853; `docs/research/tor-research-note.md`

## WAL-20: Hiding which node first sent a payment

**Status.** Not adopted (2026-12-07).

**What it was.** Dandelion++ passes a new payment along a short path of nodes before sending it to all. Random delays and sending first to one peer were also examined.

**Why it was considered.** AGC gives no origin privacy. In a test with ten nodes on one machine and no network delay, an observer connected to all ten named the sending node for 351 of 360 payments. That says nothing about a real network.

**Why it was not adopted.** The path helps only among many independent nodes, not against someone watching the user's own connection. It adds delay and can be added after launch without a fork. By reasoning, the cheaper measures left the origin visible or moved the exposure.

**What replaced it.** A plain statement that there is no origin privacy. This is not a claim that the leak is small.

**What would reopen it.** Evidence of harm, text promising network privacy, an outside reviewer's request, 100 independent nodes in 25 address ranges with users on their own nodes, or a measured benefit.

**Sources.** D-906; `docs/research/relay-origin-research-note.md`

## WAL-21: Tari's automatic update notice

**Status.** Removed (2026-11-14).

**What it was.** The inherited node checked a network address for new releases and announced one if a listed maintainer had signed it. The alternative was to replace that key by an AGC key.

**Why it was considered.** Users need to learn about urgent upgrades, particularly hard forks.

**Why it was not adopted.** The service trusted a Tari maintainer to say which AGC program was valid. An AGC key would have created another long-term authority key, a decision reserved to the founder and not needed for the first release.

**What replaced it.** No updater runs in any configuration (Story 16.14). Operators update their nodes themselves.

**What would reopen it.** The record leaves open who may sign AGC releases, and reserves that decision to the founder.

**Sources.** DW-631, D-222; `docs/design.md`

## WAL-22: Founder checkpoints delivered by DNS

**Status.** Rejected (2026-10-30).

**What it was.** Nodes would read signed checkpoints from DNS records, as Monero nodes can.

**Why it was considered.** It reaches every node quickly without action by operators.

**Why it was not adopted.** Whoever controls the name server or the path to it can withhold a record, and signed DNS does not help when the name server itself is compromised. It would add a dependency outside the chain for a security function.

**What replaced it.** Operators submit a signed checkpoint to their node, and releases carry a compiled list (D-231). The node verifies the signature and applies its own limits.

**What would reopen it.** The record gives none for DNS.

**Sources.** D-231; `docs/design.md` section 2.3

## WAL-23: Founder checkpoints spread by gossip, or carried in blocks

**Status.** Rejected (2026-10-30).

**What it was.** Nodes would pass signed checkpoints to one another, or a miner would include one in a block.

**Why it was considered.** Operators would not need to act, so protection would reach all nodes sooner.

**Why it was not adopted.** Any peer could send invalid checkpoints and make each node verify signatures. Carrying them in blocks would make a statement about finality part of block validity, contrary to invariant I-8, and would freeze another format.

**What replaced it.** Submission by operators and the compiled list (D-231).

**What would reopen it.** For gossip only: evidence that operators are too slow in practice, and only if the inexpensive chain checks run before any signature check. That order now exists in the node.

**Sources.** D-231, D-814; `docs/design.md` section 2.3

## WAL-24: Proving on a server for phones

**Status.** Not adopted (2026-11-15).

**What it was.** A phone would send its payment data to a server, which would return the proof.

**Why it was considered.** Early proof systems were slow and used much memory, so it was unclear whether a phone could prove.

**Why it was not adopted.** The proving data includes the spending key, amount and recipient. D-8 requires that no operator see a payment. On one mid-range Android phone, a one-input proof took a measured 2.5 s and a two-input proof 4.8 s on all cores, with peak memory of 167 and 360 MB. On the slow cores alone the times were 14.1 and 27.8 s, which miss the 10 s target.

**What replaced it.** Proving on the user's own device.

**What would reopen it.** The record gives no trigger. Low-cost phones, iOS and proving in the background remain unmeasured.

**Sources.** D-8, D-18; `docs/research/phone-proving.md`, `archive/eras/monero/ALEO-BASE-CHANGE.md`

## WAL-25: Reducing a phone's scanning load by service or schedule

**Status.** Deferred (2026-11-15).

**What it was.** Three measures for meeting a daily scan budget of 2 minutes of processor time and 120 MB of download: one background scan a day, a batch of tags prepared by the node, or delegated scanning.

**Why it was considered.** At 100 million wallets, the measured cost of 166 microseconds an output gives about 19 minutes of scanning a day (derived), so the target is missed.

**Why it was not adopted.** The target is met up to about 10 million wallets on processor time, far beyond launch. Delegated scanning has the privacy problem of WAL-9. The other two need work on phone platforms that has not been scheduled.

**What replaced it.** The wallet scans when it is open, or when the user runs it.

**What would reopen it.** The record gives no fixed trigger. The arithmetic puts the limit at about 10 million wallets.

**Sources.** DW-1005; `docs/research/phone-proving.md`

## WAL-26: Downloading a ready-made prover program

**Status.** Rejected (2026-11-14).

**What it was.** The wallet or its installer would fetch a compiled prover from a server.

**Why it was considered.** Users would not need the tools to build it.

**Why it was not adopted.** The prover receives the spending key and chooses the random values in the proof. A malicious one could hide the key in a proof that verifies normally, and blocking its network access would not prevent that, because the wallet itself publishes the proof. The program must therefore be exactly the expected one.

**What replaced it.** The prover is built from the published source, and the wallet runs it only if its checksum matches a pinned value. On Linux the wallet runs a sealed copy of the bytes it checked, instead of checking a path and then running it (Story 16.10).

**What would reopen it.** The record gives no trigger.

**Sources.** `docs/security/wallet-threat-model.md`, `toolchain/pins.env`

## WAL-27: A network sandbox as the defence against a bad prover

**Status.** Not adopted (2026-11-14).

**What it was.** Run the prover without network access and treat that as sufficient protection.

**Why it was considered.** A program that cannot reach the network appears unable to disclose a secret.

**Why it was not adopted.** The wallet publishes the prover's output. A prover can encode secret data in the random parts of a proof that verifies correctly, so the checksum of the program is the control that matters. A sandbox may still limit other faults, but it must not be described as closing this one.

**What replaced it.** The pinned checksum and a sealed copy of the program, with the prover named as trusted in the threat model.

**What would reopen it.** The record gives no trigger.

**Sources.** `docs/security/wallet-threat-model.md`

## WAL-28: Asking for different seed words after a wrong answer

**Status.** Rejected (2026-10-06).

**What it was.** On creating a wallet the user confirms a few words of the seed. After a mistake the wallet would ask for words at other positions.

**Why it was considered.** It is friendly and avoids showing the seed again.

**Why it was not adopted.** For a user who wrote down 12 of 24 words, a test of three random words passes about 11% of the time. With unlimited free attempts, such a user would pass after about nine tries on average.

**What replaced it.** After a mistake the wallet shows the full seed again and restarts the check, with more than three words (D-58). It says "you answered correctly" and never "backup confirmed", because no test can prove that a backup exists.

**What would reopen it.** Nothing recorded.

**Sources.** D-58; `docs/wallet/wallet-ux.md`

## WAL-29: A default city after recovering a wallet

**Status.** Rejected (2026-10-06).

**What it was.** A wallet restored from its seed does not know the user's earlier choice of city. It would fall back to a fixed or guessed city.

**Why it was considered.** Payments could be made immediately after recovery.

**Why it was not adopted.** Demurrage would go to a city the holder had not chosen, against the rule that the holder chooses (D-49). A fixed fallback would also cause restored wallets to publish the same city, and so make them recognisable.

**What replaced it.** A recovered wallet refuses to spend until its user chooses a city (D-57).

**What would reopen it.** Nothing recorded.

**Sources.** D-49, D-57; `docs/wallet/wallet-ux.md`

## WAL-30: Warning users who choose a small city

**Status.** Removed (2026-10-06).

**What it was.** The wallet would warn that choosing a small city gives less privacy, because fewer people send demurrage there.

**Why it was considered.** The city of each spend is public, so a small group of supporters is easier to study.

**Why it was not adopted.** AGC treats qualification as a threshold and not a ranking, and the warning would apply to about 45% of the roster. Those who followed it would make the small groups smaller. Basing it on a city's current income would also make wallet behaviour depend on public data in a way that observers could use.

**What replaced it.** The wallet explains that the city is public and does not rank cities (D-58).

**What would reopen it.** Nothing recorded.

**Sources.** D-49, D-58; `docs/wallet/wallet-ux.md`

## WAL-31: Two other rules for private network addresses

**Status.** Rejected (2026-12-12).

**What it was.** A new peer table accepted only public addresses, so a test network on one machine formed no connections. Option A removed the filter. Option B exempted only the seed nodes set by the operator.

**Why it was considered.** Both were short changes that restored local networks.

**Why it was not adopted.** Option A would admit private and local addresses into the main network's dialling tables, leaving one other check as the only barrier. Option B alone does not cover test networks whose other nodes also have private addresses. The review also concluded that seeds need an exemption on every network, since an operator may run a seed on a local network.

**What replaced it.** Option C: an address enters the table if it is public, if the network permits test addresses, or if the operator configured it. A peer can never give an address that last status (D-927, Story 20.15c).

**What would reopen it.** Nothing recorded.

**Sources.** D-927; `docs/operations/private-testnet.md`
