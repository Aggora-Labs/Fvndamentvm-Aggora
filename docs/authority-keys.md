# Authority keys

**Status.** `[CANDIDATE]`. Written 2026-11-14 by Winston for Story 16.8; Heiko reads it (the Reader's record at the end). It is a custody and loss record, **not an audit**, and nothing here clears I-9. No external review has happened.

**What this is.** AGC has three kinds of key that the chain obeys and that belong to no ordinary holder. This page says, for each, what it signs, what it cannot do, how it is made, who holds it, how it is backed up, what a thief can take, how fast anyone would see it, and what we do about a loss or a theft. A fourth section covers two of those keys together, because since D-812 they co-sign every city re-key.

**Constants.** Every constant here is **quoted** from `docs/mechanisms.md` §2, which is the only place one is defined. Where a figure is derived here, the arithmetic is shown. The two re-key values (3 epochs, 1 epoch) are `REKEY_DELAY_EPOCHS` and `REKEY_VALID_EPOCHS` in §2 (D-812; written there by Story 16.24).

**Block time.** The code and §2 still say 120 s blocks (D-805 §7). Story 1.25 moves AGC to 60 s and keeps every wall-clock length. So "about a day" and "about a month" below stay true; the block counts double (D-810 §4: the first-release depth stays about a day, 1,440 blocks at 60 s).

---

## 0. The keys at a glance

| Role | Networks | Keys | Signs | Threshold | Public half |
|---|---|---|---|---|---|
| City key | MainNet | **28,414** distinct **hybrid** keys (Ed25519 ‖ SLH-DSA-SHA2-128s, 64 bytes each; Story 23.3), one per roster city (`CITY_COUNT`, §2) | that city's awards and cancellations | one key per city, no m-of-n (`docs/mechanisms.md` §5 item 1) | `Resources/city-signing-keys.bin` (28,414 rows of 64 bytes), pinned by `CITY_KEYS_SHA256` (`node/base_layer/core/src/chain_storage/city_keys.rs`). ⚠️ Today a **placeholder** nobody can sign with |
| Foundation signer | MainNet | one **hybrid** key (64 bytes; Story 23.4): the Ed25519 half is the founder's key (D-210), fingerprint `SHA256:E4O8ir9+D3hBT3J10Zr+ZBxQ3oIGr6MSmr2PoVJKvtI`; the SLH-DSA half is a **placeholder nobody can sign with** until Story 23.8 | Foundation payments, term decisions; half of a re-key | 1 of 1 (`FOUNDATION_SIGNER_THRESHOLD`, §2) | Ed25519 half: `Public_keys/Mainnet_Keys/id_ed25519_foundationKey.pub`; SLH-DSA half: `SHA-256("AGC/v1/placeholder-foundation-slh" ‖ network byte)` (`foundation.rs`) |
| Founder checkpoint key | MainNet | one **hybrid** key (64 bytes; D-801, Story 23.5): the Ed25519 half is the founder's key, fingerprint `SHA256:Dp+ggpVRZlbNhtRk6UWW4RUkVZzthNBsdbw+KtNW6gU`; the SLH-DSA half is a **placeholder nobody can sign with** until Story 23.8 | founder checkpoints; the other half of a re-key | 1 of 1 (D-801 item 1) | Ed25519 half: `Public_keys/Mainnet_Keys/id_ed25519_checkpointKey.pub`; SLH-DSA half: `SHA-256("AGC/v1/placeholder-founder-slh" ‖ network byte)` (`consensus_constants.rs`) |
| The pair | MainNet | the two keys above, used together | a city re-key (D-812 item 3) | both, under two domain tags | (as above) |
| TestNet's own keys | TestNet | its own Foundation key, its own checkpoint key (D-212), and 28,414 test city keys (Story 6.7, not built) | the same messages, on TestNet only | 1 of 1 each | `Public_keys/Testnet_Keys/` |
| LocalNet keys | LocalNet | published, worthless keys for all three roles | the same messages, on LocalNet only | 1 of 1 | in the source (§8) |

**Hybrid keys (D-844, 2026-12-05).** Every key in this table is a **hybrid** key, Ed25519 AND SLH-DSA-SHA2-128s: a 64-byte public key and a 7,920-byte signature, **quoted** from `docs/mechanisms.md` §1.5, which defines the scheme. The per-award key `k1` and users' keys are not in scope. **Story 23.3 landed the CITY keys** (the 28,414 genesis keys, a term decision's ADD key and a re-key's new key; an award and a cancellation carry the 7,920-byte signature), **Story 23.4 the FOUNDATION signer** (a Foundation payment, a term seal and a re-key's Foundation half; at most two signatures an item) and **Story 23.5 the FOUNDER checkpoint key** (a checkpoint, at most four signatures, and a re-key's founder half, exactly one). ⛔ **On MainNet and TestNet the SLH-DSA half of the Foundation signer and of the founder key is a placeholder for which nobody holds a secret. So no Foundation payment, term decision or city re-key can be accepted there, and no founder checkpoint can be produced or verified there, until Story 23.8 puts the halves of the founder's new keys in.** The change concerns the authority keys only: the payment proof and the note key exchange still fall to a quantum computer. `[CANDIDATE]`.

**Story 23.8 replaces the WHOLE key, not one half.** The founder makes NEW hybrid Foundation and founder keys for MainNet and TestNet offline with `agc_sign keygen` (D-844 item 8; §1a). The four Ed25519 keys named in this table and in §7 are then history, and their `ssh-ed25519` files are kept as history (Story 23.8).

**The public file of a hybrid key** (Story 23.6) is one line, `agc-hybrid-v1 <ed25519 public key, 64 hex> <slh-dsa public key, 64 hex> <role> <comment>`: lower-case hex, single spaces, a role (Story 23.6a: `unnamed`, `foundation`, `founder` or `city`; `unnamed` is a LocalNet throwaway) and a comment of 1 to 128 printable ASCII characters. A line with no role word is refused. An `ssh-ed25519` line is refused for an authority key: it holds one half of what the chain requires. **Its fingerprint** is `SHA256:` and the unpadded base64 of SHA-256 over the 64 bytes of the key; `keygen`, `city-key-public` and `fingerprint --pub FILE` print it (the last from the public file alone: no store, no passphrase). The role is not part of the fingerprint. ⚠️ The fingerprints in the table above and in §7 are `ssh-keygen -l` fingerprints of the Ed25519 half alone; the two forms do not compare. **Until Story 23.8 commits hybrid files**, the committed `ssh-ed25519` files still pin the Ed25519 half of the node's keys (the tests of `foundation/tests.rs`).

---

## 1. Rules for every authority key

1. **Signing is offline.** A private key is used on a hardware signer or an air-gapped machine. ⛔ **No authority key ever sits on a web server** or on any machine that faces the internet (D-45 §4: "a hardware token, never on the machine that serves the website"; D-812 item 1; `docs/decisions/payout-design-statement.md` T.5).
2. ⛔ **The Foundation key and the founder checkpoint key are NEVER on one machine, in one place, or with one person at one moment** (D-812 item 7). This holds for every copy and every backup of either key. A courier, a safe, a laptop or a signing session that would hold both at once is not allowed. Why: with both, a thief can freeze every city and take over its key (§5).
3. **No private half in the repository.** `.gitignore` refuses everything in `Public_keys/` except `*.pub` (D-212 §5.0). Checked 2026-11-14: `Public_keys/Mainnet_Keys/` and `Public_keys/Testnet_Keys/` hold only the four `.pub` files.
4. **The signer builds the chain's bytes with the verifier's own function.** `ssh-keygen -Y sign` makes an SSHSIG, which the chain does not accept (D-210 item 4; D-231 §2 (4)).
5. **Every signature is bound to its chain.** Each signed message starts with the chain prefix of `docs/mechanisms.md` §1.2, which carries the network's genesis hash. A signature made on one network verifies on no other (D-212 §2).
6. **No key serves two roles or two networks.** The Foundation key is not the checkpoint key (D-210 item 3). TestNet uses neither MainNet key (D-212 §4). A key once used by any city, signer or earlier re-key can never be assigned to a city again (D-814 §1 (f)).
7. **Under D-844 (built for the city keys, the Foundation signer and the founder key), a signature needs both halves.** The hybrid signature of `docs/mechanisms.md` §1.5 verifies only if both its Ed25519 and its SLH-DSA half do. Rules 1 to 6 hold for both halves of a key; "never used again" (rule 6) applies to each half (D-844).

---

## 1a. The sealed key store, `keygen` and the clear-seed rule (Stories 18.19, 23.6 and 23.6a, `[CANDIDATE]`)

**The rule.** On **MainNet and TestNet** a signing tool reads a private key from a **passphrase-protected key store** and from nothing else. A clear key file is refused by name, before any other input is read, with the policy check on or off. On **LocalNet**, whose keys are published or throwaway, a clear file still works. A store has one of two versions, and **neither serves for the other**:

| Store | Holds | Made by | Read by | LocalNet clear form |
|---|---|---|---|---|
| version 2 (210 bytes) | a **hybrid** key and its **role**: every authority key (a city's, the Foundation's, the founder's) | `agc_sign keygen` | `award`, `cancel`, `foundation-pay`, `term-seal`, `checkpoint`, `rekey-sign-foundation`, `rekey-sign-founder`, `city-key-public`, `agc_checkpoint sign` | a file of 160 hex characters (Ed25519 seed ‖ SLH-DSA material) |
| version 1 (129 bytes) | one Ed25519 seed: an award's chain key `k1`, which D-844 leaves out | `agc_sign key-seal` | `sync` | an unencrypted OpenSSH private key, or 64 hex characters |

A version-1 store given to an authority command is refused: the key must be re-made as hybrid. A version-2 store given to `sync` is refused. **No output of either tool is written over a sealed store**, any store, by whatever path it is named. ⚠️ **A limit:** a store records no network. `key-seal` and `keygen` take `--network` at their word, so `key-seal --network localnet --seed-file <a real key>` reads that clear file and makes a store that signs anywhere. **Never name `localnet` to `key-seal` or `keygen` for a real key, and never make a clear file of a real hybrid key.** ⭐ **One use of `localnet` with a real key is allowed (Story 23.6a): the test signature of §1b step 5**, made from the sealed store and bound to LocalNet by the chain prefix. For `keygen`, `--network` sets the default comment and says whether `--role` is required: a version-2 store signs for whatever network the signing command names. **The role** is what the key was made for. No signing command refuses a store for its role (the network's key set refuses a wrong key once compiled in), so the ceremony reads it (§1b). A store shows neither its role nor its public key without the passphrase, so name each file for what it holds (`foundation-mainnet.store`, with its `.pub` beside it).

**The store** (`node/applications/agc_node/src/key_store.rs`, which gives the layout). A 49-byte header (magic, version, argon2id parameters, 16-byte salt, 12-byte nonce), then the plaintext encrypted with ChaCha20-Poly1305 under a key derived from the passphrase with **argon2id**; the header is the associated data, so any edit is refused. Version 1 seals the 32-byte seed and its public key. Version 2 seals `Ed25519 seed 32 ‖ SLH-DSA seed material 48 (SK.seed, SK.prf, PK.seed) ‖ hybrid public key 64 ‖ role 1` (role byte `0` unnamed, `1` foundation, `2` founder, `3` city; any other byte is refused). On every open the tool re-derives the public key from the secrets (version 2: **both** halves) and refuses a store whose stored public key differs. Both versions have the same parameters: a new store is sealed at 256 MiB, 3 passes, 1 lane. A store weaker than **64 MiB, 3 passes, 1 lane** is refused even with the right passphrase (the memory and passes of RFC 9106 §4's second recommended option), as is one asking for more than 1 GiB, 16 passes or 16 lanes. A new passphrase has at least 12 bytes. ⚠️ Twelve bytes is a floor, not a recommendation: whoever holds a copy of a store can guess at it offline for as long as they like, so use a long random passphrase and treat a store as a secret.

**Making a hybrid key** (on the offline machine, §1 rule 1; a real key is made by the ceremony of §1b):

```
agc_sign keygen --network mainnet --role foundation --out foundation.store --pub foundation.pub --comment "AGC MainNet Foundation"
```

- `--role foundation|founder|city` is **required on MainNet and TestNet**, and judged before the passphrase is asked. On LocalNet it may be left out (`unnamed`). The role is sealed in the store and written in the public file.
- It draws both secrets from the operating system's generator. No argument, file or environment variable can supply a seed.
- It asks for the passphrase twice (or reads `--passphrase-fd N`), seals the version-2 store (mode 0600), reopens it and checks both public halves, writes the public file (§0), and prints that line and the fingerprint. It writes over nothing. It syncs the store, the public file **and the directory of each** before it reports success (DW-1697; `key-seal` does the same for its store): if one of these fails it removes the file, and if the public file cannot be written or synced it removes the store it just made too.
- **It refuses to run while any network interface other than loopback is up**, or when it cannot tell (`/sys/class/net/*/operstate`; `unknown` counts as up, as a working tunnel reports it; an interface that reports `down`, `notpresent` or `lowerlayerdown` passes, switched on or not). It looks before it asks for the passphrase and again after. `--i-am-offline-anyway` runs it and prints a warning. ⚠️ This catches a mistake; it proves no air gap. It sees nothing of Bluetooth, a serial link, another network namespace or a cable plugged in a minute later.
- The public file holds no secret. The store does, and so does every copy of it.
- **If `keygen` is interrupted** (a power cut) and leaves a store with no complete public file, delete what it left and run it again: that key has been published nowhere. If the public file of a key already in use is lost, `city-key-public` prints its 128 hex characters from the store: the first 64 are the Ed25519 half and the last 64 the SLH-DSA half of the `agc-hybrid-v1` line, and the role it prints beside the fingerprint is the line's role word.

**Testing a store, and its backup.** Opening the store re-derives both halves, so this check needs no signature. The ceremony also makes ONE test signature from each real store, **bound to LocalNet** (§1b step 5). ⛔ **Never test a real key by signing anything for TestNet or MainNet** (§12.3), and never make a clear copy of it to test it. The block's `city-key-public` also prints the fingerprint and the role on a line of its own: read them against the paper copy (§1b step 4). For a TestNet key name `testnet` in the block. On the machine that holds the store, paste the whole block; it asks for the passphrase and fails unless the store holds the key of the public file:

```
(
  set -euo pipefail
  pub=/absolute/path/to/the/public/file.pub          # the agc-hybrid-v1 file of the key this store should hold
  store=/absolute/path/to/the/store                   # then run the block again for the backup
  expected="$(awk '$1 == "agc-hybrid-v1" {print $2 $3}' "$pub")"
  [ "${#expected}" -eq 128 ] || { echo "could not read the key from $pub" >&2; exit 1; }
  got="$(agc_sign city-key-public --network mainnet --key-file "$store")"
  [ "$got" = "$expected" ] || { echo "MISMATCH: this store does not hold the key of $pub" >&2; exit 1; }
  echo "MATCH: the store holds the key of $pub"
)
```

**Backup.** A backup is a copy of the store file, with the passphrase kept so that the two are not lost or taken together. One copy holds both halves. Test the copy with the block above. Losing the store and its copies, or the passphrase, loses the key: there is no seed written down anywhere else and no recovery.

**The passphrase** is typed at a terminal prompt with no echo (twice for a new store), or read from a descriptor named by `--passphrase-fd N`. It is never an argument and never an environment variable, and the tool never writes it. A descriptor that is a **regular file or a directory** is refused, and so is one that is a **terminal** (what you typed there would be echoed: leave the flag out to be asked with no echo). ⚠️ The file refusal is a **guard against accidents** (`3< secret.txt`), **not a guarantee that no clear file is read**: a pipe fed from a file (`3< <(cat secret.txt)`) passes, because the tool cannot know what feeds a pipe. Keeping a secret off the disk is the operator's job.

**Making a version-1 store** (a `k1`). On MainNet and TestNet `agc_sign key-seal` refuses `--seed-file`: it takes the seed typed at the terminal (64 hex characters, no echo), or from a pipe (`--seed-fd N`: 64 hex characters on one line, or a whole unencrypted OpenSSH private key; what feeds the pipe is yours to control, see above). It creates the store with mode 0600 and writes over nothing. Then it **reopens the file it wrote** with the passphrase and checks its public half; only then does it report success and print the public half (on stdout). A file that fails the check, or a partial one, is removed. **Compare that public half with the published key before you delete or move any other copy of the key**: the tool proves the store holds what it was given, not that it was given the right key.

```
agc_sign key-seal --network mainnet --out k1.store              # type the 64 hex characters, then the passphrase twice; prints the public half
```

For a seed that is in a file, do **not** type a one-line version of the §12.3 block: use that block (it stops at the first failure, keeps the clear copy in memory, removes it also on failure, and compares the public half).

⚠️ **A seed that exists only as a passphrase-protected OpenSSH file** cannot be read by `key-seal`: the tool does not decrypt OpenSSH's own format. Sealing one needs a copy decrypted by `ssh-keygen -p -N ''` on the offline machine. Make that copy **only in memory** (a tmpfs such as `/dev/shm`, `umask 077`, swap off), pipe it in and remove it at once: **§12.3 has the block to use**. For that moment a clear copy of the key exists (DW-1175).

**What the store does not protect against.** The tool holds the seeds, the passphrase, the derived key and argon2's memory in buffers it wipes, and the SLH-DSA signing key wipes itself (`slh-dsa`'s `zeroize` feature; the node only verifies, holds no SLH-DSA secret and does not need it). It does **not** protect against swap, a core dump, a debugger, a keylogger, the prompt library's own line buffer, or copies a library leaves on its stack. Sign on a machine with swap off (`sudo swapoff -a`; `swapon --show` then prints nothing; `sudo swapon -a` turns it on again) and core dumps off (`ulimit -c 0`). **No hardware token is supported** (DW-1174, due at the launch ceremony, Story 7.4b). Unaudited; nothing clears I-9.

---

## 1b. The key ceremony (Story 23.6a, `[CANDIDATE]`; never run with a real key)

**What it is for.** A genesis key that is lost, substituted or swapped between `keygen` and the freeze cannot be repaired after genesis. This is the procedure for the **four keys** Story 23.8 compiles in: the Foundation key and the founder key, each for MainNet and for TestNet. The 28,414 city keys are not covered (§2.2: their ceremony is not written). Do the steps in order. A step that fails stops the ceremony.

**For the TestNet keys and seed the founder follows [`operations/testnet-key-sittings.md`](operations/testnet-key-sittings.md)**, which turns the steps below into commands to type. It differs in one place: where a laptop's radios cannot be removed, they are switched off with `sudo rfkill block all`. This is accepted for TestNet only. For a MainNet key the radios are removed or disabled in firmware.

### Step 1. The equipment

- An **amnesic live system**, booted from removable media: nothing it holds survives a power-off. **No internal disk is mounted.**
- **Swap off, no suspend and no hibernation, core dumps off.**
- **Wi-Fi, Bluetooth, cellular and tethers removed, or disabled in firmware.** The offline check of `keygen` does not see a radio that is not associated or a tether that is not configured (§1a), so removing them is the control. No network cable.
- **The stores live on removable media only**, never on a disk of the machine. Media used for this are used for nothing else.
- **The tool is built as §12.3's "Build integrity" says**, from a commit you have read, copied over with a hash compared on both sides.

```
sudo swapoff -a && swapon --show            # prints nothing
sudo systemctl mask sleep.target suspend.target hibernate.target hybrid-sleep.target
ulimit -c 0 && ulimit -c                    # prints 0; in EVERY shell that will run the tool
sudo sysctl -w kernel.core_pattern=core     # a core_pattern that pipes to a handler ignores ulimit; this one does not pipe
lsblk -o NAME,TRAN,RM,MOUNTPOINTS           # no internal disk has a mount point
ip -br link                                 # lo, and at most a wired port with no cable, DOWN
rfkill list                                 # prints nothing
sha256sum "$(command -v agc_sign)"          # of the agc_sign the later commands run: the same hash as on the build machine
```

### Step 2. The rehearsal

Run the **whole ceremony once with throwaway keys** on that equipment before any real key: steps 3 to 6, and step 7's comparison of paper, public file and store. Give each throwaway `--comment "REHEARSAL, throwaway"`. **Type every passphrase at the real terminal** (the prompt is what a test cannot run). Then destroy the throwaway files (wipe or destroy their media; deleting a file does not erase flash memory) **and the paper written in the rehearsal**, so that step 7 meets one paper for each key. **A rehearsal file is never committed.** Power off.

### Step 3. Each role

- **The Foundation key and the founder key are made on two machines, or with a power-off between them, and their media are never together** (§1 rule 2), the backups included.
- `keygen` **with `--role`**, the passphrase **typed**: ⛔ **never `--passphrase-fd`**. ⛔ **Never `--i-am-offline-anyway`**: if `keygen` refuses because an interface is up, remove the interface.
- A long random passphrase, a different one for each store.

**The Foundation's session** (its own machine, or its own boot):

```
agc_sign keygen --network mainnet --role foundation --out /media/<medium>/foundation-mainnet.store --pub /media/<medium>/foundation-mainnet.pub --comment "AGC MainNet Foundation"
```

**The founder's session** (the other machine, or after a power-off; never in the shell above):

```
agc_sign keygen --network mainnet --role founder --out /media/<medium>/founder-mainnet.store --pub /media/<medium>/founder-mainnet.pub --comment "AGC MainNet founder"
```

For TestNet the same two with `--network testnet`, TestNet in the comment and in the file names. Each role's session is its own run of steps 3 to 6.

### Step 4. The fingerprint on paper

From `keygen`'s output (the line after the public file's line), **copy the fingerprint to paper by hand, with the network and the role**. Then read it back against the file:

```
agc_sign fingerprint --pub /media/<medium>/foundation-mainnet.pub      # SHA256:... foundation AGC MainNet Foundation
```

The paper stays with the key's custodian. It is the one record of the key that no machine wrote.

### Step 5. A test signature from each store, verified

Bound to LocalNet by the chain prefix (`docs/mechanisms.md` §1.2): it verifies on no other chain, and the key is in no LocalNet set, so no node takes it. **Never submit it. Never make a test signature for TestNet or MainNet, and never a clear copy of the key.** Paste the **whole block**; it asks for the passphrase once, and it stops unless the signature verifies under the key of the public file.

For a Foundation store:

```
(
  set -euo pipefail
  store=/absolute/path/to/the/store
  pub=/absolute/path/to/its/public/file.pub
  key="$(awk '$1 == "agc-hybrid-v1" {print $2 $3}' "$pub")"
  [ "${#key}" -eq 128 ] || { echo "could not read the key from $pub" >&2; exit 1; }
  work="$(mktemp -d)"
  trap 'rm -rf -- "$work"' EXIT
  ones="$(printf '01%.0s' {1..32})"
  agc_sign foundation-pay --network localnet --no-policy-check --seq 0 --amount 1000000000 --to-pk "$ones" --purpose "key ceremony test" --expiry-height 1 --key-file "$store" --out "$work/test.hex" --yes > /dev/null
  agc_sign verify --network localnet --kind foundation-payment --key "$key" "@$work/test.hex"
  echo "MATCH: the store signs as the key of $pub"
)
```

For a founder store, the same block with these two lines in place of the `foundation-pay` and `verify` lines:

```
  agc_sign checkpoint --network localnet --no-policy-check --height 1 --hash "$ones" --key-file "$store" --out "$work/test.hex" --yes > /dev/null
  agc_sign verify --network localnet --kind checkpoint --key "$key" "@$work/test.hex"
```

### Step 6. The backup, read from the medium

A check made right after a copy can pass on bytes still in memory. So: copy, unmount, **power off**, boot again, then check.

```
cp -- /media/<original>/foundation-mainnet.store /media/<original>/foundation-mainnet.pub /media/<backup>/
sync
umount /media/<original> /media/<backup>
sudo poweroff
```

Boot the live system again, repeat step 1, mount the media, and run **§1a's block twice**: on the copy, then on the original. Both must say `MATCH`, and the `fingerprint` line each prints must be the paper's, with the role. Then the two media are put away apart from each other, the passphrase apart from both (§1a).

The public file holds no secret: carry **a copy of it** to the repository on a separate medium. A medium that holds a store never goes into a connected machine. On the receiving side, `agc_sign fingerprint --pub FILE` must print what the paper says before the file is committed. It is committed (Story 23.8) under `Public_keys/Mainnet_Keys/` or `Public_keys/Testnet_Keys/` as `foundation.hybrid.pub` (the Foundation) or **`checkpoint.hybrid.pub`** (the founder); under any other name the pin test of step 7 does not read it.

### Step 7. Before the freeze: four records agree, for each of the four keys

| Record | How it is read | Must show |
|---|---|---|
| the paper (step 4) | by eye | fingerprint, network, role |
| the committed public file | `agc_sign fingerprint --pub Public_keys/<Mainnet_Keys or Testnet_Keys>/<foundation or checkpoint>.hybrid.pub` | the paper's fingerprint; role `foundation` in `foundation.hybrid.pub`, `founder` in `checkpoint.hybrid.pub` |
| the compiled key | `(cd node && cargo test --release --locked -p agc_node --lib story_23_6_the_public_file_form_round_trips_and_refuses_ssh_ed25519)` on the commit to be frozen | `running 1 test`, and it passes: each compiled key is the committed file's, and each file has its place's role |
| the store | on the offline equipment (step 1), one role at a time, on two machines or with a power-off between the roles (step 3): §1a's block with `pub` set to a copy of the **committed** file | `MATCH`; the printed fingerprint and role are the paper's |
| the freeze gate (Story 1.28, D-919; a fifth check, not a fifth copy of the key) | `genesis/build.sh --freeze-gate mainnet` and `genesis/build.sh --freeze-gate testnet` on the commit to be frozen (or the manual CI job `freeze`, `the freeze job of .github/workflows/ci.yml`) | `freeze gate for mainnet: clean` and `freeze gate for testnet: clean`, exit 0: no Foundation or founder SLH-DSA half is a known placeholder and the city key table is not the placeholder. It says `clean` only after Story 23.8 (the Foundation and founder halves), Story 23.9 (MainNet's city table) and Story 6.7 (TestNet's own city table) |

**What the pin test refuses (Story 26.4, DW-2112, DW-2113).** While a compiled key is a PLACEHOLDER, its Ed25519 half is compared with the `ssh-ed25519` file and no hybrid file may exist. A real key has its hybrid file under exactly the name above, compared whole, with its role; its comment names its network; no 32-byte half serves two places; and no other file sits under `Public_keys/`. A missing or misnamed file fails by name. The commit that compiles a real key in also adds its place to `PLACES_WITH_A_REAL_KEY` in `keygen.rs`. The test runs in a build without the `localnet-foundation-signer` and `localnet-checkpoint-signer` features. The four file names are Story 23.6's; Story 23.8 keeps them or changes them together with the test. **The four fingerprints also differ from one another** on paper. Any disagreement stops the freeze.

⚠️ **What the freeze gate cannot know (Story 1.28).** `genesis/build.sh --freeze-gate <network>` reads the COMPILED constants (the manifest has no line for the founder key) and refuses a half that is a placeholder this repository makes: the Foundation's, the founder's or a city row's `SHA-256` of its public label, or all zero. **A random 32-byte string nobody holds is not recognised**, the Ed25519 half of a key is not judged at all (the gate reads the SLH-DSA half the story names), and a label is read by whether it says `PLACEHOLDER` (a real status text that quotes the word will read as stale), so `clean` is a tripwire against forgetting the placeholders, **never proof that a key is held**. What proves a key is held is the signature check of Story 23.8, the four agreeing records above and Story 23.9's rehearsal and record. `genesis/build.sh --freeze <network>` runs the gate first and then the whole build, and refuses `--no-vk`, `--no-toolchain-check` and an externally set `AGC_GENESIS_INNER` (D-921 item 2). LocalNet is exempt by network. The ordinary `genesis/build.sh --no-vk` never refuses: it prints each network's verdict (step 5c).

---

## 1c. The city key ceremony: the one tool for TestNet and MainNet (Story 6.7a, D-921, `[CANDIDATE]`; never run with a real seed)

⛔ **One tool, built once, for both networks** (D-921). It is `agc_sign`'s seven city commands, in `node/applications/agc_node/src/city_ceremony.rs`, and **Story 6.7 (TestNet's seed act), Story 6.8 (the social-layer stub's key handling) and Story 23.9 (MainNet's ceremony) call it; none writes a second derivation.** It makes no real seed or key by itself: it is run by hand, by the person the story names. The `[CANDIDATE]` mark stands until Story 1.12; nothing here clears I-9.

**What it derives.** For a network N (`testnet` or `mainnet`; LocalNet's keys are published and have their own derivation, so LocalNet is refused by name), a 32-byte master from the operating system's generator, and city `i` (a `u32`, little-endian):

| Half | Material | Domain tag |
|---|---|---|
| Ed25519 | `SHA-512(tag ‖ master ‖ i)[..32]`, the seed | `AGC/v1/<N>-city-ed` |
| SLH-DSA-SHA2-128s | `SHA-512(tag ‖ master ‖ i)[..48]`, `SK.seed ‖ SK.prf ‖ PK.seed` (FIPS 205 Algorithm 18) | `AGC/v1/<N>-city-slh` |

**The network is inside every tag**, so one seed gives different keys, on both halves, on TestNet and on MainNet: a TestNet key is never a MainNet key, and the chain prefix of `mechanisms.md` §1.2 already stops a signature made for one chain verifying on another. The independent check of the derivation is `node/scripts/city_seed_kat.py` (pure Python, no crate: eight known answers, both tag sets, both halves, the primitives proved against RFC 8032 and against the committed LocalNet table first) and `reference/phase1-math/examples/city_seed_slh_kat.rs` (a second SLH-DSA implementation); the node's own test pins the same eight.

**The seed store** is the sealed key store's **version 3** (107 bytes; `docs/authority-keys.md` §1a has versions 1 and 2): the master, the network, the range of cities (`--first`, `--count`) and the kind, sealed together under an Argon2id passphrase at the same floor. **Kind** is `real` or `rehearsal` (`--rehearsal`). A command that opens a store refuses one made for the other network, and a city outside its range, by name; a version-1 or version-2 store is refused as no seed, and a seed store is refused by every signing command as no key.

**The commands** (every one that opens a store takes `--passphrase-fd N`, `--i-am-offline-anyway` (TestNet and MainNet rehearsal stores only) and `--mainnet-ceremony`):

| Command | Does |
|---|---|
| `city-seed-make --network N --first A --count B --out S [--rehearsal]` | makes a NEW seed store; prints the path, the range and the **seed-id** (the first 8 bytes of a one-way hash: it names the seed on paper and reveals nothing of it), never the seed |
| `city-table --network N --seed-store S --out P [--threads T]` | derives the PUBLIC keys of the store's range in parallel (about 80 ms of SLH-DSA key generation a city, so the whole roster is about 38 minutes on one core) into a part file: public, with its own SHA-256 inside |
| `city-table-join --network N --part P ... --out T` | joins parts that tile 0..28,414 EXACTLY (a gap, an overlap, a part of another network or kind, or a repeated half is refused by name) into the 1,818,496-byte table and its `.sha256` line |
| `city-table-check FILE` | public: the node's own parser accepts the table; prints its hash |
| `city-table-verify --network N --seed-store S --table P-or-T` | re-derives and compares row by row; names the FIRST row that differs |
| `city-key-public --network N --seed-store S --city I` | one city's 128-hex public key (`--key-file` still opens a city's own key store) |
| `city-derive --network N --seed-store S --city I --out K --pub F [--table T]` | hands a city its key: a version-2 store (role `city`) under a NEW passphrase and its public file; with `--table`, the derived key must be that table's row |

**The guards** (each is a function a test drives; none is a convention):

1. **MainNet needs `--mainnet-ceremony`**, and is **refused inside any loop or agent session** (any of `BMAD_LOOP_RUN_DIR`, `BMAD_LOOP_TASK_ID`, `BMAD_LOOP_EVENTS_DIR`, `CLAUDECODE`, or any variable beginning `BMAD_LOOP_` or `CLAUDE_CODE_`), flag or no flag. A REAL MainNet seed is made and opened **at a real terminal**, passphrase typed twice with no echo: `--passphrase-fd` and `--i-am-offline-anyway` are refused for it, and so is a pipe on standard input or error. A MainNet REHEARSAL seed may take a pipe, so the rehearsal runs unattended. ⚠️ **The limits of the loop-session guard:** it reads the NAMES of environment variables, so `env -u BMAD_LOOP_RUN_DIR ...`, `env -i ...` or a command started from a pseudo-terminal that does not inherit them defeats it. It is a convention against an accident (an agent or a loop session running a MainNet command), not a barrier against a person or a program that means to get round it; the barrier for a REAL seed is the terminal and the offline machine. The refusal names the variable that triggered it and says to unset it. (The kind is sealed inside the store, so the flag and the session are judged before the passphrase is asked for, and the terminal rule once the store is open.)
2. **Offline**, as `keygen` (§1a): the interface list is read before the passphrase and again after it; an interface up refuses; `--i-am-offline-anyway` turns the refusal into a warning on TestNet and for a MainNet REHEARSAL store; it is refused for a REAL MainNet seed.
3. **Nothing is ever written over a file**; a secret (a seed store, a city's key store) never lands under a directory named `Resources` or `Public_keys`; the tool prints no secret and no passphrase, and the seed is never an argument or an environment variable.
4. **Four layers keep a throwaway seed's work out of the repository** (D-921 (b)): (i) everything made from a `--rehearsal` seed is named `*.rehearsal` (its hash line `*.sha256.rehearsal`) and `.gitignore` carries `*.seedstore` and `*.rehearsal`; (ii) a rehearsal seed's output is refused under `Resources/` and `Public_keys/`; (iii) `testnet/scripts/check_no_localnet_seed.sh` greps every release binary for the published throwaway master (raw and hex) with a positive control; (iv) `Resources/verify.sh` and `genesis/build.sh` refuse any table whose hash is on `Resources/throwaway-city-tables.sha256` (the hash of the whole file or of any one row; it holds the published practice master's keys for the four known-answer cities on both networks, and its whole-table hashes are owed). ⚠️ A rehearsal table copied by hand into `Resources/` under a new name carries no marker (the table is fixed-size): that is caught by the custody record and the paper hashes of the ceremony, not by the tool.

**The table split** (D-921 (c)): `Resources/city-signing-keys-testnet.bin` and its `.sha256` are a byte copy of the MainNet placeholder today (hash `80f0f51f...ace5`), compiled in for TestNet alone, with `CITY_KEYS_TESTNET_SHA256` in `docs/consensus-register.md`. Story 6.7 replaces it with TestNet's real table; Story 23.9 replaces MainNet's. **No manifest, no `G`, no `MANIFEST.sha256` moves with this story**, and a change that moved one would be a finding.

**The ceremony, in order** (the tool's commands; custody and witnesses are §1b's and Story 23.9's):

1. The rehearsal first, on a machine that may be reached: `testnet/scripts/city_ceremony_rehearsal.sh --record FILE`. It derives the whole roster in three ranges, joins, checks, verifies, derives one city per range, and runs every refusal of the real binary. It must pass, and its record is kept (`testnet/results/story-6-7a/`).
2. On the offline machine (§1b step 1), each operator makes a seed for their range with `city-seed-make --network mainnet --first A --count B --out S --mainnet-ceremony`, writes the **seed-id** on paper, and makes the backup of the store and of the passphrase by §1b step 6.
3. Each operator runs `city-table` to a part file, which is public, and hands the part (not the store) on the carrier.
4. One machine joins the parts (`city-table-join`), runs `city-table-check`, and every operator runs `city-table-verify` of the joined table against their own store: a row that differs is named, and no table is accepted until every range verifies.
5. The table's hash goes on paper with the seed-ids (Story 23.9's custody record); the table then replaces `Resources/city-signing-keys.bin` by Story 23.9's commit, with `CITY_KEYS_SHA256` and the manifests, in one genesis change.
6. A city is handed its key by `city-derive ... --table T`: its sealed store and public file travel to the city by the custody plan (§2.3), and the seed store stays offline.

## 2. The 28,414 MainNet city keys

### 2.1 What it signs, and what it cannot do

- **Signs:** that city's **awards** and its **cancellations**, one signature each (`docs/mechanisms.md` §5 items 1 and 6). A city key signs **once per award**. The stages after it are links of a hash chain the social layer pre-generates; they need no signature (D-47; `docs/decisions/payout-design-statement.md` §2.4a). The first sync is signed by the award's own chain key `k₁`, not by the city key (§5 item 1a).
- **Cannot:**
  - make its city pay more than it holds: `outflow + release + fee ≤ inflow`, checked before any write (R-14, §5 item 3);
  - commit more than `MONTHLY_COMMITMENT_CAP` in an epoch: **10 %** of the city's available funds, measured at the epoch boundary and frozen for the epoch (§2; `docs/design.md` §5.2a);
  - release the first stage of an award before its sync is `AGC_FIRST_RELEASE_DEPTH` blocks deep: **1,440** on mainnet, about a day (§2; §5 item 8a);
  - sign for any other city (each award is checked against the key of the city it names);
  - stop its own replacement: the old key has no veto over a re-key (D-812 item 3);
  - move a coin by itself. It authorises; consensus pays (I-6; `city_keys.rs` header).

### 2.2 Generation

- **28,414 distinct keys** (`CITY_COUNT`, §2), generated **offline on an air-gapped machine** (D-812 item 1).
- **Each key is a 64-byte hybrid key (Story 23.3, D-844):** `ed25519_pk (32) ‖ slh_dsa_pk (32)`, generated with the SLH-DSA-SHA2-128s key generation of FIPS 205 and the Ed25519 of today, from two independent secrets. Each public key must pass the node's checks: an Ed25519 half that is a valid point of prime order and not of small order (`usable_key`), an SLH-DSA half that is not all zero, the two halves different, and **no two keys sharing a half, Ed25519 or SLH-DSA** (`phase1_math::CityKeyTable::new`; D-45 §4: one shared key would mean one theft takes every treasury).
- A city's secret is 32 bytes of Ed25519 seed and 48 bytes of SLH-DSA material (`SK.seed ‖ SK.prf ‖ PK.seed`, 16 bytes each) the key generation expands: **80 bytes, not 32**. Both are sealed in one version-2 store, and `agc_sign keygen --role city` (§1a) makes the store and the public file of ONE key, from the operating system's generator. ⚠️ It makes one key a run, with one passphrase. **The batch is `agc_sign city-seed-make`, `city-table`, `city-table-join`, `city-table-check`, `city-table-verify`, `city-key-public --seed-store` and `city-derive` (Story 6.7a, D-921; §1c):** ONE seed per operator and range, the keys derived from it with the network inside every derivation, no per-city file until a city is handed its key.
- The public table replaces the placeholder `Resources/city-signing-keys.bin` and its `CITY_KEYS_SHA256`. ⛔ **It is a genesis input:** free before genesis, a hard fork after (`city_keys.rs`).
- ⚠️ **The key ceremony's TOOL is built (Story 6.7a, §1c); the ceremony itself is Story 23.9's, with the founder, and has not been run** (DW-705 stays open for it; D-812: "the key ceremony itself stays owed"). **Story 1.28 built the refusal** (D-919): `genesis/build.sh --freeze mainnet` and `--freeze-gate mainnet` refuse while the city key table is the placeholder (§1b step 7), so Story 7.4 runs the gate and does not carry its own check (Story 6.7's criteria; DW-138).

### 2.3 Custody

- Each city is **handed its own key as it joins** (D-45 T.4; D-812 item 1). A key is a version-2 store (§1a) and its passphrase; both secrets are inside, and the city signs with `agc_sign award` and `cancel` from the store. How the store and the passphrase reach the city is part of the ceremony and is not settled (DW-705).
- **Until a city joins, the project holds its key, encrypted, in cold storage** (D-812 item 1).
- The key is used only offline (§1 rule 1). Because it signs once per award, staying offline costs a city nothing in daily use (D-812, Heiko's position).
- While the project holds keys, it directs up to the whole Mechanism 1 stream through them, up to `CITY_ACCRUAL_CEILING` = **236,732,605 AGC a year** (`mechanisms.md` §2, D-843 landing with Story 1.26; it was 229,836,200 under D-809; §5 item 8: an accepted consequence, D-205 / E-6). Handing keys to cities is what shrinks that.

### 2.4 Backup

- **Backups are split across places and people, so that no single person and no single place holds them all** (D-812 item 1).
- A backup of a city key is a copy of its sealed store; the copy holds both halves and opens with the same passphrase. Test it with §1a's block (no signature is made).
- A lost backup is not a lost city: the pair can re-key any city (§2.7).

### 2.5 Worst loss if stolen

A thief with a city key signs an award to themselves over a hash chain they built at home. The chain sees only the city's signature, so the social layer's jurors never see that award (D-812, Jean's position).

**Bounds:** the 10 % cap per epoch per city (`MONTHLY_COMMITMENT_CAP`, §2); the first release waits about a day (`AGC_FIRST_RELEASE_DEPTH`, §2); the city never pays more than it holds (R-14); the re-key freezes the city from the block after its seal (D-812 item 5; D-814 §1 (c)).

| Case | Per month | In total | Derivation |
|---|---|---|---|
| **One key, re-key sealed within about a day of the thief's first award** (the response of §2.8 working) | **0 AGC** | **0 AGC** | The first release waits until its sync is 1,440 blocks (about a day) deep. A re-key sealed before that freezes the city, and at the switch the open award is voided (D-812 items 5, 6). Best case for the thief: one block, if a release lands earlier in the seal's own block (D-814 §1 (c)); that needs a sync already a day deep, so it is not reached when the alarm and the seal come within a day |
| One key, never noticed: a young city | a tenth of that city's available funds. At epoch 1: **33.33 AGC** for an uncapped Z5 city, **500 AGC** for an uncapped Z1 city, **15.74 AGC** for a Chinese Z5 city | see next row | quoted from `MONTHLY_COMMITMENT_CAP`'s row, §2 |
| One key, never noticed: over time | 10 % of what is available each epoch | after m months with no income, `1 − 0.9^m` of the start: **27 %** after 3, **47 %** after 6, **72 %** after 12, **92 %** after 24. With income, everything the city ever accrues, until the city is re-keyed | derived here from the 10 % cap. Example: an uncapped Z1 city (60,000 AGC a year, `ZONE_DEPOSIT`, §2) that paid nothing out for a year has about 60,000 AGC available, so about **6,000 AGC** a month at risk. Demurrage routed to the city raises this; it is public |
| **All 28,414 keys at once** (the project's cold store, before hand-out) | 10 % of every city's available funds: at epoch 1 about **1.97 million AGC**; after a year with no outflow about **23.7 million AGC** a month | every city's treasury over time, until the re-key | 236,732,605 / 12 = 19,727,717.08 AGC available across all cities at epoch 1 (`CITY_ACCRUAL_CEILING`, `mechanisms.md` §2, D-843); a tenth is 1,972,771.71. After 12 epochs: about 236.7 million available, a tenth about 23.7 million |
| All keys at once, re-key sealed within about a day | **0 AGC** | **0 AGC** | One batch re-keys the whole roster: about 1.1 MB, about 74 blocks at today's Mechanism 3 floor (D-812 item 3; D-814 §1 (e)) |

A thief can also **cancel** the city's honest open awards, or fill the month's cap with their own. Cancellation pays nobody; the worker loses time, not money (§5 item 6).

### 2.6 How long until someone notices

- **The counters are public.** Every award, sync, release and cancellation changes a city's public counters in the block that carries it. They are the alarm on a stolen city key (`docs/design.md` §10, I-7's row; T.5: "make theft loud").
- **The watcher (D-812 item 2; Story 16.19, not built):** aggora.org compares every award on chain with its own issued list. An award it did not issue raises an alarm **at once**, so within a block or two.
- **Until the watcher is built, nothing raises the alarm by itself.** The theft is visible to anyone who looks, but nobody is bound to look.
- **Loss** (not theft) is noticed when the holder next needs to sign.

### 2.7 Response to LOSS

1. The pair re-keys the city (§5; D-812 items 3 to 8). The new key is in force **3 epochs** (about 3 months) after the epoch of the seal (D-812 item 4).
2. From the block after the seal, nothing moves on that city's awards: no new award, no first sync, no release, no cancellation (D-812 item 5; D-814 §1 (c)).
3. At the switch, every open award the old key signed is **voided**. Released stages stand. The rest returns to the city's available funds; no coin is burned (D-13); a voided award id is never used again (D-52) (D-812 item 6).
4. The social layer re-issues every juror-approved award under the new key once it is in force (D-812 item 6; written into Story 16.19's contract).
5. **Meanwhile the city's money waits.** Treasuries never decay (D-45). The cost is time: honest workers under that city wait about three months (Ege's dissent, recorded in D-812).

### 2.8 Response to THEFT

| When | What happens | Who |
|---|---|---|
| t₀ | The thief's award is mined. The watcher sees an award aggora.org did not issue and raises the alarm | the watcher (Story 16.19, not built) |
| t₀ to t₀ + 24 h | The holder of the Foundation key and the holder of the founder key each sign the re-key **offline, in two places** (§1 rule 2). The re-key is submitted and mined. Target: **within about a day of the alarm, so nothing is paid** | runbook "re-key within 24 hours" (D-812 item 2; Story 16.20, not written) |
| block after the seal | The city is frozen: the thief's award can neither sync nor release | the chain (Story 16.24, built) |
| seal + 3 epochs | The new key is in force. The thief's open award is voided; its remainder returns to the city | the chain |
| after the switch | The social layer re-issues the honest awards under the new key | the social layer (Story 16.19) |

The deadline is the first-release depth: **1,440 blocks, about a day** (`AGC_FIRST_RELEASE_DEPTH`, §2). Miss it, and the thief's first stage pays.

---

## 3. The Foundation signer

⛔ **Since Story 23.4 (D-844, D-846) the signer is a HYBRID key** (`docs/mechanisms.md` §1.5, §6.1): a signature needs the Ed25519 half AND the SLH-DSA half. On MainNet and TestNet the Ed25519 half compiled in today is the key described below (Story 23.8 replaces the whole key); **the SLH-DSA half compiled in is a placeholder** (`SHA-256("AGC/v1/placeholder-foundation-slh" ‖ network byte)`, a public hash nobody holds a secret for), so **today no Foundation signature verifies there**: no payment, no term decision and no re-key can be made until Story 23.8 compiles in the public half of a key the founder makes. The generation, custody, backup and theft rules below apply to BOTH halves. An item carries at most `MAX_FOUNDATION_SIGNATURES` = 2 signatures (§2), so a threshold above 2 is not possible; a set holds at most `MAX_SIGNERS` = 8 keys.

### 3.1 What it signs, and what it cannot do

- **Signs:** Foundation payments to people (`docs/mechanisms.md` §6.6); the Foundation's term decisions, seal and chunks (§3; D-208, D-211); and **one half of every city re-key** (D-812 item 3).
- **Cannot:**
  - pay more than the Foundation holds (§6.6 item 3);
  - mint more than `FOUNDATION_MINT` = **3,000,000 AGC a year** (§2; §6.2);
  - raise total city accrual above `CITY_ACCRUAL_CEILING` = **236,732,605 AGC a year** (`mechanisms.md` §2, D-843; §3 item 4);
  - re-key a city **alone**: a re-key needs the founder key too (D-812 item 3);
  - sign a checkpoint (D-210 item 3: two roles, two keys);
  - change its own signer set: no block can rewrite it (§6.1 item 2; D-211 §1 item 8).
- A payment carries at most `FOUNDATION_MAX_PAYMENTS_PER_BLOCK` = **1** a block, each at least `MIN_FOUNDATION_PAYMENT` = **1 AGC** (§2). ⚠️ That is a rate, not a cap on amount: there is **no monthly or yearly cap** on Foundation payments (§2; §6.6 item 3).

### 3.2 Generation

- the founder's own key, made by the founder, compiled in as the genesis signer, 1 of 1 (D-210 items 1 and 2). It is a genesis input: free before genesis, a hard fork after.
- **It is made anew as a hybrid key (D-844 item 8, which amends D-210's form):** `agc_sign keygen --role foundation` on the offline machine (§1a), by the ceremony of §1b, once for MainNet and once for TestNet; the public file is committed under `Public_keys/` and its 64 bytes are compiled in (Story 23.8, not done). Until then the compiled key is the Ed25519 key of 2026-11-14 and the SLH-DSA placeholder.
- Both halves are generated from the operating system's randomness in that one run. Neither is derived from the other, from the old Ed25519 key or from a passphrase.

### 3.3 Custody

- the founder holds it, as the Foundation's director for the lean MVP (D-67).
- Offline signing only (§1 rule 1), from the version-2 store (§1a). **Never with the founder key** (§1 rule 2): neither the store nor the passphrase of one goes near the machine that holds the other.

### 3.4 Backup

- **There is a backup** (founder, 2026-11-14). Winston recommends one copy of the same key, held safely, and held apart from the founder key and its copy (§1 rule 2). This is a custody recommendation, not a ruling; it changes no byte.
- For the hybrid key the copy is a copy of the sealed store, which holds both halves, with its passphrase kept apart from it (§1a). Test the copy when it is made.

### 3.5 Worst loss if stolen

**Bounds:** the Foundation's balance; the yearly mint; for a term decision, `CITY_ACCRUAL_CEILING` and 12 epochs of public notice. ⚠️ **No per-month limit applies to the balance.**

| Harm | Per month | In total | Derivation |
|---|---|---|---|
| Payments to the thief | **the whole balance, in one block** (one payment; no amount ceiling) | the balance at the theft, **plus every later yearly mint of 3,000,000 AGC**, for ever, until a hard fork (the signer set cannot be changed by a block) | year one: at most **3,000,000 AGC** (minted at epoch 0, §6.2). If the director paid nothing out, the balance tends to **about 51,389,932 AGC** (§2, derived for exposition) |
| A term decision | nothing before the first boundary, epoch 300 (`DECISION_TERM_EPOCHS`, §2), about year 25 | for one 25-year term: the thief can lower honest cities and add cities whose keys it chose, up to the whole `CITY_ACCRUAL_CEILING` (236,732,605 AGC a year, D-843), each paid out at most 10 % of its available funds an epoch; removals only in the last 24 epochs (`REMOVAL_WINDOW_EPOCHS`, §2) | §3 items 4, 7, 8; D-211 §1 item 8 ("a stolen key can set a whole term") |
| A city re-key | **none alone** | none alone | D-812 item 3 |

### 3.6 How long until someone notices

- Every payment is public in the block that carries it, with its amount and stated purpose, and recorded in consensus state (§6.6 item 6: "publicity is the control that makes a single key survivable"). The founder knows what he signed, so he sees a payment he did not make when he next looks.
- A term seal is public at once and cannot take effect for at least 12 epochs (`DECISION_NOTICE_EPOCHS`, §2).
- ⚠️ **No automated alarm is ruled** for Foundation payments or term seals. D-812 item 2's watcher compares awards only. Winston recommends that Story 16.19's watcher also alarm on any Foundation payment, term seal or re-key the project did not issue. That is a proposal, not a ruling.

### 3.7 Response to LOSS

- The Foundation can no longer pay anyone. Its balance is not stranded: it decays at 995/1000 an epoch (`DEMURRAGE_NUM` / `DEMURRAGE_DEN`, §2) and spills to the cities (§6.3, §6.4).
- No term decision can be made, so the genesis schedule applies to every term (D-208).
- ⚠️ **Re-keying of every city ends for good**, because a re-key needs both keys (D-812 item 3). This is Winston's reading of D-812 item 3, the mirror of D-814 §1 (b) for the founder key; the record does not state it for this key in so many words.
- The only repair is a hard fork.

### 3.8 Response to THEFT

- There is **no on-chain rotation** (§6.1 item 2; D-211 §1 item 8). The repair is a hard fork that replaces the signer.
- Until then, the thief and the director race: for each payment `seq`, for each yearly mint, and for each term seal before its cutoff (the last seal before the cutoff wins, up to `TERM_SEAL_MAX_REVISIONS` = 8, §2). ⚠️ A seal's revision MUST be exactly the latest plus one (Story 17.19, EA-6): that stops a typo and a one-seal jump to revision 8, which would leave no seal to replace; it does NOT stop a thief of the 1-of-1 key, who can submit every revision in turn. ⚠️ Nor can the director now outrun a seal that is signed but not yet on the chain by signing a higher revision: the correction carries the SAME revision, either one can be mined (a seal has no expiry), and if the wrong one lands it is superseded by the next revision, before the cutoff and while revisions remain. A node whose pool already holds the wrong seal refuses the same-revision correction (`RevisionNotNext`) and takes only the next revision behind it, which lands in a later block (one seal a block); the correction can therefore win only at a miner that does not hold the wrong one.
- The re-key stays safe **only while the founder key is safe** (§5). Guard it harder: one more theft and every city is exposed.
- ⚠️ **Not settled:** whether the director may move the balance to a safe place during a theft (Foundation payments must describe work, §6.6 item 4). The founder's question.

---

## 4. The founder checkpoint key

### 4.1 What it signs, and what it cannot do

- **Signs:** founder checkpoints `{height, block_hash}` (`node/base_layer/core/src/consensus/checkpoints.rs`; `docs/design.md` §2.3); and **the other half of every city re-key** (D-812 item 3). Both are hybrid signatures since Story 23.5 (`mechanisms.md` §1.5).
- ⛔ **MainNet and TestNet cannot produce a checkpoint (or a re-key's founder half) until Story 23.8:** the SLH-DSA half there is a placeholder.
- **Cannot:**
  - move money. A checkpoint only refuses a reorg; the module has no write path (I-8; `checkpoints.rs` header; `node/base_layer/core/tests/i8_checkpoints_cannot_move_money.rs`);
  - re-point a node to a branch it does not follow (D-231 §4);
  - pick a cheap branch: a checkpoint is honoured only if its branch carries at least 50 % of the heaviest branch's work (`WORK_PARITY_PERCENT` = 50, `checkpoints.rs:80`);
  - reach a node by itself: an operator must submit it; no gossip, no DNS, no block carries it (D-231 §1);
  - re-key a city **alone** (D-812 item 3).
- **A wallet may check it (Story 21.31, 2026-12-11, `[CANDIDATE]`):** the wallet compiles in a copy of this key (held equal to the node's by a test) and checks a checkpoint its node serves or the user gives. It checks no work, so in a wallet a stolen key reaches further than in a node: "This wallet checks no proof of work: a stolen founder key could vouch for an invented chain, and this wallet would call it vouched for." Until Story 23.8 a MainNet or TestNet wallet says none is held and none can be made (`docs/wallet/wallet-ux.md` section 6.7b).

### 4.2 Generation

- the founder's own key, 1 of 1, compiled into the node's `ConsensusConstants` (D-801 item 1; D-231 §3). A change after genesis is a hard fork (D-801 item 3). Today the compiled key is the Ed25519 key of 2026-11-14 and an SLH-DSA placeholder (§0).
- **It is made anew as a hybrid key (D-844 item 8, which amends D-801's form; still ONE key, backed up):** `agc_sign keygen --role founder` on the offline machine (§1a), by the ceremony of §1b, once for MainNet and once for TestNet, on a machine that does not hold the Foundation key (§1 rule 2); the public file is committed and its 64 bytes are compiled in (Story 23.8, not done).

### 4.3 Custody

- the founder holds it, as a version-2 sealed store (§1a). Signed offline with `agc_checkpoint sign` (Story 12.30) or `agc_sign checkpoint`, which sign `checkpoint_digest` and nothing else. ⚠️ The tools sign on MainNet and TestNet from such a store, but no node there accepts the result until Story 23.8 compiles the new key in.
- **Never with the Foundation key** (§1 rule 2).

### 4.4 Backup: D-801, in plain words

- **There is ONE founder checkpoint key, and it is backed up** (D-801, the founder, 2026-11-13).
- "Backed up" means **a copy of the same key** is kept safely. It is a custody fact. It is **not** a second key in consensus; no backup key is in the frozen set (D-801 item 2). For the hybrid key that copy is a copy of the sealed store (both halves), with its passphrase; a copy of one half alone signs nothing.
- **The accepted consequence, widened on 2026-11-14:** if the key **and** its copy are both lost, checkpointing ends for good (D-801 item 3). Since D-812 this key also co-signs every city re-key, and **that role survives checkpoint retirement** (D-814 §1 (b)). So **losing the founder key and its copy now also ends re-keying of every city, for good.** No lost or stolen city key could ever be replaced after that.
- Keep the copy apart from the Foundation key and from the Foundation key's copy (§1 rule 2).

### 4.5 Worst loss if stolen

| Harm | Per month | In total | Bound |
|---|---|---|---|
| Money | **0 AGC** | **0 AGC** | I-8; D-231 §4 |
| A split | nodes that already follow a branch with at least 50 % of the heaviest work can be pinned to it, which can split them | until the operators stop submitting the thief's checkpoints, or until checkpoints retire (Story 4.4's threshold `H`) | D-231 §4; D-42 |
| A city re-key | **none alone** | none alone | D-812 item 3 |

### 4.6 How long until someone notices

- A checkpoint matters only when an operator submits it. Operators should submit only checkpoints the project publishes, and the release's compiled-in list is the durable record (D-231 §1). A checkpoint nobody published is noticed when an operator reports it, or when nodes split.
- ⚠️ **No automated alarm exists.** Story 16.17 adds signature checks on admission and refuses checkpoints far above the tip (D-814 §3); that limits junk, it does not detect a theft.

### 4.7 Response to LOSS

- Checkpointing ends for good (D-801 item 3), and **re-keying ends for good** (D-814 §1 (b)). Accepted on the record.
- The only repair is a hard fork.

### 4.8 Response to THEFT

- No rotation: the key set is frozen (D-231 §3; D-801 item 3). A hard fork replaces it.
- Tell operators to submit no checkpoint that is not in a release or published by the project.
- The re-key is now protected by the Foundation key alone. Guard it harder (§5).

---

## 5. The pair: the Foundation key and the founder key together

### 5.1 What it signs, and what it cannot do

- **Signs:** a **city re-key**: the city, the new 64-byte hybrid key, a per-city revision number, a public reason. A batch carries many cities under one pair of hybrid signatures, 72 B a city (D-812 item 3; `mechanisms.md` §5 item 11). Each half has its own domain tag and is chain-bound.
- **Rules (D-812 items 3 to 8; D-814 §1):** the new key is in force 3 epochs after the seal's epoch; the city is frozen from the block after the seal; open awards of the old key are voided at the switch; one pending re-key per city, and a second one replaces the first and restarts the clock; a removed city cannot be re-keyed; a key once used can never be assigned again; a signed batch must be mined within its epoch.
- **No limit on how many cities are re-keyed** (D-812 item 7: The founder, "I want that the foundation is able to get in very quick and repair the keys").
- **Cannot:** move a coin. A re-key changes who may sign; it pays nobody (D-814 §1 (a): I-8's row already allows it).

### 5.2 Generation, custody, backup

- The two keys of §3 and §4. Each keeps its own custody and backup: two `keygen` runs on two machines, two stores, two passphrases, so that neither key ever exists where the other does.
- ⛔ **They are never together** (§1 rule 2; D-812 item 7). A re-key is signed in two places, by two people, each offline, and the two signatures are joined afterwards.

### 5.3 Worst loss if both are stolen

**Accepted on the record (D-812 item 7):** with both keys, a thief can **freeze every city at once** and, 3 epochs later, **take over every city's key**.

| Period | Per month | Derivation |
|---|---|---|
| From the block after the seal to the switch (3 epochs) | **no city pays anyone**; the thief gains nothing yet | D-812 items 4, 5 |
| After the switch | everything a thief with all 28,414 city keys can take (§2.5): at epoch 1 about **1.97 million AGC**, after a year with no outflow about **23.7 million AGC** a month (D-843's ceiling; 1.92 and 23.0 under D-809), each city bounded by its 10 % cap and the one-day first-release delay | §2.5 |
| From the Foundation half alone | the Foundation's whole balance, and every later mint (§3.5) | §3.5 |

**In total:** every city's treasury over time, plus the Foundation's balance and future mints, until a hard fork.

### 5.4 How long until someone notices

- A re-key seal is public at once, and nothing switches for 3 epochs (about 3 months).
- ⚠️ D-812 item 2's watcher compares awards. Whether it also alarms on a re-key the project did not sign is not ruled (§3.6 proposes it).

### 5.5 Response

- **Loss of either half** ends re-keying for good (§3.7, §4.7).
- **Theft of one half:** the other half still blocks every re-key. Guard it harder, and plan the hard fork that replaces the stolen one.
- **Theft of both:** if the project still holds copies, it can seal a new re-key for every city before each switch. That replaces the thief's re-key and restarts the clock (D-812 item 8). The thief can do the same. A re-key's revision must be exactly the city's latest + 1 (`mechanisms.md` §5 item 11; D-825 §2, Story 16.39, closing Heiko's F1 of 2026-11-19), so nobody can jump ahead and each side can always answer the other's batch with the next one. It is a stalemate in which every city stays frozen and nobody is paid, not a takeover. The repair is a hard fork. Accepted on the record (D-812 item 7).

---

## 6. Worst losses, side by side

| Role | Per month, if stolen | In total, if stolen | What bounds it |
|---|---|---|---|
| One city key, re-key within about a day | 0 AGC | 0 AGC | first-release depth (1,440 blocks, about a day); freeze from the seal |
| One city key, never noticed | 10 % of that city's available funds (33.33 AGC for an uncapped Z5 city, 500 AGC for an uncapped Z1 city, at epoch 1) | that city's treasury over time | `MONTHLY_COMMITMENT_CAP`; R-14 |
| All 28,414 city keys | about 1.97 M AGC at epoch 1; about 23.7 M AGC after a year of no outflow | every treasury over time | the cap per city; the re-key |
| Foundation key | the whole balance (up to 3,000,000 AGC in year one; about 51.4 M at steady state if nothing is paid out) | the balance plus 3,000,000 AGC a year until a hard fork; a term decision up to `CITY_ACCRUAL_CEILING` for 25 years | the balance; the yearly mint; 12 epochs of notice |
| Founder key | 0 AGC | 0 AGC (it can split nodes that already follow a branch with at least 50 % of the work) | I-8; D-231 §4 |
| The pair | all cities frozen, then all cities' keys, plus the Foundation balance | every treasury and the Foundation, until a hard fork | custody: never together (D-812 item 7) |

| Role | If lost (no theft) |
|---|---|
| One city key | the city waits about 3 months for its re-key; its money waits, never decaying (D-45) |
| Foundation key | no more Foundation payments or term decisions; the balance decays to the cities; **re-keying ends for good** |
| Founder key and its copy | checkpointing ends for good (D-801); **re-keying ends for good** (D-814 §1 (b)) |

---

## 7. TestNet

- **TestNet has its own Foundation key and its own checkpoint key**, not the founder's MainNet keys (D-212 §4 and §5 item 2). Fingerprints: Foundation `SHA256:yZVwWnoXmJw6Hjsx7KZSxtSxZq2110CGCIei8z5CiGc`, checkpoint `SHA256:ZZZMwx8mmr5xvINnGjBM7HN7dH8iGmofZgB2NHSXA0g` (`Public_keys/Testnet_Keys/`). Tests assert no two of the four MainNet and TestNet keys are equal.
- **Custody of TestNet's pair:** The founder supplied them (D-212 §4). Their private halves once sat untracked in `Public_keys/Testnet_Keys/` (D-212 §5.0); on 2026-11-14 that directory holds only the two `.pub` files. Where the private halves now live is not recorded here.
- **TestNet city keys** (Story 6.7 makes them; the tool is Story 6.7a's, §1c; D-810 §7): **28,414** keys made by a pinned tool from **one offline seed**, generated by the project, **held by the operator of the social-layer stub** (Story 6.8), **never published**. TestNet coins are worthless, and a relaunch resets the set.
- **TestNet seed custody** (written here because Story 6.7 asks for it):
  - **Who:** the operator of the social-layer stub (D-810 §7). ⚠️ The person is not named yet; the founder names them when Story 6.8 runs.
  - **Where:** offline, on the machine that made it or on encrypted removable media. Never on the stub's web server; the stub signs through an offline step or a signer that does not face the internet (§1 rule 1).
  - **Backup:** one encrypted copy in a second place.
  - **Never** in the repository, in a log, or in a ticket.
- **Re-key on TestNet:** the same code path as MainNet, with TestNet's own pair (D-812 item 9; Story 6.7's criteria).
- **The never-together rule (§1 rule 2) is not required on TestNet** by the record; its coins are worthless. Following it there is good practice for the MainNet ceremony.

---

## 8. LocalNet: published, worthless keys

LocalNet's keys are **published on purpose**, so a private network can run every signed path. They protect nothing.

| Role | Key | Where |
|---|---|---|
| City keys | seed of city `i` = `sha256("AGC/v1/localnet-city-key" ‖ i as u32 LE)`; table `Resources/city-signing-keys-localnet.bin` | `city_keys.rs` (Story 9.3) |
| Foundation signer | Ed25519 seed `AGC-LOCALNET-WORTHLESS-FDN-KEY-1` (`-2`, `-3` for the 2-of-3 test set); SLH-DSA material = first 48 bytes of `SHA-512("AGC/v1/localnet-foundation-slh" ‖ n as u32 LE)`, `n` = 1, 2, 3; behind the `localnet-foundation-signer` feature (Story 23.4) | `node/base_layer/core/src/chain_storage/foundation/localnet_signer.rs` |
| Founder checkpoint key | Ed25519 seed `AGC-LOCALNET-WORTHLESS-CKP-KEY-1`; SLH-DSA material = first 48 bytes of `SHA-512("AGC/v1/localnet-founder-slh")`; behind the `localnet-checkpoint-signer` feature (Story 23.5) | `node/base_layer/core/src/consensus/localnet_checkpoint_signer.rs` |

- Both signer features are **off in every release profile**. A build with either one refuses to start on any network but LocalNet. CI greps the release binaries for the published seeds (`AGENTS.md`; D-206; D-231 §2 (5)).
- The LocalNet city table is chosen at runtime by network. TestNet and MainNet never load it (`city_keys.rs`).

---

## 9. What is not built yet

| Missing | Owner |
|---|---|
| The real 28,414 MainNet city keys, and the key ceremony that makes them | ⚠️ the TOOL is built (Story 6.7a, §1c); the ceremony is Story 23.9's (DW-705 open). ✅ The refusal of a MainNet or TestNet genesis on the placeholder is built (Story 1.28: `genesis/build.sh --freeze <network>`, `--freeze-gate`; red until Stories 23.8, 23.9 and 6.7 land) |
| ~~The two-key re-key (consensus)~~ | ✅ **Built by Story 16.24** (`chain_storage/foundation/rekey.rs`). ✅ **The signing tool and the read of a city's key record were built by Story 18.19** (§1a, §12.4; DW-1000 resolved) (the `latest + 1` revision rule landed with Story 16.39, D-825 §2). ⚠️ No re-key has been signed with a real key |
| ~~A tool that signs Foundation payments, term decisions and city awards with the real key format~~ | ✅ **Built by Story 16.7 (2026-11-15): `agc_sign`** (§12). It signs every authority message offline over the verifier's own digest. ⚠️ **Signing with a REAL key is a runbook for the founder, recorded NOT DONE** (§12.3); the ten-node legs ran on LocalNet's published keys only |
| ~~A sealed form for a hybrid key, a tool that makes one, and a public file~~ | ✅ **Built by Story 23.6** (§1a): `agc_sign keygen`, the version-2 store, the `agc-hybrid-v1` file. ⚠️ No real key has been made with it |
| The founder's four new hybrid keys, compiled in and their public files committed | Story 23.8 |
| aggora.org's watcher and the re-issue procedure | Story 16.19 |
| ~~The "re-key within 24 hours" runbook and the per-role key-compromise response~~ | ✅ **Written by Story 16.20** (`docs/operations/incident-runbook.md`, read by Heiko 2026-11-19) |
| TestNet city keys and their seed | Story 6.7 (the tool: ✅ Story 6.7a, §1c) |
| Founder-checkpoint admission checks (verify on admission, refuse far-future heights) | Story 16.17 (D-814 §3) |

---

## 10. Not settled by the record

1. ~~Whether the Foundation key has a backup~~ **Answered by the founder, 2026-11-14: it has one** (§3.4). Winston recommends one copy, held apart from the founder key and its copy.
2. ~~How the MainNet Foundation and founder keys were generated~~ **Answered by the founder, 2026-11-14:** both keys stay as they are. ⚠️ History: D-844 item 8 (2026-12-05) has since replaced this. The founder makes new hybrid keys for both roles (§3, §4; Story 23.8).
3. Whether the **project keeps a copy of a city's key after handing it to the city** (§2.3). D-812 item 1 says the project holds keys "until" a city joins. Winston's reading: it keeps none after hand-off, because the re-key covers a lost key and a kept copy is one more place to steal from.
4. How the **cold store of unissued city keys is encrypted and how its secret is split** (§2.3, §2.4). Part of the key ceremony (DW-705).
5. Whether the **watcher also alarms on Foundation payments, term seals and re-keys** the project did not issue (§3.6, §5.4). Proposed for Story 16.19.
6. Whether a **re-key may be sealed for a city added by a term decision before its admission epoch** (§3.5). Story 16.24's to define.
7. Whether the director may **move the Foundation balance to safety** during a theft (§3.8). The founder's.
8. **Who operates the TestNet stub** and so holds the TestNet seed (§7). The founder names them for Story 6.8.

---

## 11. Sources

| Claim | Source |
|---|---|
| one founder key, backed up as a copy; loss ends checkpointing | D-801 |
| the founder key's re-key role survives retirement; loss ends re-keying | D-814 §1 (b) |
| city custody, watcher, the two-key re-key, 3 epochs, freeze, void, no limit, never together | D-812 items 1 to 9 |
| freeze from the block after the seal; a batch valid one epoch; whole roster about 74 blocks; no key reused | D-814 §1 (c) to (f) |
| Foundation signer is the founder's key; no signing tool | D-210 |
| chain binding; TestNet's own pair; private halves out of the repo | D-212 |
| a stolen founder key pins, never re-points, never moves money; delivery by operator | D-231 §1, §4 |
| one key per city; hardware token, never on the web server | D-45 §4; `docs/decisions/payout-design-statement.md` T.4 to T.6 |
| a city key signs once per award; links pre-generated | D-47; `docs/decisions/payout-design-statement.md` §2.4a |
| 28,414 cities | D-808; `CITY_COUNT`, `docs/mechanisms.md` §2 |
| TestNet city keys: offline, held by the stub's operator, never published | D-810 §7; Story 6.7 |
| every constant quoted | `docs/mechanisms.md` §2, §3, §5, §6 |
| the placeholder city set; LocalNet's published set | `node/base_layer/core/src/chain_storage/city_keys.rs` |
| checkpoint semantics, 50 % work parity | `node/base_layer/core/src/consensus/checkpoints.rs` |

---

## 12. Signing with `agc_sign` (runbook)

**Status.** `[CANDIDATE]`. The tool is built (Story 16.7, DW-707); **no step of §12.3 has been run with a real key**: no real private half of any authority key has ever been in a test, in CI, in the loop or in this repository (§1 rule 3).

### 12.1 What it is

`agc_sign` (`node/applications/agc_node/src/bin/agc_sign.rs`; logic in `src/authority_sign.rs`) is the one offline tool that signs every message the chain verifies a signature over: a Foundation payment (`foundation-pay`), a Foundation term decision (`term-seal`: the seal signed, the chunks written), a city award (`award`) and cancellation (`cancel`), the first sync of an award (`sync`), a founder checkpoint (`checkpoint`) and, since Story 18.19, each half of a city re-key batch (§12.4). It also joins the partial signatures of an m-of-n Foundation set (`combine`), checks an item with the node's own verifier and says which rule refused it (`verify`), and offers an item to a running node (`submit`: the only step that touches a network).

- **It builds no preimage.** Every signature is made by a function of `tari_core` that sits beside the digest the verifier computes (§1 rule 4). A test scans the tool's source for a hash, a domain tag or a direct signing call.
- **It makes a hybrid key** (`keygen`, §1a; Story 23.6) and signs every authority item from that key's version-2 store, with a hedged SLH-DSA half. On LocalNet alone the clear 160-hex form is also read.
- **For `sync` (`k1`) it reads** a version-1 sealed store (§1a); on LocalNet alone also an unencrypted OpenSSH Ed25519 private key, or a file holding the 32-byte seed as 64 hex characters. It never prints or writes a clear seed and never writes its output over the key file, the store, or an input it was given (`--entries`, `--terms`). `term-seal` removes any `seal.hex` and `chunk-<i>.hex` an earlier decision left in `--out-dir` before it writes.
- **The policy check is on by default:** the key must be the network's own (the Foundation set's key at that index, the city's key in the network's table, the founder set's key). A mistaken key is refused before anything is signed. `--no-policy-check` turns it off (for one part of an m-of-n set, or a network whose keys the build does not carry) and says so on stderr.
- **A signature is for one chain and one kind** (§1 rule 5): the 6 kinds x 3 networks x 3 networks table, every signed field and the chain identity are covered by tests (`story_16_7_*` in `authority_sign.rs` and `tests/story_16_7_agc_sign.rs`).

### 12.2 What ran, and what did not

| Leg | Result |
|---|---|
| Every kind signed by one throwaway key on all three networks, verified on all three: exactly the 18 diagonal cells verify | ran (unit and binary tests) |
| A Foundation payment signed by `agc_sign` with LocalNet's published 1-of-1 key, submitted to a node that does not mine, ten nodes agree | see `testnet/results/story-16-7/README.md` |
| Two partials of LocalNet's published 2-of-3 set (`localnet-foundation-multisig`) combined, mined in a ten-node block; one partial, a repeated index and an out-of-order list refused by the node | see `testnet/results/story-16-7/README.md` |
| **A payment signed with TestNet's own Foundation key accepted on ten nodes** | ⛔ **NOT DONE.** TestNet's Foundation key is a genesis input (`FOUNDATION_GENESIS_SIGNER_KEY_TESTNET`, a line of the TestNet manifest), so a TestNet whose Foundation key is a throwaway key is a TestNet genesis move, and `testnet/scripts/up.sh` starts `--network localnet` only. It needs a TestNet that exists (Epic 6) and the founder's key. §12.3 is how |

### 12.3 the founder's steps for the REAL TestNet key (NOT DONE)

⛔ **No node accepts a TestNet Foundation or founder signature today** (Stories 23.4 and 23.5): their SLH-DSA halves are placeholders. The order is: The founder makes the new TestNet keys with `keygen` and tests each store and its backup (§1a); Story 23.8 compiles the public halves in; then the signing commands below, with the version-2 store (`foundation-testnet-hybrid.store` there; NOT the version-1 `foundation-testnet.store` of the sealing block).

⚠️ **The two blocks below are about ONE Ed25519 seed** (a version-1 store). Since D-844 such a store signs no authority item, and the `ssh-ed25519` keys they name are replaced by Story 23.8. They stay for an operator who has to seal a seed held in an OpenSSH file (a `k1`), and as the record of the procedure for the old keys. **For a hybrid key use `keygen` and §1a's test block instead.**

On a machine with the repository, build the tool without any feature (a release build carries no published seed: `testnet/scripts/check_no_localnet_seed.sh` checks it):

```
(cd node && cargo build --release --locked -p agc_node --bin agc_sign)
```

The binary is `node/target/release/agc_sign`; the commands below call it as `agc_sign`, so put it on the offline machine's `PATH` first.

On the **offline** machine (§1 rule 1): to seal an Ed25519 seed held in an OpenSSH file (§1a), the block below works on a decrypted COPY of it in a tmpfs; the original is only ever read. Turn swap off first (`sudo swapoff -a`; it stays off for the session, `sudo swapon -a` afterwards). Paste the **whole block, parentheses included**: it runs in a subshell that **stops at the first command that fails**, so that if the private directory cannot be made nothing is copied or decrypted anywhere else, and it removes the clear copy on every way out. Do not put `&&` or `||` after the closing parenthesis (a shell then ignores `set -e` inside it). Every path is absolute.

```
(
  set -euo pipefail
  umask 077
  ulimit -c 0
  key=/absolute/path/to/the/TestNet/Foundation/key                  # the ORIGINAL: only read, never changed, never deleted here
  pub=/absolute/path/to/the/repo/Public_keys/Testnet_Keys/testnet_foundation_key.pub
  store=/absolute/path/where/you/keep/foundation-testnet.store      # must not exist
  swaps="$(swapon --show)"
  [ -z "$swaps" ] || { echo "swap is on: sudo swapoff -a, then start again" >&2; exit 1; }
  work="$(mktemp -d /dev/shm/agc-sign.XXXXXX)"                       # no /dev/shm: the block stops here; there is no fallback onto a disk
  trap 'if [ -f "$work/k" ]; then shred -u -- "$work/k"; fi; rm -rf -- "$work"' EXIT
  cp -- "$key" "$work/k"
  chmod 600 "$work/k"
  ssh-keygen -p -N '' -f "$work/k"                                   # asks for the key's own passphrase; changes the COPY only
  expected="$(awk '{print $2}' "$pub" | base64 -d | tail -c 32 | od -An -vtx1 | tr -d ' \n')"
  got="$(agc_sign key-seal --network testnet --out "$store" --seed-fd 3 3< <(cat -- "$work/k"))"
  # THE COMPARISON. Nothing irreplaceable may be deleted or moved until this has said MATCH.
  [ "$got" = "$expected" ] || { echo "MISMATCH: the store holds $got, the published key is $expected. Do not use the store; keep every copy you have." >&2; exit 1; }
  echo "MATCH: the store holds the published key $got"
)
```

The block names the old TestNet Foundation key; any other Ed25519 key in OpenSSH form is sealed the same way, with that key as `key`, its public key as `pub` and its own `store` path. ⚠️ Such a store holds one Ed25519 seed: it signs no checkpoint, no re-key and no other authority item. **Make the hybrid stores (§1a), back them up and test each one, the backup too, BEFORE they are needed.**

⛔ **Never test a real store by signing on `testnet` or `mainnet`, and never sign a practice re-key there:** a real key's signature over a made-up batch is a real half, and the two halves of one batch are a re-key the chain can accept. A hybrid store is checked with no signature at all (§1a), and the ceremony adds one test signature bound to LocalNet (§1b step 5). A version-1 store is tested with a first sync signed for LocalNet. The chain prefix (`mechanisms.md` §1.2) keeps that signature from verifying on TestNet or MainNet. On the machine that holds the store, paste the **whole block**; it asks for the passphrase, compares the key that signed with the published one and **fails if they differ** (`agc_sign verify` alone does not: it exits 0 for a good signature by ANY key):

```
(
  set -euo pipefail
  pub=/absolute/path/to/the/published/public/key.pub               # of the key this store should hold
  store=/absolute/path/to/the/store                                 # then run the block again for the backup
  expected="$(awk '{print $2}' "$pub" | base64 -d | tail -c 32 | od -An -vtx1 | tr -d ' \n')"
  [ "${#expected}" -eq 64 ] || { echo "could not read the published key from $pub" >&2; exit 1; }
  work="$(mktemp -d)"
  trap 'rm -rf -- "$work"' EXIT
  zero=0000000000000000000000000000000000000000000000000000000000000000
  agc_sign sync --network localnet --c "$zero" --payee "$zero" --key-file "$store" --out "$work/store-check.hex" --yes
  answer="$(agc_sign verify --network localnet --json "@$work/store-check.hex")"
  case "$answer" in
    *"\"k1_public\":\"$expected\""*) echo "MATCH: the store signs as the published key $expected" ;;
    *) echo "MISMATCH: this store does not sign as the published key $expected. Do not rely on it." >&2; exit 1 ;;
  esac
)
```

**Why this does not break §1 rule 6 (no key serves two roles or two networks).** Rule 6 is about which key a network names for a role, and this signature puts the key in no set and no table. What is signed is a first-sync message bound to LocalNet by the chain prefix, with `C` all zero. A node takes a sync only if `C` is the hash of the award's code, `K1`, expiry and city, so a signature over a zero `C` can be applied by no chain, LocalNet included. Nor can it stand for anything else: a first-sync message is 128 bytes under its own tag, and every Foundation or founder message is a 32-byte digest. ⚠️ It is still a real seed signing a message outside its role: run it for this test and nothing else, and sign no other practice message with that key on any network.

If it did not end with `MATCH`, nothing was achieved: read the error, delete the unusable store if there is one, and start again. **This block never deletes the original.** Whether and when to remove any other copy of the key is a separate decision, taken only after `MATCH`, after a signature from the store has been verified, and with a backup of the store and its passphrase in hand (§3.4).

Then, for each signature, with the version-2 store that `agc_sign keygen --network testnet --role foundation --out foundation-testnet-hybrid.store --pub foundation-testnet.pub` made (a store of the block above is refused):

```
agc_sign foundation-pay --network testnet --seq <paid> --amount <base units> --to-pk <64 hex> \
    --purpose "<what the work was, never a person>" --expiry-height <H> --key-file foundation-testnet-hybrid.store --out pay.hex
agc_sign verify --network testnet @pay.hex
```

`<paid>` is the `paid` counter of the Foundation on a node (`GET /get_agc_foundation`); `<base units>` is AGC x 1,000,000,000; `<H>` is a block height at or after which the payment is refused, and it MUST be at most the height of the block that carries it plus `FOUNDATION_PAYMENT_MAX_EXPIRY_BLOCKS` (10,080 blocks, 7 days; §2, Story 17.19): sign it with a height a day or two ahead of the tip, never `u64::MAX`. `verify` must say that the TestNet Foundation signer set accepts the signature. **Read what you are about to sign.** `verify` accepts or refuses and also prints every field the signature covers (`seq`, `amount`, `recipient_pk`, `fee`, `expiry_height`, `purpose`; a seal's boundary, revision, total and removals), and `--json` on `verify` or on any signing subcommand prints the same as one JSON object. Before the real key signs, run the same command once with a throwaway key (on TestNet a throwaway `keygen` store) and `--no-policy-check`, read the printed fields against what you meant (the recipient above all: a wrong `--to-pk` is a valid payment to the wrong person), and only then sign with the real key. A payment's `verify` also runs the chain's own form rules (purpose, the 1 AGC floor, the fee floor for the number of signatures carried), so "accepted" means a node would accept it, **except for the expiry**: `verify` takes no block height, so it cannot tell an expired `expiry_height` from one more than 10,080 blocks ahead; compare the printed `expiry_height` with the tip yourself. A payment refused as too far ahead is not dead: it becomes mineable when the chain comes within 10,080 blocks of its expiry, while its `seq` is unused. A pending later `seq` (or a later seal revision) whose predecessor is missing, for example before it has arrived or after a reorg, is refused or dropped by the pool: submit it again once its predecessor is on the chain.

**Compare before you type `yes`.** Every signing command of `agc_sign` first prints what it is about to sign, and at a terminal waits for `yes`; anything else signs nothing. `--yes` does not wait: it is for scripts and test signatures, never for a real one. Compare the printed fields with a source that did not travel with the file you are signing from, because a file can be changed on the way.

- A term decision: `term-seal` prints the seal, then every entry of every chunk (city, zone, annual amount, added key). Compare each entry, and each removal, with the decision as you received it separately, not with `decision.csv`. An amount moved between two cities, or one changed key, leaves the total as it was. This screen is the only place the tool shows the entries: a chunk carries no signature, so `verify` shows nothing of it.
- An award or a cancellation: compare the city, the total, the expiry epoch, the schedule, the commitment and the code with what the person who asked for it told you, by another channel than the terms file.

**TestNet and MainNet city tables are placeholders.** The city key table of TestNet and of MainNet in a build is still the placeholder (§2.2, Story 6.7), so `agc_sign award` and `agc_sign cancel` cannot be policy-checked there: the check refuses every key, and `--no-policy-check` is the only way to sign, with the key's fit to the city unproved until the real tables exist. LocalNet's table is the published one and is checked.

**Build integrity.** The tool is only as good as the binary: build it from a commit you have read, on the offline machine or a machine whose build you copy over with a hash (`sha256sum`) you compared on both sides.

Then, on the **online** machine, carry `pay.hex` over and:

```
agc_sign submit --grpc http://<node>:<port> @pay.hex
```

The node must list `submit_agc_item` in `grpc_server_allow_methods`. The term-decision equivalent (the seal first; a chunk is accepted only once its seal is in a block):

```
agc_sign term-seal --network testnet --boundary <B> --revision <R> --entries decision.csv --out-dir seal-out --key-file foundation-testnet-hybrid.store
agc_sign verify --network testnet @seal-out/seal.hex
agc_sign submit --grpc http://<node>:<port> @seal-out/seal.hex     # wait for the seal to be in a block
agc_sign submit --grpc http://<node>:<port> @seal-out/chunk-0.hex  # and each chunk-<i>.hex
```

`decision.csv` has one entry a line: `rate,<city>,<annual amount>`, `add,<city>,<zone>,<annual amount>,<key hex 128>`, `remove,<city>,<reason code>,<public reason>`. The tool judges the whole decision with the node's own `verify_complete` before it signs.

**m-of-n.** Each signer runs `foundation-pay ... --partial --signer-index <i> --key-file <their own>.store --out part<i>.hex` (same `--seq`, `--amount`, `--to-pk`, `--purpose`, `--expiry-height`; the fee is fixed for the set's threshold, so every part signs the same fee), then `agc_sign combine @part0.hex @part2.hex --network testnet --out pay.hex` joins them and checks the result. A signer counts once: the same index twice is refused by the tool and by the node.

⛔ **The two real keys are never on one machine** (§1 rule 2): the Foundation key signs here, the founder checkpoint key (`agc_sign checkpoint`, or `agc_checkpoint sign`) signs elsewhere. ⛔ **The faucet policy for TestNet is the founder's** (road-to-genesis step 24); this tool does not set one.

### 12.4 A city re-key, in two halves, on two machines (Story 18.19, `[CANDIDATE]`; never run with a real key)

⛔ **On MainNet and TestNet no re-key is accepted until Story 23.8** (the same reason as §12.3); the commands below with `--network mainnet` are the procedure for when it has landed. Each signer's key is a version-2 sealed store (§1a), named with `--key-file`; the passphrase is asked on the terminal, or read from `--passphrase-fd N`. On LocalNet each half may also be signed with its own 160-hex hybrid key file; `--new-key` is the 128-hex hybrid key of the city; a Foundation or a founder key given to `verify` or `rekey-verify` is 128 hex characters.

`agc_pay` (steps 6 and 7) is a cargo example of `agc_node`, not a shipped binary: build it on the online machine with `(cd node && cargo build --release --locked -p agc_node --example agc_pay)`; it is `node/target/release/examples/agc_pay`. The batch is Story 16.24's: one body, two signatures under two tags. The tool builds no preimage; each half is signed by the node's own function. **Each signing machine holds ONE of the two keys and never sees the other** (§1 rule 2). What moves between them is the batch file, which holds no secret.

| Step | Where | Command |
|---|---|---|
| 1. Make the batch | any machine, no key | `agc_sign rekey-make --network mainnet --city <C> --new-key <128 hex> --revision <latest + 1> --not-after-epoch <current + 1> --reason-code <n> --reason "<public>" --out batch.hex` |
| 2. Copy `batch.hex` to both signing machines | by hand | each signer also receives the director's list (city, new key, revision, epoch, reason) over a **separate** channel |
| 2b. **Read and compare, BEFORE signing** | each signing machine, no key | `agc_sign verify --network mainnet --kind rekey --json @batch.hex`: compare every value under `fields` (entries, `not_after_epoch`, reason) with the director's list. On an unsigned or half-signed batch it says `"accepted":false` and exits non-zero: that is expected here, since signatures are missing. If any field differs, **stop: do not run the signing command** |
| 3a. The Foundation half | machine A (the Foundation key only) | `agc_sign rekey-sign-foundation --network mainnet --batch batch.hex --key-file <the Foundation's store> --out batch-foundation.hex` (until Story 23.8 the policy check refuses the signer's newly made key) |
| 3b. The founder half | machine B (the founder key only) | `agc_sign rekey-sign-founder --network mainnet --batch batch.hex --key-file <the founder's store> --out batch-founder.hex` (until Story 23.8 the policy check refuses the signer's newly made key) |
| 4. Join | any machine, no key | `agc_sign rekey-combine batch-foundation.hex batch-founder.hex --out combined.hex --network mainnet` |
| 5. Check offline | any machine | `agc_sign rekey-verify --network mainnet @combined.hex` |
| 6. Submit | the online machine | `agc_pay rekey-submit combined.hex --node <grpc>` (or `agc_sign submit --grpc <grpc> @combined.hex`). A refused batch prints the node's reason and **exits non-zero**; both give up after 10 s without a connection or 60 s without an answer, and then the batch may or may not have arrived: read step 7 |
| 7. Read, and read again later | anyone | `agc_pay rekey-state <C> --node <grpc>`: the revision and key in force **at the tip's epoch**, and the latest re-key with `pending` and `switch_epoch`. See the two cautions in `docs/operations/incident-runbook.md` §3.1 (a reorganisation can unseal it; the last block before the switch still shows the old key) |

- ⚠️ **The signing commands have no confirmation step: once run with the key, they sign.** So the comparison is step 2b, before. Each command also prints every entry from the bytes it is about to sign, as a second look; if something differs only there, destroy the file it wrote and treat the batch as compromised.
- **Where step 1's two numbers come from:** first run `agc_pay rekey-state <C> --node <grpc>` (step 7's command). `--revision` is `rekey.revision` + 1, or 1 when `rekey` is `null`. ⛔ Not from `revision_in_force`: while a re-key is pending it is behind the latest. `--not-after-epoch` is `tip_epoch` + 1.
- The order of 3a and 3b does not matter. **Another route: one file passed from A to B**, each signing it in place (leave out `--out` and the batch file is rewritten). **In that route there is no step 4:** the passed file already holds both halves and IS the item. Run step 5 (`rekey-verify`) on it, then submit it. `rekey-combine` is for two separately signed copies only; given the passed file twice it refuses ("signed twice").
- **Refused by name:** an `--out` that exists and is not the batch file itself; a half already signed at that signer index (the tool never replaces a signature: start again from an unsigned copy); a second `--key-file`; a key of the other role, or a key that already signed the other half in the file (with the policy check off too); a key that is not the network's own for that role (policy check, on by default); a combine that is missing a half, or of two bodies that are not byte-identical.
- ⚠️ **What the tool cannot know:** what else is on a machine. "The two keys never meet" is a rule of custody that these commands make possible to follow; they cannot enforce it. A person who carries both keys to one machine can run both commands there.
- `rekey-make` checks only what needs no chain: the form rules, a revision of at least 1, and a usable new key that is not a genesis city key, Foundation key or founder key of this build. `rekey-verify` checks the form and both signatures. **The epoch window, the revision, the roster and whether an earlier re-key or decision already used the key are the node's**, judged at submit. A refusal there costs a new batch and both signatures again. **No tool can check beforehand that the new key was never used** by an earlier or a replaced re-key, or by a term decision's addition (DW-1178).
- `rekey-make` writes **one city a batch**. The chain takes up to `REKEY_BATCH_MAX_ENTRIES` (`mechanisms.md` §2) in one; a theft of many keys at once needs that form in the tool (DW-1176).
- The submitting node lists `submit_agc_item`; the reading node lists `get_agc_city_key` (both are in the mining preset; neither is on by default).
- The timed LocalNet drill is `testnet/scripts/rekey_drill.sh` (`docs/operations/private-testnet.md` §7b). The TestNet drill, with people and two real machines, is Stories 6.7's and 6.8's.

---

## Reader's record

**Heiko read it, 2026-11-14 (main machine, between tickets; voiced by the orchestrator, so not independent review; nothing here is external review, I-9). SIGNED OFF, with four notes:**
1. The worst-loss figures re-derived independently from `mechanisms.md` §2: 33.33 AGC (Z5) and 500 AGC (Z1) for one unnoticed city key in its first epoch; about 1,915,302 AGC a month for all 28,414; a Foundation balance tending to about 51.39M AGC. They stand.
2. §3.7 is a correct reading of D-812 item 3, not a stretch: a re-key carries BOTH signatures, so losing either key (with its backup) ends re-keying for good. The founder key's half is D-814 §1 (b); the Foundation key's is the same rule seen from the other side.
3. §10 item 5 is ruled by the room under its delegation (P2, the social layer's procedure, no consensus byte): the watcher ALSO alarms on any Foundation payment, term seal or re-key the project did not issue. Written into Story 16.19's spec.
4. §10 items 1, 2 and 7 are the founder's: a backup of the Foundation key (Heiko and Winston recommend one copy, held apart from the founder key and its copy), and whether the director may move the Foundation balance to safety during a theft. Item 3 (no copy kept after hand-off) is agreed. Item 6 goes to Story 16.24's start gate.
