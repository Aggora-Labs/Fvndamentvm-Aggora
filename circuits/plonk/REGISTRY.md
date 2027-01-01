# The consensus registry: domain tags, the note tree, the known answers, and the two public-note shapes

> **Carried over from `circuits/payment/README.md` section 3** when Story 14.8 (D-233) removed that circuit. The text below is the registry as it stood, unchanged in substance:
> the hash, the domain tags, the tree convention and the known answers did not change with the proof system (they are the node's, the wallet's and the PLONK circuit's
> shared definitions; `poseidon2/` is the ONE copy of the hash, and `circuits/plonk/payment/hash_test.go`, `static_test.go` and `poseidon2/src/tests.rs` check them).
> Where this text says the Noir circuit, read `circuits/plonk/payment/`. The depth-40 tree, the `AGC/v1/*` tags and the known answers are as written. A reader citing
> "the registry" or "README section 3.x" in node or wallet comments means this file.

> 📐 **Dated note, 2026-12-08 (Story 24.7a, P2; D-900, D-904, D-909) `[CANDIDATE]`:** **the circuits now in `payment/` and `payment2/` are the statement of §9** (they were written beside the old ones as `payment_v2/` and `payment2_v2/` by Story 17.26a and moved onto the running names here, with the old circuits removed). Keys, pins, node, wallet and genesis follow in this same story (later phases): until they land, the committed verification keys, the pins, the node's verifier and the wallet's prover are still those of the OLD statement, and §2's old known answers in §4 are history that the node and wallet code still checks. Nothing here is audited and nothing clears I-9.

## The domain-tag registry (H-1)

⛔ **Story 2.5: this is the registry you must use.** The note tree's zero hashes and roots are not the prototype's: they change with `TAG_NODE`.
**These five tags are frozen with the verification key.** A sixth hash role gets a new tag and a new circuit.

### 1 The hash

One sponge, private to `src/hash.nr`. It is **Poseidon2 over BN254 exactly as `barretenberg-rs`'s `poseidon2_hash` computes it**. ⭐ **Story 14.3 (Epic 14): the node and the wallet
compute it natively, in the standalone crate `poseidon2/` (`agc-poseidon2`), and no longer start `bb` to hash.** That crate is checked against
the pinned `bb` byte for byte by `harness/tests/poseidon2_differential.rs` (100,000 random inputs of lengths 1 to 16, 3,000 of lengths 17 to 200, plus the edge values
0, 1 and `r - 1`); its constants were read out of the pinned `bb` binary, not remembered. A harness test also checks every role against the
pinned `bb`, and 46 permutations of it run inside every full-circuit test. The sponge: state of 4 lanes, rate 3, capacity 1; the capacity starts at `N · 2^64` for `N` inputs; inputs are added
into the rate lanes three at a time with a permutation after each block, the last block zero-padded; the output is lane 0. **The first input
of every hash is its role's tag.** There is no other way to hash in the circuit (a harness test reads the source to check it).

### 2 The registry

A tag is the big-endian integer of an ASCII string, so anyone can read it off and no hash function is needed to derive it.

| Role | ASCII | Tag (field, hex) | Preimage (each is `poseidon2_hash` of this list) |
|---|---|---|---|
| `TAG_PK` | `AGC/v1/pk` | `0x4147432f76312f706b` | `[TAG_PK, sk]` |
| `TAG_NOTE` | `AGC/v1/note` | `0x4147432f76312f6e6f7465` | `[TAG_NOTE, pk, amount, r, stamp]` |
| `TAG_NODE` | `AGC/v1/node` | `0x4147432f76312f6e6f6465` | `[TAG_NODE, left, right]` |
| `TAG_NULLIFIER` | `AGC/v1/nullifier` | `0x4147432f76312f6e756c6c6966696572` | `[TAG_NULLIFIER, sk, commitment, r]` (D-900 item 2; the old statement's was `[TAG_NULLIFIER, sk, commitment]`) |
| `TAG_CIPHERTEXT` | `AGC/v1/ciphertext` | `0x4147432f76312f63697068657274657874` | slot 0: `[TAG_CIPHERTEXT, 44, w0, w1, h]`; slot 1: `[TAG_CIPHERTEXT, 44, w0, w1]` (§9; the old statement's was `[TAG_CIPHERTEXT, 88 or 73-byte BLOB_LEN, word_0, …]`, §4) |

⚠️ **Two more circuit roles, `TAG_K_LEAF` and `TAG_K_NODE` (Story 17.26), are in §8.** The circuits of `payment/` and `payment2/` use them since Story 24.7a (the circuits; the verification keys, node and wallet follow in this story); they are not among the five above.

⚠️ **The payment statement of §9 (Story 17.26a; the running circuits since Story 24.7a P2) changed the preimages of `TAG_NULLIFIER` and `TAG_CIPHERTEXT` (the table above states the new ones) and added one tag, `TAG_TRAILER`, that no circuit hashes.** `TAG_PK`, `TAG_NOTE` and `TAG_NODE` are unchanged.

⚠️ **One registry, not one format** (H-1, D-56). These tags are Poseidon2 field elements inside the circuit. The node's Monero-seed storage key (`agc_state`'s `seed_key`) is a **different convention in a disjoint namespace**: `0x02 ‖ blake2b-256("agc-seed-key" ‖ seed)` in an LMDB key, never a field element, so it collides with none of the five. Its injectivity holds because the preimage has **exactly one variable-length field after a constant prefix**; appending a second variable-length field breaks it. Any new tag or key-derivation prefix is registered here with its namespace.

⚠️ **Two node-only Poseidon2 roles share this namespace** (D-60, Story 5.2). They are field elements hashed by the same sponge, through the node's one handle (`node/base_layer/core/src/chain_storage/poseidon2.rs`), but **no circuit uses them**, so they are not in the table above, not in `src/tags.nr`, and not frozen with the verification key. Their one copy is `reference/phase1-math` (`TAG_AWARD_COMMIT`, `TAG_PROGRESS_LINK`), and the node test `the_award_tags_are_the_models_and_distinct_from_the_others` checks all seven tags pairwise distinct:
- `TAG_AWARD_COMMIT`: `AGC/v1/award-commit`, `0x4147432f76312f61776172642d636f6d6d6974`, preimage `[TAG_AWARD_COMMIT, code, K1_hi, K1_lo, expiry_epoch, city]` (the award's commitment `C`, which with `city` is its identity; `K1` is the public key of `k1`, split into two big-endian 128-bit halves; D-132, D-134, D-135; `city` added by Story 17.12, D-829 A1; the tag string is unchanged and the input list is the version).
- `TAG_PROGRESS_LINK`: `AGC/v1/progress-link`, `0x4147432f76312f70726f67726573732d6c696e6b`, preimage `[TAG_PROGRESS_LINK, code, ctx, G_hi, G_lo, k_i]` (one checkpoint link, `k_(i-1)`; `ctx = (expiry_epoch << 32) | city` as one big-endian field element, `G` the chain's genesis hash split into two 128-bit halves as `K1` is; Story 17.12, D-829 A1; the tag string is unchanged). Both roles stay node-only: no circuit, key or payment byte changes.

- `TAG_FOUNDATION_NOTE` (Story 8.5): `AGC/v1/foundation-note`, `0x4147432f76312f666f756e646174696f6e2d6e6f7465`, preimage `[TAG_FOUNDATION_NOTE, seq]` (the blinding `r` of a Foundation payment's note).
- `TAG_NETWORK_LEAF` (Story 16.38, D-824 §1, D-825 §1, DW-1024): `AGC/v1/network-leaf`, `0x4147432f76312f6e6574776f726b2d6c656166`, preimage `[TAG_NETWORK_LEAF, net_byte, G0_hi, G0_lo]` (the first leaf of each network's note tree, §7). Node-only (no circuit uses it, so no verification key moves); the pairwise-distinct tag test (`the_award_tags_are_the_models_and_distinct_from_the_others`) covers it.
- `TAG_RELEASE_NOTE` (Story 2.19): `AGC/v1/release-note`, `0x4147432f76312f72656c656173652d6e6f7465`, preimage `[TAG_RELEASE_NOTE, C, bps]` (the blinding `r` of a stage release's note, §3.6).

- `TAG_SYNC_SIGNATURE` (Story 9.7, D-132): `AGC/v1/award-sync-sig`, `0x4147432f76312f61776172642d73796e632d736967`. **Not a Poseidon2 role** (a signature namespace): it prefixes the bytes `k1` signs at an award's first sync, `TAG_SYNC_SIGNATURE ‖ C ‖ payee` (`phase1_math::sync_message`), verified as Ed25519 under `K1`. Never in a circuit.

- `TAG_CITY_PERMUTATION` (Story 8.1): `AGC/v1/city-permutation`, `0x4147432f76312f636974792d7065726d75746174696f6e`. **Not a Poseidon2 role** (a different namespace again): it prefixes the SHA-256 inputs that derive the Foundation's city permutation from the roster file (`reference/phase1-math/src/permutation.rs`; method in `docs/economy.md` Mechanism 4). Never in a circuit, never on a node hot path.

- `agc-verified-proof-v1` (Story 14.12, D-815 §4): **node-side, process memory only** (a third convention in a disjoint namespace; not a Poseidon2 role, never in a circuit, never stored or sent). The key of the node's bounded memory of proofs that PASSED: `blake2b-256("agc-verified-proof-v1" ‖ vk_fingerprint(32) ‖ shape_byte(1: one-input 1, two-input 2) ‖ word_count(4, BE) ‖ words(32 each) ‖ proof_len(8, BE) ‖ proof)`. Injective by the rule above: every variable-length field is length-prefixed (the words by their count, the proof by its length). It covers everything the verifier reads, so a hit means exactly "this (key, shape, proof, words) verified"; it is never the transaction id. `agc-bad-block-v1` (`bad_blocks.rs`) is the same kind of node-side prefix and is likewise not a field element. `agc-verified-signature-v1` (Story 23.3, DW-1577): **node-side, process memory only**, the same kind: the key of the bounded memory (4,096 entries) of hybrid authority signatures that PASSED, `blake2b-256("agc-verified-signature-v1" ‖ key(64) ‖ msg_len(4, BE) ‖ msg ‖ sig_len(4, BE) ‖ sig)` (a city key: msg 32, sig 7,920 bytes), the key fixed-width and every variable-length field length-prefixed so the encoding is injective; a hit means exactly "this (key, digest, signature) verified", a failed check is never remembered, and it is never stored or sent.

`amount`, `stamp` and the like enter as field elements. A test checks each literal against its ASCII, that the five are distinct, that this table is the
source's, and that two roles hashing identical payloads still differ.

### 3 The note tree, for Story 2.5

⭐ **Story 16.38 (D-824 §1, DW-1024): leaf index 0 of every network's tree is that network's own first leaf (§7)**, a fixed unspendable commitment, so the first coinbase note of a chain is at leaf 1 and no root of one network's tree equals a root of another's. Everything below is unchanged (the circuit proves membership against a root and never sees what a leaf is); only the leaf INDICES a wallet reads shift by one.

- **Depth 40** (D-227; it was 32 when this section was written, and the node, wallet and circuit all use 40). A **leaf is a note commitment, unchanged**: the tag on the nodes above and the different arity separate a node from a note.
- **The empty leaf is `0`,** and the empty subtrees are `Z[0] = 0`, `Z[i+1] = H_node(Z[i], Z[i])`.
- **Index bits, least significant first:** bit `i` of the leaf's index is 1 when the node on the way up is the **right** child at level `i`.
  `path[i]` is the sibling at level `i`, bottom first. The root is the value after 40 hashes.
- The nullifier is `H(TAG_NULLIFIER, sk, commitment, r)` (D-900 item 2; `H(TAG_NULLIFIER, sk, commitment)` before Story 24.7a), with `r` the note's own blinding, the same wire that opens the commitment. A note with two identical commitments in the tree has one nullifier (the commitment holds `r`, so identical commitments have identical `r`), so only one copy can be
  spent (the second is burned by whoever paid for it, never a theft).
- 📐 **Named invariant (D-53 §2, amended 2026-12-08 by D-900, D-904 and D-909: see `docs/decisions/decision-record.md`): the nullifier is positionally independent, therefore duplicate commitments collapse rather than multiply.** It is a function of
  `sk`, the commitment and the note's blinding `r`, and of nothing positional, **in particular not of the leaf `index`**. The node relies on that: it has no global commitment-uniqueness
  check (see `docs/design.md` §3.4). **If a nullifier ever becomes a function of the index, two identical commitments become two independently spendable notes with
  distinct nullifiers: a double spend.** In the circuits the nullifier's hash takes `sk`, the commitment and `r` and no index wire (`payment/spend.go`), and the Rust statement in `vectors/src/cases.rs` (`holds_one`) writes it as `h_null_r(sk, c_in, r_in)`. ⚠️ There is no Go test that spends one note from two tree positions against one nullifier (the Noir original, `src/tests.nr` `the_nullifier_does_not_depend_on_the_leaf_index`, went with the Noir circuit); the Story 24.7c wire table and its attack cases pin the nullifier's three reads (`freed_sk_at_nullifier`, `freed_cin_at_nullifier`, and the free `r` of `TestStory1726aAFreeRInTheNullifierIsRefused`).

### 4 Known answers

📐 **Dated note, 2026-12-08 (Story 24.7a, P2) `[CANDIDATE]`:** `pk`, `note`, `node`, `root`, `empty[1]` and `empty[40]` below are the RUNNING circuits' known answers, unchanged (the circuits' hash tests read them from `testdata/cases.json`, which Rust writes, and now include `pk` and `note`). **`nullifier(8, 9)` and `ciphertext(pat 3, pat 5)` are the OLD statement's, kept as history** (the node's and the wallet's own tests still hash them until the later phases of Story 24.7a): the running circuits' are `nullifier(8, 9, 10)` and the two digests of §9. ⭐ **Story 24.7a P3 (2026-12-08):** `poseidon2/`'s own tests now hold `nullifier(8, 9, 10)` in place of the old `nullifier(8, 9)` (`story_24_7a_the_nullifier_known_answer_is_equal_in_poseidon2_and_the_go_vector`), and the Go circuit's is `TestStory247aTheNullifierKnownAnswerEqualsRusts`; the wallet's `hash.rs` and the node's `chain_storage/poseidon2.rs` (and `golden/hashing-golden.txt`) still hash the old one until phases P5 and P4 move them. The two keys of the cutover are in `results/setup-24-7a.txt`.

Computed by the pinned `bb` through `barretenberg-rs`, **not** by this circuit (`cargo run --release --bin kat`, in `harness/`); the circuit's own `nargo test` asserts them and a harness
test fails if `bb` stops agreeing. Story 2.5 should check its tree code against them. ⭐ **Story 14.3: the native crate `poseidon2/` (the hasher of the node and the wallet) is
checked against `bb` by the differential, and reproduces every value here that the node or the wallet computes** (`pk`, `note`, `node`, `nullifier`, the ciphertext digest, the tree
`root`, `empty[1]`, `empty[40]`: the crate's `tests`, the node's `chain_storage/poseidon2.rs` tests and the wallet's `hash.rs` tests). The golden record of a 64-note tree built
before the swap is `golden/hashing-golden.txt` (`harness/src/bin/golden.rs`).

```
pk(1)                      = 0x203af5eb93c957e7cf1129b92ab72675ae26a8ea46e9918dfd5ddf943c42ac5c
note(2, 3, 4, 5)           = 0x19def547cd150a0baf905cb566ac50bd4e48b855b7472afd07544a68544de0f7
node(6, 7)                 = 0x2db4a350d1ff19e553018f4cd5018fb77175f7d4350b5caeb200c73e412e13b7
nullifier(8, 9)            = 0x1fef91b96c1ec9c8b325cb087a1cee5db13377d4a45b42ceca100d98cb358ecf
ciphertext(pat 3, pat 5)   = 0x1f86489a5fcba4c3c470b505ffb0b069c90bdd8565ebaf57440194a7bccca25c   (at CT_LEN = 88; byte i of `pat s` is (7i + s) mod 256)
root(leaf 42, index 12345,
     path[i] = 1000 + i)   = 0x22d08c9aeb293f97ce3805429b51eb43d6d1ecf8045dd42866f7e5411b16c4c8   (the path convention of §3.3, by `root_through` in `harness/src/tree.rs`, not by the circuit)
empty[1]                   = 0x0acac2fdb94b081e2a3363a8260437b62665ebc2f9fd15d59adf9ddb576ec384
empty[40], the empty root  = 0x1076d36ba8a290516df3cf0a61632241b6dfb9bd5d236190f113791104f5cfba
```

### 5 The coinbase note (wallet compatibility; Story 2.6a, D-41 item 6)

A block's coinbase is **one output, `(pk, tag_field)`**, and the miner chooses nothing else. **The node derives the note**, so a miner can neither
overclaim nor burn, and so the circuit above spends it like any other note. Node, block template and wallet all use one function,
`derive_coinbase_note` (`node/base_layer/core/src/blocks/agc_block/notes.rs`); a wallet that scans a block for its coinbase notes reproduces it exactly:

| | Value | Where it comes from |
|---|---|---|
| `pk` | as given: **must be a canonical field element** (below the BN254 scalar modulus `r`, `0x30644e72…f0000001`) | the miner, `H(TAG_PK, sk)` for the miner's own `sk` |
| `tag_field` | as given: **exactly 32 bytes**, content unconstrained (D-17) | the miner |
| `amount` | `reward + fees - P`, a `u64` | the node (`phase1_math::coinbase_with_width_penalty`, Story 2.6): `P` is the width penalty (D-25) |
| `r` | **the block's height**, as a field element | the node: unique per block, so no two coinbases share a commitment or a nullifier |
| `stamp` | `epoch_at_height_in(height, agc_blocks_per_epoch(network))` = `height / 21,600` on mainnet (Story 8.7a: 720 testnet, 10 localnet, `docs/mechanisms.md` §2) | the node |
| commitment | `H(TAG_NOTE, pk, amount, r, stamp)`: §3.2's `TAG_NOTE`, unchanged | the same tagged Poseidon2 as this circuit: **no sixth tag** |

- **The note enters the tree `M` blocks later**, where `M` = **`AGC_COINBASE_MATURITY`** (`ConsensusConstants::agc_coinbase_maturity`: **720 mainnet, 6 testnet, 2 localnet**): block `h`'s coinbase note is
  appended at height `h + M`, **first** in that block (before its payments' outputs), so the block's own note is never spendable in the block that mined it.
  The genesis has no coinbase, so height `M` appends none. **`M` is one number per network for the chain's life** (D-41 item 6, second amendment): a wallet that computes
  when a coinbase note becomes spendable uses that constant and **never Tari's mainnet ramp** (720, 540, 360, 180 by height), which the note model does not use, because a
  decreasing maturity makes later blocks mature before earlier ones.
- **The header commits to the coinbase** through `body_root` (which chains every payment's transaction id, so every payment field and the proof bytes: D-86): a relay peer cannot swap the `pk` or the `tag_field` of a
  block's coinbase without changing the header, although the note itself enters the tree only `M` blocks later. A wallet finds its coinbase notes by `pk` in the block, and
  can trust that the `pk` it read is the one the proof of work covers.
- **Spending it** is an ordinary spend: `sk` opens the commitment (`pk = H(TAG_PK, sk)`), `r_in` = the height it was mined at, `stamp` = the epoch of that
  height, `amount` as derived. A wallet finds its coinbase notes by `pk` in the block, **not** by view tag; a miner should use a fresh `pk` per block
  (guidance, not consensus). What is public is that this `pk` mined this block, as with any Monero coinbase. ⚠️ **The later spend is NOT unlinkable at age ≥ 1** (D-204 P-4): `pk`, `amount`, `r` and `stamp` of a coinbase are all public, so the spend's public `(owed, age)` pins `amount` and `stamp` and matches the coinbase (the nullifier needing `sk` only hides which `pk` it is, not which note). Only a spend at age 0 (`owed = 0`) reveals nothing of that kind; the same holds for a Foundation payment's recipient (D-203 W-2). 📐 **Dated note, 2026-11-28 (Story 22.6, D-836) `[CANDIDATE]`:** that covers the age-0 spend itself, one hop only. If it sends the note's public amount on alone with no change, the new note's amount can be worked out, and its next spend at age ≥ 1 is matched the same way (finding L2; read from the code, not measured).
- **Why one output** (I-10): each extra free output is state a miner imposes for nothing (64 a block is ~1.07 GB a year). Raising it is a pre-genesis decision if Story 4.6 shows P2Pool needs a split (LS-8).
- Tested against this circuit: `wallet/tests/public_notes.rs::the_wallet_spends_a_coinbase_a_foundation_and_a_release_note_its_scan_found` proves real spends of notes
  the node derived, against the tree the chain's leaves make, through the pinned `agc_prover` (the `prover` CI job). The node's
  `blocks::agc_block::tests::agc_block_a_spend_of_the_note_the_node_derived_passes_the_validator_on_the_standin` checks the statement of such a spend on the node's
  tree with the test-only stand-in in place of the proof check (Story 14.8: the node's tests cannot prove).

### 7 The network's first leaf (Story 16.38, D-824 §1, D-825 §1; DW-1024) `[CANDIDATE]`

A payment's statement names a root, an epoch and a nullifier, and no network, so what keeps a payment proved on one AGC network from being accepted by another is that **no root of one network's note tree equals a root of another's**. Until this story the three trees passed through the same roots (all hold identical coinbase notes at the start). Now **leaf index 0 of each tree is a leaf only that network has**:

- `G0(net)` (`pre_leaf_genesis_id`) = the hash, by `hash_for_network(net)`, of the network's AGC genesis block with `header.note_root` SET to `EMPTY_NOTE_ROOT_DEPTH_40` (set, never removed: removal would make the encoding ambiguous).
- `L(net) = H(TAG_NETWORK_LEAF, from_u64(net_byte), G0_hi, G0_lo)`: `net_byte` is the network's byte (`Network::as_byte`), `G0` is split into two big-endian 128-bit halves zero-extended to 32 bytes (`phase1_math::split_k1`, never reduced mod r; the `K1_hi, K1_lo` precedent). Its tag field is 32 zero bytes (no view tag, no ciphertext).
- The genesis `note_root` is the depth-40 root of the tree holding `L(net)` at index 0 and nothing else, so **`G` (the genesis hash, the chain's identity) covers `L` and `G ≠ G0`**. `G0`, `L` and that root are DERIVED and live in `genesis/MANIFEST.derived`, never in `.inputs`.
- ⛔ `G0` is a derivation input with one use and is **never a chain prefix** (`first_leaf_g0_is_never_a_chain_prefix` fails if production code names it elsewhere). ⛔ Never "network byte plus genesis timestamp": one timestamp is shared by all three networks.
- **Unspendable by construction:** nobody knows an opening for `L` (a hash of public bytes under its own tag, never `H(TAG_NOTE, ...)` of any `pk`).
- The node refuses a genesis whose tree does not start with its network's leaf (`NoteRootMismatch` while applying it; a stored chain whose genesis differs is refused at start-up by `GenesisMismatch`, which names both hashes). The wallet carries `L` compiled in per network (`agc_constants::agc_network_leaf`), **never from its node**, seeds its tree with it, and so counts block 1's first leaf as 1.
- **Not closed, accepted (D-825 §1):** a fork that keeps AGC's genesis replays payments anchored at a pre-split root for the 200-block root window, and a hostile mirror that copies MainNet's coinbase `pk`s and payments can keep its tree identical indefinitely. No fixed design closes that; the defence is the wallet's own node (D-803).

Known answers (re-derived for [AIP-0001](../../proposals/aip-0001.md) and [AIP-0002](../../proposals/aip-0002.md), which moved every genesis; before it by Story 19.3, whose one genesis move carried Story 19.2c's render (the RandomX v2 entry, `none`) and its own `AGC_DIFFICULTY_RISE_CAP_PERMILLE`; before it by Story 23.7, which renamed `k₁`'s two width lines of the manifest and added `REKEY_FOUNDER_SIGNATURES`, so every genesis moved with no value changed; before it by Story 23.5, whose hybrid founder checkpoint keys, checkpoint sizes and one new `mechanisms.md` §2 row moved every genesis; before it by Story 23.4, whose hybrid Foundation signer and two new §2 rows moved them; before that by Story 23.3; before that by Story 1.26, whose D-843 roster and constants moved every genesis; before it by Story 17.24, which put every consensus constant into the manifest's inputs; before it by Story 17.16, which moved two `mechanisms.md` §2 values, and by Story 17.19, which added `FOUNDATION_PAYMENT_MAX_EXPIRY_BLOCKS` to the manifest, after Story 17.23's `launch.nonce`; read by symbol from the code; `genesis/MANIFEST.derived` is the generated copy), the first 6 bytes of each:

| network | net byte | `G0` | `L` | genesis `note_root` | `G` |
|---|---|---|---|---|---|
| MainNet | `MainNet.as_byte()` | `919bf0673cf7` | `0374c33593db` | `21c3e1ab0d13` | `f2d6de50df67` |
| TestNet | `TestNet.as_byte()` | `20133a5e5038` | `24937512f0ca` | `2ead45410657` | `59c963c313de` |
| LocalNet | `LocalNet.as_byte()` | `6c0c706bc4c1` | `179a566453ed` | `2aca7b61dcad` | `07f49f32d08d` |

Tested: `first_leaf_is_per_network_nonzero_and_derived_from_g0` (by hand, from the tag), `agc_block_genesis_note_root_is_the_one_leaf_tree_of_an_independently_built_note_tree` (a `NoteTree` and a naive fold), `story_16_37_*` (six directed pairs refused), and the wallet's `a_wallet_that_counts_the_networks_first_leaf_*`.

### 6 The stage-release note (wallet compatibility; Story 2.19, D-127 §1) `[CANDIDATE]`

A stage release (Mechanism 3, a block's `stage_actions`) **creates one note for the payee**, in the coinbase and Foundation form, so the circuit above spends it like
any other note: **no circuit change and no new verification key.** The node derives it from public block data only
(`derive_release_note`, `node/base_layer/core/src/blocks/agc_block/notes.rs`, beside `derive_coinbase_note`); a wallet reproduces it exactly:

| | Value | Where it comes from |
|---|---|---|
| `pk` | the **payee bound at the award's first sync** (`K₁` is bound inside `C = H(TAG_AWARD_COMMIT, code, K₁_hi, K₁_lo, expiry_epoch, city)`, D-132/D-134/D-135; it read `H(k1) = C` before Q-C13, DW-149): a canonical field element, refused at the sync otherwise | the first sync's `payee` |
| `amount` | **`due`**, the whole tranche (`total x bps / 10000 - released`), a `u64`: an award's `total` is bounded by `u64::MAX` at registration | the node; **not** `Released.mint`, which is only the supply attribution (how much of `due` the city's collected demurrage did not cover) |
| `r` | `H(TAG_RELEASE_NOTE, C, bps)` | `C` is the award's commitment, `bps` the checkpoint released: unique to one release, and never a coinbase's `r = height` or a Foundation note's `H(TAG_FOUNDATION_NOTE, seq)` |
| `stamp` | `epoch_at_height_in(height, agc_blocks_per_epoch(network))` of the block that carries the release | the node (demurrage ages the note from here) |
| `tag_field` | **32 zero bytes** (no view tag: the note is public, and the payee's wallet finds it by the award's `C`, not by scanning; discovery is Story 9.2's) | the node |
| commitment | `H(TAG_NOTE, pk, amount, r, stamp)`: §3.2's `TAG_NOTE`, unchanged | the same tagged Poseidon2 as this circuit: **no new circuit tag** |

- **Leaf order in a block:** the matured coinbase, each payment's two outputs, the Foundation's notes, then each release's note in `stage_actions` order. A release enters the tree
  **in the block that carries it** (no maturity), so the header's `note_root` already includes it.
- **Spending it** is an ordinary spend: `sk` opens `pk = H(TAG_PK, sk)`, `r_in = H(TAG_RELEASE_NOTE, C, bps)`, `stamp` = the epoch of the release's block, `amount = due`.
- **Who can link what (D-89 §4).** Anyone. The first sync publishes the payee's `pk` in the block, and every other input of the opening is public, so any observer can
  rebuild every release note of an award and link all its tranches to that `pk`, to `C`, to the city and to each `due`. This form does **not** meet I-7's owed
  output-side requirement (`docs/design.md` §10: the payee bound as a commitment, never a reusable address; a fresh one-time output per tranche, indistinguishable
  from an ordinary payment output): one `pk` receives every tranche, and a zero tag field with no ciphertext marks the leaf as a release. Spending it reveals no
  more than any spend: the nullifier is `H(TAG_NULLIFIER, sk, commitment)`, which needs `sk`, and membership is proved in zero knowledge.
- 📐 **Dated note, 2026-11-28 (Story 22.6, D-836) `[CANDIDATE]`:** in the next point, the sweep that W-2 names **delays** the link from a release to the payee's later spending by one payment; it does not break it: the swept note's amount follows from the public release amount, so its next spend at age ≥ 1 is matched by `(owed, age)` (finding L2; `docs/wallet/wallet-ux.md` §9.1; Story 22.13).
- **The wallet's three obligations (Story 9.13, D-141; D-203 option A, D-205; `docs/wallet/wallet-ux.md` section 9.1).** The chain cannot hide a release leaf; onward unlinkability is the wallet's:
  **W-1** the payee bound at the first sync is a one-time `pk_C` derived from the seed and `C` (`agc-wallet award-pk --c`), never the address `pk`; **W-2** the wallet sweeps the
  release note alone, at age 0, to its own address as an ordinary output, with a city drawn at random from the roster (`agc-wallet sweep`; an ordinary send never selects it); **W-3** it
  never reuses the `pk`. ⚠️ **Circuit fact the sweep relies on:** the change note is committed to the spender's own key (`hash_pk(sk)`), so a sweep's change is committed to `pk_C`; the wallet
  makes it worth 0 and seals it to a key nobody holds. **Accepted residuals:** the sweep publishes its city, epoch and a root height near the release (P-5); `pk_C` ties `C`, the city and the
  amounts together on the chain; a restored wallet needs `award-pk --c` once per award (DW-390). No circuit or key change.
- 📐 **Dated note, 2026-12-08 (Story 17.26a, §9; the circuits since Story 24.7a P2) `[CANDIDATE]`:** the circuit fact above is the OLD statement's. In the statement of §9, which the circuits of `payment/` and `payment2/` now are, neither output is bound to the spender's key, so a sweep's zero change is committed to whatever key the wallet names (the wallet's rule that change stays under its own key is the wallet's, D-907). The written confirmation that nothing else rests on the removed binding is Heiko's and is still owed. The nullifier of the next point's spend is likewise `H(TAG_NULLIFIER, sk, commitment, r)` under the circuits now.
- `[CANDIDATE]`: Story 5.6's design pass (D-54 C-1..C-3) may change how a release is published, and Q-C13 may change who it binds to. Nothing here clears I-9.
- Tested: `agc_state_a_release_creates_a_note_worth_exactly_due_that_anyone_can_rebuild_from_public_block_data` rebuilds the opening by hand and proves its membership path to the header's root;
  `blocks::agc_block::tests::agc_block_the_note_a_release_created_is_its_openings_note_and_passes_the_validator_on_the_standin` derives such a note with the node's function, checks it against the note hash of its opening and has the validator check a spend of it (stand-in proof check); the real circuit spends a release note in `wallet/tests/public_notes.rs::the_wallet_spends_a_coinbase_a_foundation_and_a_release_note_its_scan_found`.

### 8 The `k` tree: the frozen table as a circuit looks it up (Story 17.26; D-828, D-837 item 1, D-904) `[CANDIDATE]`

**In the circuits since Story 24.7a P2 (2026-12-08); no verification key, wire byte or node rule uses it yet.** The circuits of `payment/` and `payment2/` look `k` up here; the keys, the node's verifier (which still derives `k` from a public age) and the wallet follow in this same story. Nothing here is audited and nothing clears I-9.

| Role | ASCII | Tag (field, hex) | Preimage |
|---|---|---|---|
| `TAG_K_LEAF` | `AGC/v1/k-leaf` | `0x4147432f76312f6b2d6c656166` | `[TAG_K_LEAF, age, k]` |
| `TAG_K_NODE` | `AGC/v1/k-node` | `0x4147432f76312f6b2d6e6f6465` | `[TAG_K_NODE, left, right]` |

- **The tree.** Depth **13**, 8,192 leaves, the same sponge as §1. Leaf `i` is `H(TAG_K_LEAF, i, k)`: `k` is entry `i` of the frozen `reference/phase1-math/k_table.bin` for `i ≤ 7,909` and **0** for `i` from 7,910 to 8,191. Zero is the table's own last value, so the tree agrees with the clamp of `KTable::k`. `i` and `k` enter as field elements (`k(0) = 2^64`).
- **Path convention** (as §3): bit `i` of the age, least significant first, is 1 when the node on the way up is the **right** child at level `i`; `path[i]` is the sibling at level `i`, bottom first.
- **The index is the age.** The age is range-checked to 13 bits and those same bits are the path: one decomposition, no second witness for an index.
- **The root is a circuit constant, not a public input:** `0x0bdfd71f23cbbbe6b01dff6f3b960c505e47e6efbe352d23fe2293195e3549e2`. Rust writes it into `payment/kroot_gen.go` (`cargo run --release --locked -- kroot` in `vectors/`, which checks the table's sha256 first); a Rust test fails if the committed file is not what Rust writes.
- ⚠️ **A note older than 8,191 epochs (about 682 years) cannot be proven** by a circuit that looks `k` up. It has been worth zero since age 7,909.
- **A Merkle path, never a logarithmic-derivative lookup** (D-837 item 1: that adds a commitment).
- **What the leaf's binding of the age means for the 13-bit check and the single decomposition** ("The index is the age", above). A leaf holds its own age, so an age above 8,191, or a path chosen by a second index, reaches no leaf and no false `(age, k)` pair verifies without a hash collision. The two are therefore a second line, and no witness short of a Poseidon2 collision separates their removal at the lookup: the tests that kill those mutants look at the walk (`kRootFrom` against a root Rust wrote for the wide age) and at the gadget's shape (`payment/klookup_test.go`).
- **Code:** the one Rust copy of the convention and the tags is `reference/phase1-math/src/k_tree.rs` (the root and the 13-element path of an age, the hash given as a closure); the constraints are `payment/klookup.go` and `payment/klookup_hash.go`.
- **Tested:** `story_17_26_*` (`phase1-math`, `vectors`), `TestStory1726*` (`payment`, `payment2`), and the `k lookup` mutants of `mutants_v2.py` and `mutants2_v2.py` (the old suite's nine moved there with the fold). Budget: `results/klookup-budget.txt` (the dated record of the gadget added to the OLD circuits; the running counts are §9's).
- **Reviews:** Heiko's read, 2026-12-08 (by reading, nothing run): no flaw found in the gadget, not certified; it assumes collision resistance of the tagged Poseidon2 sponge. It is internal and is not external review (I-9). Jawad's attack on the whole new circuit is Story 17.26a's.

### 9 The payment statement of the circuits (written by Story 17.26a; the running circuits since Story 24.7a P2; D-837, D-900, D-901, D-904, D-907) `[CANDIDATE]`

**This is the statement of the circuits in `payment/` and `payment2/`** (Story 24.7a P2 moved the circuits written as `payment_v2/` and `payment2_v2/` onto those names and removed the old ones). ⚠️ **The circuits only:** no verification key is yet made from them, and the committed keys, the pins, the node's verifier, the wallet's prover, the wire types and the genesis are still the OLD statement's; they follow in this same story (Story 24.7a, the one cutover). Nothing here is audited and nothing clears I-9.

**Public inputs, in the order the proof binds them.** No age and no `k` among them.

| Circuit | Public inputs |
|---|---|
| one input (10) | `root, nullifier, out0, out1, epoch, city, fee, owed, ct0, ct1` |
| two inputs (13) | `root, nf_a, nf_b, out0, out1, epoch, city_a, owed_a, city_b, owed_b, fee, ct0, ct1` |

**What changes in the statement.**

- **The age and `k` are private**, per input. The same age satisfies `stamp + age == epoch` and is the index of §8's lookup; `k` is what that lookup holds; `owed` is the minimum for that `k`. The node no longer sees or derives either. A note older than 8,191 epochs cannot be proven (§8).
- **The outputs are two slots, 0 and 1, with no roles.** Each is `H(TAG_NOTE, pk_i, v_i, r_i, epoch)` with a free `pk_i`: neither is bound to the spender's key. Value is conserved over both: `amount == v0 + v1 + owed + fee` (two inputs: both amounts, both `owed`). ⚠️ The wallet's rule that change stays under its own key (D-907) is a wallet rule, not a circuit one. ⭐ **Story 22.3 (D-837 item 2): the slot no longer labels the change.** The wallet draws which slot holds the payment and which the change with the operating system's random generator, one unbiased bit for each payment (`wallet/src/pair_pay.rs::choose_slot`; a one-input payment, a two-input payment and a sweep alike), and returns the two outputs BY ROLE (`recipient_commitment`, `change_commitment`); the block appends the leaves in slot order; the wallet's scan tries every output against both its change tag and its pair tags, and Story 21.9's inclusion match takes the two leaves in either order. **What is, and is not, shown:** the circuit binds neither slot, both tags are 4 B, and the slot is a coin, so no field's width, position or order says which output is the change. The handshake trailer belongs to the PAYMENT, not to an output: its flag says it is there and slot 0's digest absorbs `h` whichever role slot 0 holds, so with the change in slot 0 the trailer is bound through the change output's digest and the recipient, in slot 1, still finds it (a first payment is 1,551 or 1,593 B in either order; the trailer shows that a payment is a first payment, never a slot's role). **One mark remains, by reading (D-907 item 1):** a recipient tag repeats if a counter repeats (two live copies of one store), and a change tag never does (it hashes `cm`), so in that already linked case the repeating output is the recipient's. This says the slot no longer labels the change; it does not say payments cannot be linked (D-837 item 1's wording rule).
- **The nullifier is `[TAG_NULLIFIER, sk, commitment, r]`** (D-900 item 2), with `r` the same wire that opens the commitment. A free `r` is unlimited double spending. It still does not depend on the leaf index, so §3's named invariant holds: duplicate commitments collapse.
- **No ephemeral key.** An output's bound bytes are `ciphertext (40) ‖ tag (4)`, 44 bytes, both tags 4 bytes (D-907 item 1), packed into 31-byte big-endian words from the front: `w0` (31 bytes), `w1` (13).

| Digest | Preimage |
|---|---|
| slot 0 (`ct0`) | `[TAG_CIPHERTEXT, 44, w0, w1, h]` |
| slot 1 (`ct1`) | `[TAG_CIPHERTEXT, 44, w0, w1]` |

- **`h`, the trailer hash,** is a private field element of the circuit, which does not open it. The node is to derive it from the carried bytes and so bind them (D-901 item 1's default; Jean's alternative is not built). Slot 0 absorbs it whichever role slot 0 holds (D-904 item 5), flag 0 included. The sponge's capacity holds the number of inputs, so one slot's digest is never the other's.

| Role | ASCII | Tag (field, hex) | Preimage |
|---|---|---|---|
| `TAG_TRAILER` | `AGC/v1/trailer` | `0x4147432f76312f747261696c6572` | `[TAG_TRAILER, L, word_0, …, word_{n−1}]` |

- **The canonical encoding of `h`.** The bytes are `flag ‖ trailer`, `L` of them: `L = 1` (flag 0, no trailer) or `L = 801` (flag 1 and the 800-byte handshake). They are packed into 31-byte big-endian words from the front; the last word is shorter and is never padded (`L = 1`: one word; `L = 801`: 26 words, the last of 26 bytes). `L` is absorbed. A node refuses any other flag or length (Story 17.27's code, not written here). No circuit hashes this tag; it is registered here because the digest binds its output.
- **Range checks.** `epoch`, `stamp` 32 bits; `amount`, `v0`, `v1`, `fee`, `owed` 64; `k` 128 (and `k ≤ 2^64` by the demurrage check); the age 13 (inside §8's lookup); the leaf index 40; `city` 16; every ciphertext and tag byte 8. `h`, `sk`, the `pk`s and the blindings are field elements.
- **What a node must still check:** the root window, `epoch`, the fee floor, the nullifiers unspent, each digest against the carried bytes, `h` against the carried `flag ‖ trailer`, each city a roster city a payment may name (the circuit bounds it below 65,536 only), and every public field element carried canonically, below p (as today).

Known answers (Rust, `vectors/`, `story_17_26a_the_registrys_known_answers_hold`; `pat s` as in §4: byte `i` is `(7i + s) mod 256`; the digests take 40 bytes of `pat 3`, 4 of `pat 5`, and `h = 11`; the long trailer is flag 1 and 800 bytes of `pat 7`):

```
nullifier(8, 9, 10)        = 0x0add4e501f577f660ad4dd582597709fdb66b5e0b84db258b5796034fe336aec
digest0(pat 3, pat 5, 11)  = 0x06f3407e377060dee4e6313f0851e6492ee96a600d93a32525baa0d7176fa115
digest1(pat 3, pat 5)      = 0x25c9bf99efa1b45b136556b5132fee9c0dc93af944258a6bb0a836cd6506a0a7
trailer(flag 0)            = 0x035d39663f7cbb3a470afd2d838bd2b02493b6f25157fd208cbd00463ca59592
trailer(flag 1, pat 7)     = 0x0d12d0b1db8738bfa72fdc7bd330689c0dd30686fc06e0e82362601d5516104e
```

- **Counts** (`TestStory1726aBudgets`, the dated record `results/payment-v2-budget.txt`): 57,872 constraints + 10 public of 65,536; 106,454 + 13 of 131,072. The powers of tau do not move and there is no commitment (`Compile()` refuses one).

**What the circuits refuse** (each a named test or an attack case in `testdata/cases.json` and `cases2.json`; the circuit proves nothing outside this list): a free `r` in the nullifier; a thief's `sk` against the victim's note in the tree; every wire that is read twice, freed at one of its reads (the 35 and 70 `freed_*` cases of Story 24.7c, `payment/freed_test.go`'s `TestStory247cEveryFreedWireIsRefused`, and `payment2/freed_test.go`'s); an age at or above 8,192, or a `k` the table does not hold at that age (§8); an `owed` above the minimum for that `k`, or value not conserved; a byte above 255 in a ciphertext or tag; a leaf index above 40 bits; in the two-input circuit, equal nullifiers or equal leaf indices (the same note twice), and inputs under two roots or two keys; any constraint system that carries a commitment. **The old statement's nullifier is refused too**: the cases `nullifier_of_the_old_statement_without_r` (one input) and `nullifier_a_without_r`, `nullifier_b_without_r` (two) must not verify. The refuse cases also include `digest0_in_slot_1s_form` and `digest1_in_slot_0s_form` (a digest in the other slot's form), `trailer_hash_*` changes and `age_8192_has_no_leaf`.
- **Code:** `payment/` (the one-input circuit and `SpendChecks`, the per-input rules, written once; the permutation and its constants, the tree walk, the demurrage check and its hint, and §8's gadget: **one copy of each**) and `payment2/` (the two-input circuit, which imports `payment`). Story 24.7a P2 folded the two copies of Story 17.26a into one; the constants file is written only by `gen_constants.py`, from `poseidon2/src/constants.rs`.
- **Tested:** `story_17_26a_*` (`vectors`), `TestStory1726a*` and `TestStory247c*` (both packages), `mutants_v2.py` and `mutants2_v2.py` (the two mutation suites that `check.sh --all` runs). **Reviews still owed:** Heiko's under-constraint read and Jawad's attack on these two circuits.
