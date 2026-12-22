# The wallet's local threat model

> `[CANDIDATE]`, written 2026-11-14 (Story 16.10). **A statement of what the wallet defends and what it does not, not a security claim.** Nothing here is audited and nothing clears I-9. It covers the machine the wallet runs on. The wallet's trust in its NODE is a different document question (D-803, Story 16.6); the chain's own threats are `docs/design.md`.

**Privacy.** What each party learns about a holder (the chain, the other party, an address holder, the wallet's node and second node, a peer, the social layer, whoever holds the device), and which decision accepts it, is in [`design.md`](../design.md) §7, "The privacy statement" (Story 22.29a, `[CANDIDATE]`). This page makes no privacy claim of its own.

## Assets

| Asset | Where it lives | Why it matters |
|---|---|---|
| `sk` (the spending secret), derived from the seed | the encrypted store (`wallet/src/store.rs`: Argon2id, XChaCha20-Poly1305, mode 0600); in memory while the wallet runs | whoever has it spends every note |
| `ivk` (the incoming view key) and `esk` (one per transaction) | memory while a payment is built or a chain is scanned | `ivk` reads every note sent to the wallet; `esk` reads what it sent |
| The witness | built in memory (a `Zeroizing` buffer), sent to `agc_prover` on its stdin, never in a file, an argument or the environment | it holds `sk` |
| The store file | disk | notes, nullifiers, the seed entropy and, since Story 21.26a, the record of the payments built (whom each pays, how much, the recipient output's opening: `docs/wallet/wallet-ux.md` section 6.8), all encrypted at rest |
| `agc_prover` and the two key pairs in the assets directory | disk (`AGC_PLONK_DIR` or `~/.agc-plonk`) | the program that is handed the witness |

## The prover is trusted with `sk`

⛔ **`agc_prover` receives the witness, so it holds `sk`, and it chooses the proof's blinding.** A malicious (or bug-bearing) prover can therefore leak `sk` INSIDE a proof that still verifies: the wallet's own verifier check accepts it, and no network sandbox closes that channel, because the leak is in bytes the wallet then publishes. **The sha256 pin of the binary (`AGC_PROVER_SHA256`, `toolchain/pins.env`) is the only defence**, and its strength is that of the pin's provenance (Story 16.11: whether the binary reproduces on another machine). The blinding's randomness source is itself unread (DW-825, open, Story 14.10).

What the user must therefore do: build the prover with `circuits/plonk/cmd/agc_prover/install.sh`, which builds from the committed sources and compares the result to the pin (and fails on a mismatch). **Never fetch a prover binary** from anywhere else; a binary that happens to match the pin is the pinned one, and one that does not is refused by the wallet by name.

## Attackers in scope

| Attacker | Verdict | What defends it, or what is left |
|---|---|---|
| **Another local user** (a different uid on the machine) | **Defended** | The wallet refuses an assets directory, or a prover file, that another non-root user owns or that has a group or other write bit (`AssetsDirUnsafe`, one rule: `unsafe_reason` in `wallet/src/plonk_prover.rs`), before any file in it is read. The store is mode 0600. Left: root can do anything; the directory's PARENTS are not checked (a parent another user can write lets them rename the whole directory away: the sealed copy still defends the binary, but a swapped key file is caught only by its hash); and the two key files get the hash and the prover's own re-hash, not the owner and mode rule. A group-writable directory is refused even when the group is the user's own private group: `chmod go-w` it (`install.sh` makes it under the umask, so a 002 umask makes 0775). |
| **A local attacker who can swap or rewrite files between the hash and the run** | **Defended on Linux; NOT defended on any other Unix** | The wallet writes the very bytes it hashed into a sealed anonymous file (`memfd_create`, write, shrink and grow seals) and executes THAT descriptor. A rename over the path, a rewrite in place or a symlink flip after the hash changes nothing that runs (`wallet/tests/plonk.rs`, `story_16_10_*`). If the sealed copy cannot be made the wallet refuses by name (`SealedCopyFailed`) and never runs the path. **A non-Linux Unix cannot execute a descriptor: it runs the path after the owner and mode checks and has NO swap defence.** (Untested there: no such target is built today.) The keys are different: the prover re-hashes the key bytes it reads (`pk_hash_mismatch`), so a key swapped after the wallet's hash is still refused by name. |
| **The same user's other processes** | **NOT defended** | A process of the same OS user can read the wallet's memory and files, `ptrace` it, replace the wallet binary, or rebuild the wallet with another pin. The OS user is the trust boundary; the wallet does not try to be stronger than the account it runs in. |
| **Swap and hibernation** | **NOT defended** | Neither the wallet nor `agc_prover` locks memory, so `sk` and the witness can reach a swap file or a hibernation image. Zeroing is best effort (the witness JSON passes through ordinary `String`s while it is built). DW-824, DW-818. |
| **Core dumps** | **Partly** | `agc_prover` disables its own (`RLIMIT_CORE` 0, no traceback). The wallet process does not, so a crash of the wallet can write `sk` to a core file. DW-818. |
| **Timing, from a co-resident local process** | **Out of scope, stated** | `ark-ec`'s scalar multiplication is variable-time and `ivk` and `esk` are secret (DW-814). A timing attacker sharing a phone or a laptop with the wallet is not defended against. |

## The files beside the wallet (Story 22.14, D-836, L16) `[CANDIDATE]`, not an audit

Beside the wallet file sit `outbox/`, `outbox/refused/`, `outbox/abandoned/` and `archive/` (and `.unanswered` markers). Before Story 22.14 they held every payment's bytes and the archive's record of the node's address, answers and evidence in the clear, under a file name that was the first 8 bytes of the sha256 of the payment. Since the story each payment file and each archive record is **sealed under a key derived from the seed** (XChaCha20-Poly1305; `wallet/src/seal.rs`), and a payment file is named by a **keyed hash** of its bytes (`seal::keyed_name`), so a name cannot be matched against the payments of the chain. The wording is "sealed under a key from the seed", and none of it is audited.

| Attacker | Verdict | What defends it, or what is left |
|---|---|---|
| **A person who holds the device and has not the passphrase** (finding L16) | **Partly defended** | The recipient, the amount, the city, the nullifier and every commitment of a payment are not readable from the files, and the archive's record of the node's address and answers is not either. **What stays in the clear, and why:** that each file exists and the **counts** of them (a directory listing needs no key); their **sizes** (a sealed payment is 45 bytes longer than its wire, so a one-input, a two-input and a first payment are told apart by size: padding every file to one length would cost bytes the hobbyist pays, the founder's first priority, so the room decides whether it is worth it); their **times** (the file system keeps them); **which directory** a file sits in (`refused/`, `abandoned/`, `archive/` say what the wallet did with it); the names of the `.unanswered` markers (a marker is named after its payment's file); the wallet file's own name. The key comes from the seed, so a person who holds the seed reads them; a person who holds the passphrase and the device reads the wallet file too. |
| **Another local user** (a different uid) | **Defended, as before** | Files are mode 0600 in a 0700 directory. Sealing adds a second wall: a user who defeats the mode (root, a backup that ignores modes) still reads sealed bytes. |
| **A file written before Story 22.14** | **NOT defended** | It stays plain. Every command reads it as it is and **never rewrites it** (a `reseal` command is a ledger item with its trigger: a wallet that holds real payments in the clear; none exists before genesis). |
| **The shell and the process list** | **Partly defended** | `--to`, `--amount`, `--city` and `award-pk --c` as arguments are visible to every other user of the machine while the command runs, and a shell may keep them in its history. `--details-stdin` (for `send` and `award-pk` only) takes them from standard input, after the passphrase, one `KEY VALUE` line each. **Still arguments:** `city set`'s value (a public roster choice), every `--node` address and `--wallet`'s path. |

What the store keeps of a payment is unchanged: its id there (`sent`, `receipt`) is still the first 8 bytes of the sha256 of the payment, in the encrypted wallet file only, and it is no longer a file's name.

## Out of scope

A rooted device, a malicious operating system or kernel, a hostile hypervisor, and hardware attacks (cold boot, bus probing, side channels in the CPU). If one of these holds, so does the wallet's key.

## What stays open, and why

DW-818 (secret copies not zeroized), DW-824 (memory not locked) and DW-814 (variable-time arithmetic on secrets) STAY OPEN in the ledger. This model names a same-user process, swap and a core dump as out of scope or partial; **each entry reopens as work if the project decides the wallet must defend them.** DW-817 and DW-823 (the hash-then-run gap and the writable directory) are closed by Story 16.10; the remedy not taken, starting the prover without network, would not close the leak above, which is why the pin is the control.

## Where the code is

`wallet/src/plonk_prover.rs` (`unsafe_reason`, `PinnedProver::verified`, `VerifiedProver::run`), `wallet/tests/plonk.rs` (`story_16_10_*`), `toolchain/pins.env`, `circuits/plonk/cmd/agc_prover/install.sh`.
