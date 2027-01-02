# The AGC wallet

`[CANDIDATE]`. This is research-grade software. Nothing in it has been audited or reviewed by anyone outside the project, and it must not be used for money you cannot afford to lose. It is not released for MainNet.

The wallet makes your keys on your own device, keeps your notes in a file encrypted with your passphrase, builds and proves each payment itself, and sends only the finished payment to a node. The commands are listed by `agc-wallet` when you run it with none. How each flow behaves, and what the wallet tells you at each step, is in [`docs/wallet/wallet-ux.md`](../docs/wallet/wallet-ux.md).

## Two things to keep safe

- **Your seed phrase (24 words).** It is your recovery, and it is the only copy that can restore your coins. Anyone who has it can spend them.
- **Your passphrase.** It protects the wallet file on this device. It is not your recovery. A new wallet's passphrase has at least 12 bytes (12 plain letters), and a common one can still be guessed by someone who copies the file. A wallet made earlier with a shorter one still opens.

## What this wallet trusts, and what it checks itself (Story 21.33, D-803, D-835) `[CANDIDATE]`

The rule is D-803 (founder, 2026-11-13): **a wallet trusts its own node, and a second node of your choosing can cross-check it.** Read this before you rely on a number or a word the wallet prints. Nothing here clears I-9. The same four answers stand in `docs/design.md` section 7a, in the wallet's first run, in `SECURITY.md` and in `docs/operations/incident-runbook.md` section 6.

**1. What the wallet checks for itself.**
- The coins it shows: each note opens with your keys, and the note tree the wallet builds from what it scanned has the root your node reports (the scan, Story 21.9).
- The chain it scanned: every block it read is hashed and linked to its parent, back to your network's genesis, with each block's note root, and the newest block's date is held against your clock (Story 21.18). **It checks no proof of work** (Story 21.27 is the note on what that would cost).
- Whether a payment of yours sits in a block it scanned: it looks for the payment's own output commitments among the leaves it read (Story 21.9). Your own receipts are checked the same way (Story 21.26b).

**2. What is your node's word.** Whatever it says that the wallet has not read in a block itself: that a payment is pending or "seen", that it is in a block, the depth, the tip and its age, the evidence it attaches, which city was removed, term data (Stories 21.20, 21.21: every such sentence names the node it came from). It stays the node's word until your own scan agrees. A node that is not synced says so (Story 21.20), and the wallet decides nothing on its word (it holds a payment in the outbox rather than archive it).

**3. What a second node adds, and what it does not.** With `--second-node` the wallet resolves both addresses, refuses the same endpoint twice and says when two are one machine, and compares the two by block hash and note root over a range of headers (Stories 21.11, 21.23). It is never sent your payment, nullifier or commitment. Two nodes that disagree show that one is wrong, not which. **It does not add independence by itself:** one operator running two nodes passes, and so does one intermediary sitting on two unencrypted links (Story 21.14's rewriter shows it). The encrypted ways to your own node are the tunnel and the pinned certificate below (Stories 21.24a, 21.24b). How to choose a second node that is someone else's: [`docs/operations/second-node.md`](../docs/operations/second-node.md) (Story 21.32).

**4. What neither can show.** A false chain that both nodes repeat; a chain a node made up that is consistent with itself, or one with more work than the honest one, because no work is checked; and **what your own node learns from your requests** (which addresses you scan, when, from where: `docs/design.md` section 7, the privacy statement).

What to do about it: run your own node, keep a second node run by someone else, reach your node over the tunnel or the pin, and keep your receipts (`agc-wallet receipt`).

**5. A founder checkpoint (Story 21.31, 2026-12-11) `[CANDIDATE]`.** `scan` and `rescan` ask your node for the founder checkpoint it holds; `agc-wallet checkpoint add FILE` takes one from a file, `checkpoint show` says what is held, `checkpoint clear --yes` removes it. The wallet checks the signature against the founder key compiled into it, keeps the newest, and refuses a chain that does not hold the checkpoint's block. **On MainNet and TestNet it says no checkpoint is held and none can be made yet** (the founder key's post-quantum half is a placeholder until the keys are made); on LocalNet the key is published, and the wallet says "signed with LocalNet's published key". Where it says "vouched for", it also says: "This wallet checks no proof of work: a stolen founder key could vouch for an invented chain, and this wallet would call it vouched for." `docs/wallet/wallet-ux.md` section 6.7b.

## Mining and Foundation payments (Story 22.12) `[CANDIDATE]`

Each block you mine and each Foundation payment you receive goes to its own key, so your address no longer lists what you mined or received (the amount stays public). `agc-wallet coinbase-keys --from H --count N` writes the keys `agc_miner --coinbase-keys FILE` pays; `agc-wallet foundation-pk` gives the next key to hand the Foundation's director for ONE payment. A restore from your seed finds the blocks you mined and, within 20 of the highest known, the payments you were handed keys for. These notes are never spent by an ordinary payment; `agc-wallet sweep --node HOST:PORT` moves one at a time to your address. Read `docs/wallet/wallet-ux.md` ("Mining and Foundation payments") and `docs/design.md` section 7 for what this does not cover.

## What AGC cannot promise

AGC is built to keep who pays whom, and how much, private. Two limits are real, and the project's owner has accepted both on the record (decision D-804, 2026-11-13). Read them before you rely on the wallet.

**1. A future break of the lock on your payment notes would reveal your past payments, and nothing can repair that.**
Each payment publishes an encrypted note for the person paid. The encrypted notes stay on the chain for ever, and anyone can copy them today. The lock on them is not safe against a future quantum computer, which is the known way it would be broken. If someone who recorded the chain breaks it later, then for any address they know, they could read who was paid how much, and when, in every payment to that address. Your wallet has one address that you give to everyone who pays you, so this could cover most of your payments. It would not tell them when you spent a coin. A better lock can be added later, but it protects only payments made after it. **History already published cannot be protected afterwards.**

*Since Story 24.7a/24.7b (2026-12-09) D-804 is reversed for payments after genesis (basis: D-848 and D-901: the note key has an ML-KEM-512 half; the combiner has no proof in this repository, I-9):* the note's lock now has a second, post-quantum half (ML-KEM-512), so breaking the curve alone no longer opens it. It still holds for older notes and for coinbase, Foundation and release notes. This is not a claim that AGC is quantum-safe (D-844): the proof, the curve of the note exchange's first half and the per-award key are not part of it.

**2. The strength of the proof that stops counterfeit coins is about 100 bits.**
Every payment carries a proof that no coins were made from nothing. The mathematics under that proof gives it a strength of about 100 bits. In plain terms: an attacker with an enormous amount of computing power, about 2^100 steps, could make a proof for a coin that does not exist. Such a counterfeit could not be spotted from the outside. This is the ceiling of what AGC can promise about counterfeiting. It does not make your past payments less private. A later, stronger proof system can be brought in to improve this for payments made after it.

**These two limits are not the whole list.** What the chain, the other party to a payment, anyone with your address, the node your wallet uses, a peer, the social layer and whoever holds your device can each learn today is in [`docs/design.md`](../docs/design.md) section 7, "The privacy statement" (`[CANDIDATE]`). Read it with the first sentence of this section: who pays whom, and how much, is private only with the exceptions listed there. A spent note's amount can often be worked out and its spend linked to the payment that made it, a person you pay can always recognise your later spend of what you sent them and its city and can follow your change, and coins you were paid as a miner or by the Foundation can be followed into their spend, so limit 1's "It would not tell them when you spent a coin" speaks only of that lock. It does not mean your spending cannot be linked.

## What a restored wallet reads

A wallet restored from your seed finds what it RECEIVED (including its own change) and, since Story 21.19, leaves out what the scanned blocks show spent. That rests on the node you scan, which can leave a spend out or claim one that never happened ([`docs/wallet/wallet-ux.md`](../docs/wallet/wallet-ux.md) section 6.6). It does not bring back what you SENT. A scan also does not promise to find every payment made to you: one made with a wrong tag or a broken ciphertext is not found, and `agc-wallet import-note` recovers it from the opening the sender's `agc-wallet sent` prints (Story 22.15, [`docs/wallet/wallet-ux.md`](../docs/wallet/wallet-ux.md) section 6.8a); `scan --counts` prints what a scan read. The wallet keeps a record of each payment it builds (whom, how much, and the opening of the recipient's output) inside its encrypted file, which `agc-wallet sent` reads (Story 21.26a, [`docs/wallet/wallet-ux.md`](../docs/wallet/wallet-ux.md) section 6.8); that record is not derived from the seed, so a restore does not have it. The reasoning is in [`docs/security/zk-and-encryption-arguments.md`](../docs/security/zk-and-encryption-arguments.md) (section C.2).

## The payment keys in your wallet file, and what a restore does to them

Since Story 24.7b the wallet file also keeps, for each person you have paid and each person who has paid you, a **pair key** and a counter. They are secrets (the file is encrypted; nothing prints them) and they make a repeat payment small: 751 B instead of a first payment's 1,551 B (793 B and 1,593 B for two notes), because only the first payment carries the 800 B handshake. A first payment is visible as one.

- **A restore from your seed starts with none.** Your next payment to each person is a first payment again (a new handshake, about twice the size), and no tag of this wallet's own pairs is used a second time (4-byte tags of unrelated pairs can collide by chance).
- **A wallet file copied back from an old backup** discards its pair keys the first time its scan meets a payment of yours that this file did not build, and says so. It cannot know otherwise: a copy taken before any payment, or one scanned only after a payment from it, is not recognised. Run `agc-wallet scan` first after putting a file back.
- **Two copies of one wallet file in use at once link your payments to each other** (equal tags). Use one.
- A node you scan can see more than the chain: when a payment to you was mined BEFORE the first payment that opened its pair, the scan goes back and asks the node for those blocks again, so the requests depend on where you were paid. It costs nothing but time, and a scan that stops for it says so and is simply run again (docs/design.md section 7). A scan asks for a window's blocks together and processes them after (Story 22.10), so inside a window no request waits on what your wallet found; the gap between two windows still shows how much work the last one took, which grows with the payments in it. No delay is added (docs/wallet/wallet-ux.md rule 3).

## What `list` shows, and whose word it rests on (Story 21.21, D-835) `[CANDIDATE]`

`list` asks no node. It prints what this wallet's own scan found, and its last line names the block the scan reached and the node it read from (the file records it; an older file says it does not). Notes found fewer than 1,440 blocks below that block are **arriving**: spendable, but a reorganisation can still undo them. Deeper notes are **settled**. Each class has its own total, and the list has the total of both. A send takes a settled note when one can pay, and an arriving one only when it must. A change note says it is your own. The 1,440 is the chain's rewind cap, defined in `docs/mechanisms.md` section 2. `docs/wallet/wallet-ux.md` section 4.8 has the full text.

`send` and `sweep` print the recipient (the two ends of the address, and a fingerprint of all of it), amount, fee, owed, city and change before they prove anything. At a terminal they then wait for you to type `yes`; anything else stops there, and nothing is proved or sent. Before you pay, compare the fingerprint with the payee, by phone or in person: `agc-wallet address` shows theirs. Equal ends are not enough, because two addresses can be made to share them. A payment cannot be taken back. With no terminal on standard input, or with `--yes`, they do not ask.

## What this wallet does not defend

The wallet protects its file on disk. It does not protect you from malware running as your user, from someone who can read your computer's memory, from a swapped wallet or prover program, or from a computer shared with someone hostile. The details are in [`docs/security/wallet-threat-model.md`](../docs/security/wallet-threat-model.md).

## Reaching your own node from another device: an SSH tunnel (Story 21.24a, D-835) `[CANDIDATE]`

Your wallet trusts its own node (D-803). A node's wallet door listens on the node's own loopback (`127.0.0.1:18142`). From another device, the supported way to that door is an SSH tunnel. Nothing here clears I-9.

**1. The commands.** On the device with the wallet:

```
ssh -N -L 18142:127.0.0.1:18142 -o ExitOnForwardFailure=yes -o ServerAliveInterval=5 -o ServerAliveCountMax=3 -o BatchMode=yes -i ~/.ssh/KEY USER@NODE_HOST
agc-wallet scan --node 127.0.0.1:18142
```

The first time, run it once WITHOUT `-o BatchMode=yes`, so that `ssh` can show the node's fingerprint and ask (section 2): `BatchMode` forbids every prompt, so on an unknown host it fails with "Host key verification failed". If your key has a passphrase, load it into `ssh-agent` first, for the same reason. Run the tunnel only on a device you alone use: any other user of that device can reach the local port. The choices are yours. The first `18142` is the local port: any free port, and then the wallet's `--node` names that port. Use a key, not a password (`BatchMode=yes` refuses a password prompt, so a missing key shows at once). `ServerAliveInterval` and `ServerAliveCountMax` make a dead link end the process in about 15 s. When the tunnel dies, `ssh` exits: start it again, and re-run the wallet command. A wallet command run while the tunnel is down fails to connect; it never goes around the tunnel. Never add `-g`, never set `GatewayPorts yes` for this host, and never write a `0.0.0.0` bind (`-L 0.0.0.0:...`): either one lets other machines on your network use your tunnel. The wallet gives no `--allow-plaintext` here, because it needs none. This is the form the project's own two-host harness uses (`testnet/scripts/agcnet.py` `open_tunnels`, `testnet/scripts/hostplan.py` `tunnel_argv`).

**2. Why it is safe.** The link is encrypted, and `ssh` checks the node's host key. The first time you connect, `ssh` shows the key's fingerprint and asks. Do not just say yes: compare it with the fingerprint you read on the node itself (`ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub` there). If `ssh` later warns that the key CHANGED, stop: do not delete the line to make the warning go away until you know why. To the wallet the node is `127.0.0.1`, which the wallet accepts without a flag (it is literally loopback). A test pins the wallet's side of this (the address check, not an ssh run): `story_21_24a_` in `wallet/tests/story_21_24a.rs`.

**3. What `--allow-plaintext` gives away.** Without the tunnel, a node address that is not loopback is refused: *"this connection would be unencrypted beyond this machine; pass --allow-plaintext to accept that"*. The flag accepts exactly that. The whole conversation is in the clear to anyone on the path: which payments the wallet watches, which notes it scans, its tip, what it submits. And the node's answers can be rewritten by anyone on the path (Story 21.14's rewriter shows it, DW-1929), so a second node does not help when one rewriter sits in front of both. It is acceptable in a lab, on a network you own end to end, with no real balance. Never with a real balance.

**4. What the tunnel does not give.** It does not make an untrusted node trustworthy. It protects the link and names the machine; it says nothing about what that machine's node tells you. The wallet trusts its own node (D-803); use a node you run, and a second node of your choosing for a cross-check.

## Reaching your own node over TLS with its certificate pinned (Story 21.24b, D-835) `[CANDIDATE]`

The second way, for a holder who does not want a tunnel. Nothing here clears I-9. **When to use it instead of the tunnel:** the tunnel needs an SSH account on the node's machine and a process kept running; the pin needs only the node's TLS port and one hash you read once. The tunnel's protection comes from `ssh`'s host key, the pin's from the node's certificate. Either is good; use one, never `--allow-plaintext` with a real balance.

**1. Read the pin on the node** (not over the network you are protecting). The node's certificate is the file its TLS identity was made from (`server.pem`, in the node's gRPC TLS config directory; the node makes it itself, self-signed, and it names only `localhost`, `127.0.0.1` and `0.0.0.0`). The line that prints its SHA-256 in the form the wallet takes:

```
openssl x509 -in /PATH/TO/NODE/cert.pem -outform DER | sha256sum
```

(`openssl x509 -in cert.pem -noout -fingerprint -sha256` prints the same hash with colons, after `sha256 Fingerprint=`; give the wallet only the 64 hex digits (colons are fine; drop the `sha256 Fingerprint=` prefix, and the trailing `-` that `sha256sum` prints).)

**2. Give it to the wallet.** `agc-wallet scan --node https://192.168.1.20:18142 --node-cert-sha256 HASH`. An `https://` address is accepted ONLY with `--node-cert-sha256`; without it the wallet refuses by name, as before (*"https:// is not supported ... an https:// node address is accepted only with the node's certificate pinned"*), before any connection. With the pin the wallet needs no `--allow-plaintext`, and the two do not combine; an `http://` address with a pin is refused with its own message (the pin applies to every node address of the command, `--second-node` too). **The pin replaces name checking:** the wallet judges no name, no chain and no expiry, only that the SHA-256 of the certificate the node presents is the pin (and that the node holds that certificate's private key, by the handshake's own signature). So a LAN address the certificate does not name works.

**3. The node's username and password.** If the node asks for its one basic username and password, write `username:password` on one line in a file only you can read and name it with `--node-auth-file FILE`, or put it in the environment variable `AGC_NODE_AUTH`. It is never an argument (`ps` shows arguments). The wallet sends it only over a connection that passed the pin check, never over plain `http` (it refuses credentials given without a pin), and never prints it.

**4. A wrong pin.** A certificate that is not the pinned one fails the handshake, so the wallet has sent no request and no credential; it says *"the node's certificate does not match your pin ... the certificate it presented has SHA-256 ..."* with both hashes. Either this is not your node, or its certificate was made again: read the hash on the node yourself before you change the pin.

**5. What the pin protects, and what it does not.** It protects against a reader on the path and against anyone who answers in place of your node. It does not protect against an attacker who holds the node's private key (then the certificate is theirs too), or against a node you should not trust (D-803: use a node you run). A reinstall that makes a new certificate makes your pin wrong: the wallet refuses until you read the new hash, and a pin you wrote down nowhere is lost with the old certificate. The wallet connects again, and pins again, on every call (DW-270's other clause, not changed here). The tests are `story_21_24b_` in `wallet/tests/story_21_24b.rs`; the two-host leg is Story 21.30. The crates added for it: `rustls` 0.23.46 (ring provider), `tokio-rustls` 0.26.4, `rustls-webpki` 0.103.16, `rustls-pki-types` 1.14.1, `ring` 0.17.14, `untrusted`, `cc`, `shlex`, `find-msvc-tools`, `log` (the node's own versions), with `tower` (util) and `hyper-util` (tokio) features switched on; `cargo audit` and `osv-scanner` on `wallet/Cargo.lock` were not run (owed to the end of the no-test window).

**5. TLS.** Story 21.24b: `https://` with a pin you give (section above); `http://` stays as before. DW-270's TLS clause is closed; its reconnect clause is not.

## A receipt: handing over proof that a payment sits in a block (Story 21.26b, D-835) `[CANDIDATE]`

`agc-wallet receipt PAYMENT` (PAYMENT is the name `agc-wallet sent` shows) writes `PAYMENT.agcreceipt` beside the wallet file, never over an existing file. It holds the opening of the recipient's output (the address's two keys, the amount, the randomness seed, the stamp; only the first key `pk` is covered by the commitment, the second, `pk_d`, is carried but not checked), the block height and hash this wallet's own scan recorded, and the inclusion evidence the wallet kept in `archive/`. It refuses, by name, a payment this wallet has no record of, one its own scan never recorded in a block (a receipt of that would be a node's word, not a block this wallet read), and one it holds no evidence for. It never writes the seed, a spending key or the opening of the change output.

`agc-wallet check-receipt FILE --node HOST:PORT [--second-node HOST:PORT]` needs no wallet and no passphrase. It reads the file strictly (every length checked, the version, no byte left over), recomputes the commitment from the opening with this wallet's own function, checks that the evidence hashes to the header's body root and the header to the block's hash, then asks the node YOU name for that block (`GetAgcEncryptedOutputs` for the one block: its hash and where its leaves start) and for the two adjacent leaves of the payment (`GetAgcCiphertexts`, two positions: the cheapest read that proves the leaf, not the whole block). It says on whose word the block stands (your node alone, or your node and your second node), and says plainly that it checks no proof of work. `--allow-plaintext`, `--node-cert-sha256` and `--node-auth-file` apply to both nodes exactly as for the other node commands (they are read process-wide before the command runs). With `--second-node`, both nodes must find the commitment at the same leaf, and the same address twice is refused. With no `--node`, nothing is checked and the command refuses.

**What a receipt proves:** a payment of the amount to the address's first key `pk` sits in the block; the second key `pk_d` is not covered by the commitment and is not checked. **It does NOT prove who paid:** the payer and the recipient both hold the opening, so either can make the file; binding the payer needs a signature construction, which is out of scope. **It does NOT prove that the coin can be spent:** a dishonest payer can pay the same output twice; the two are one coin, and each payment has a receipt that checks. A merchant hands goods over on their own wallet's scan, never on a receipt. **What it reveals** to whoever holds it: the link between one leaf of the block and the address's first key and the amount. Later spends of that coin stay unlinkable, because a nullifier needs the spending key, which no receipt holds. The file is not secret, but hand it only to the people the question is for.

The format (`receipt.v1`, little-endian) is written in the doc comment of `wallet/src/receipt.rs`: magic `AGCRCPT`, a version byte, the network byte, `pk` (32), `pk_d` (32), amount (8), rseed (32), stamp (4), commitment (32), height (8), block hash (32), first leaf (8), then the evidence (header, the two id lists, the coinbase, five list roots, position, list).

## The archive keeps what the node said, and can be compared with a second node (Story 21.11, D-835, D-836) `[CANDIDATE]`

An archive record (format 2) keeps, for each node asked, `spent_by`, `pending_is`, `conflict_seen` and `safe_depth` as the node sent them, with the node and the tip height they were said at. A record from before (format 1) has none of them and reads them as *unknown*, never as a node's "false". A record is bounded at 512 KiB of text; one over it is refused at write by name and the payment stays in the outbox. An inclusion evidence keeps each id list whole up to 16 KiB; a longer list is cut to its count, the sha256 of the whole list and 16 ids each side of the payment's position (`payment_ids_cut`). After the cut the wallet can show the header, the block hash, the position, the list roots and that the payment's id sits at its position; it can no longer recompute the block's body root, so `receipt` refuses such a payment ("holds no evidence").

`agc-wallet compare-archive --node HOST:PORT --second-node HOST:PORT` asks both nodes for the stripped headers of one range the wallet chooses, covers every archived payment's block and a whole 128-block window of other blocks on each side (requests are aligned windows), and compares block hashes and note roots height by height, naming the first height where they differ and whose word each side is. Neither node is sent a payment, its nullifier, its id, its commitment or a height a payment chose. Two nodes that agree are not proof; two that differ show that one is wrong, not which.

## Two nodes means two, as far as a wallet can tell (Story 21.23, D-835, D-836) `[CANDIDATE]`

With `--second-node` the wallet resolves both addresses and compares them as endpoints, not as spellings: `localhost:18142` and `127.0.0.1:18142` are one node and are refused. Two loopback addresses are said to be one machine and one operator whatever their port (two nodes on one machine show nothing about independence). The nodes' own `Identify` keys are compared too; this catches a misconfiguration only, since a proxy relays the key and one operator can run two keys. `status` and `scan` then compare the two nodes by block hash and note root over whole header windows ending at their common tip, at every run, whatever the first node said of any payment, and name the first height where they differ; the second node is sent range requests only, never a payment, its id, its nullifier, its commitment or a block a payment is in. **What this cannot show:** one operator running two nodes, or one intermediary on two plaintext links (Story 21.14's rewriter), still passes; two nodes that agree are not proof. The answers are Story 21.24b (a pinned certificate) and Story 21.32 (the names).

There is no command that undoes an archived payment: a spent mark is a fact at a height (Stories 21.9 and 21.19), and a rollback or `rescan` undoes it.

## A payment your node kept from you: `check-blocks` `[CANDIDATE]`

The note tree covers each output's commitment, not the view tag, the ephemeral key or the ciphertext your wallet finds its payment with. A node can serve one of those bent, with the true note root, and `scan` then misses the payment and says nothing. To check for this:

`agc-wallet check-blocks --node HOST:PORT [--from H] [--to H]`

It reads the whole blocks from block 1 (or `--from`) to the last block you scanned (or `--to`). It checks that every byte of each block matches the block your wallet scanned, and tries each payment with your keys, as the scan does. If a block holds a payment your wallet does not have, it says which block, and the command fails: do not trust the node you scanned from, and `rescan` against another node. It changes nothing in your wallet file. It reads every block in the range, so the node learns the range you ask for, and nothing about which payments are yours.

Any block it cannot check is an error with the block's height, never a pass. The node must allow `get_agc_block_range` in `grpc_server_allow_methods` (it is off by default). A pruning node cannot serve old blocks. With `--from` above 1, a payment whose payer first paid you below that block, and was hidden then, is not found.

**What it does not show.** No proof of work is checked, so a node that made up a whole chain, and that you also scanned from, still misleads you. It does not check which coins are spent. Coinbase, Foundation and release notes are left to `scan`, which checks each one itself. A payment its sender made with a wrong tag or a broken ciphertext is not found.

## Where the full statement is

The security target, with every primitive, its assumption, its level, how long each secret must stay secret and these two accepted limits in exact words, is [`docs/security/crypto-assumptions.md`](../docs/security/crypto-assumptions.md). It is a target, not an audit.
