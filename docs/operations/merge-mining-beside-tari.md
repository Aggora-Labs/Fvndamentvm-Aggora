# Mining AGC beside Tari, in one Monero coinbase — Story 4.2

> 💻 **Amelia, 2026-09-28.** Story 4.2, the evidence for **M-2** (`design.md` §8): *pools add AGC more readily if it rides beside Tari in the
> same Monero coinbase at no extra cost.* `[MEASURED]` came out of a run of `testnet/scripts/dual_aux.sh` on this machine (the files the tables quote
> are committed under `testnet/results/story-4-2/`); `[READ]` was read in a source file or a public spec, and no test here exercises it; `[DERIVED]` is
> arithmetic on measured values.
>
> ⚠️ **Loopback, and difficulty 1 on every chain: no proof-of-work is exercised** (the "miner" does no hashing). What is real is verification: `monerod`,
> the Tari node and `agc_node` each verify the Monero block, its RandomX hash, the merge-mining tag and the aux merkle path themselves. Nothing here clears `I-9`.
> ⚠️ **Nobody at the Tari project or at P2Pool was contacted** (`Ask First`). Tari was cloned from its public repository at the pinned commit, and P2Pool's
> merge-mining spec and README were read from its public repository, `github.com/SChernykh/p2pool`, on 2026-09-28; that is all. **P2Pool's revision was not recorded**
> when it was read, so every `[READ]` quotation from it is "as of that date, default branch", not pinned the way Tari's is.

## 0. The answer

- ✅ **One Monero block whose coinbase carries both Tari's and AGC's hashes is accepted by both chains**, from an **unmodified Tari v6.0.0 node** and an
  `agc_node`, and both accepted headers prove work of that same Monero block. **A block tagged for AGC alone is accepted by AGC.** A block tagged for another chain,
  and a block whose merkle path does not tie to the coinbase, are **refused by AGC for the merge-mining reason** (§4). `[MEASURED]`
- ✅ **It is P2Pool's tag and Tari's code.** AGC's node verifies with the tag code it inherited from Tari (`check_aux_chains` and the tag, unchanged by this story: it adds tests and a named entry point for the id); nothing about the tag is an AGC rule. `[READ]` + `[MEASURED]`
- ✅ **AGC's aux-chain id does not collide with Tari's**, and is pinned (§2). ⚠️ It is the genesis block's hash, so it is **provisional until Story 7.4 stamps the genesis**.
- ⚠️ **M-2's evidence is half.** The **node** side costs a pool nothing: Tari's node needs no change and AGC is an ordinary aux chain. The **pool** side is
  **not a config line for a pool that runs Tari's own merge-mining proxy**: that proxy builds one-chain tags and stops (`unimplemented!`) at a second. For P2Pool it is **one more `--merge-mine`
  flag**, but only if P2Pool's Tari client accepts `agc_node` over Tari's gRPC (**untested**) or once `agc_node` implements P2Pool's JSON-RPC (Story 4.6, not built). §5 has the diff and the numbers.

## 1. What runs, and how to run it

| | |
|---|---|
| Monero | `monerod v0.18.5.1`, `--regtest --fixed-difficulty 1` (the pinned binary, `fetch_monerod.sh`) |
| Tari | **`minotari_node` built from Tari's own repository at `TARI_COMMIT` (`97aa59ec…`, v6.0.0), unmodified**: `fetch_tari.sh` refuses any checkout that is not exactly that commit or has local changes, and records the binary's sha256. Not built from `node/`: that is AGC's fork |
| AGC | `agc_node` on `localnet` (wire byte `0x29`, D-20) |
| The pool | `testnet/tools/dual_aux_pool`: builds the Monero coinbase's tag with Tari's `monero_rx` code, asks each node for a block **with its coinbase** (`get_new_block_template_with_coinbases`), hands each chain its own block |
| Control | tmux: one session `agc-dual-aux`, one window per process, read-only to watch: `tmux attach -r -t agc-dual-aux` |

```bash
testnet/scripts/dual_aux.sh --tari --agc --monero regtest    # ~5 min: two lone nodes each wait out a DHT bootstrap; the scenarios take under a minute
testnet/scripts/dual_aux.sh --agc --monero regtest           # no Tari: AGC alone, and the negatives against a made-up second chain
testnet/scripts/fetch_tari.sh                                 # only the Tari checkout + build (~15-30 min cold), prints the binary
cd node && cargo test -p tari_core --release merge_mining     # the same claims in-process, through verify_header (8 tests)
```

**Why the pool links Tari's crates and not `node/`'s.** The AGC fork's gRPC block header dropped two of Tari's fields (`validator_node_mr`, `validator_node_size`, Story 2.5),
so only Tari's own messages round-trip a Tari block byte for byte; AGC's header is a subset, so Tari's messages round-trip AGC's too. `build_dual_aux_pool.sh` builds the
driver outside the repo against the pinned checkout. **Why the nodes build the coinbase:** a coinbase is signed under the network it belongs to (the byte that domain-separates every hash
differs between Tari's localnet and AGC's), so a client that signs its own can serve one chain. The first attempt did that, and Tari's node refused its kernel signature
("Verifying kernel signature"); `get_new_block_template_with_coinbases` (the call for software that assigns the coinbase itself; both nodes serve it) has the node sign.

## 2. The aux-chain id (Task 1)

**There are two ids, and only one is consensus.**

**(a) `unique_id`, the 32 bytes that decide a chain's place in the tag.** P2Pool's spec: *"Each of the aux chains must provide a 32-byte value `unique_id` that singles it out from any other chain. Genesis
block's hash is a good choice for this value, but it can be anything else really."* A chain's leaf in the aux merkle tree is `SHA256(unique_id | nonce | "m") % N`, and the nonce is
brute-forced "until all N chains are assigned different slots". `[READ]` `SChernykh/p2pool` `docs/MERGE_MINING.MD`. The spec adds: *"Forked chains can choose whether to keep their `unique_id` or change it.
If they keep it, it will be impossible to merge mine with the chain they forked from because they will always be assigned the same slot."* **AGC is a fork of Tari's code, so this is the collision the
spec warns of, and it is what "must not collide with Tari's" means.**

**Decision: AGC's `unique_id` is its genesis block's hash, the derivation the fork already has.** `check_aux_chains` (`monero_rx/helpers.rs`) takes the genesis hash as the id, and both nodes hand it out with every block
(`GetNewBlockResult.tari_unique_id`, which the driver checks equals the hash of the genesis header). AGC's genesis differs from every Tari genesis, so the ids differ by construction; **tests pin it**
(`node/base_layer/core/src/blocks/genesis_block.rs`, `aux_chain_unique_id`, and the two `merge_mining_aux_chain_id_*` tests). `[MEASURED]`
`aux_chain_unique_id(network)` answers only in a process running `network` (a header's hash is domain-separated by the process's current network, not by the argument) and returns `None` otherwise.

| chain and network | `unique_id` (genesis hash: first four and last two bytes) |
|---|---|
| **AGC** mainnet | `e1896a92…496f` |
| **AGC** testnet | `85526fe4…2a05` |
| **AGC** localnet | `b53fa833…4aa7` |
| Tari mainnet | `01f0cf66…5990` |
| Tari stagenet | `a100a8fb…72c2` |
| Tari nextnet | `15fdb3fe…189e` |
| Tari localnet | `bd2126f3…ef3f` |
| Tari igor | `486f0f75…6e00` |
| Tari esmeralda | `3c3681ad…3621` |

Full values are in the tests. Tari's are reproduced by `dual_aux_pool --print-tari-genesis-ids` (built against Tari's own crates); its `localnet` line equals what the running Tari node reports.
The tests assert: every AGC id differs from every Tari id and from every other AGC id, and for every AGC network against every Tari network a nonce below 64 gives them different slots in a two-chain tag.

⚠️ **It is a genesis constant, and it moves with the genesis.** Change one byte of the genesis and the id changes, and with it every pool's slot for AGC in every tag: a fork for merge miners. The pinned test fails when that
happens. **Story 2.6d** (the note-model genesis) and **Story 7.4** (the launch timestamp, and the Monero block hash P-9 embeds, accepted in D-42) change the genesis on purpose: **the pin is provisional until 7.4 stamps it, and is then not to be re-pinned.**
Pools that follow P2Pool's API ask the node for the id at run time (`merge_mining_get_chain_id`, Story 4.6), so nobody has to hard-code it.

**Not done, and why (for the founder if he wants it).** An explicit constant chosen now (say a hash of `"AggoraCoin aux chain <network>"`, in D-20's style) would make the id known before the genesis exists. It would change `check_aux_chains`
(inherited security-hardened consensus code: the GHSA-3qmx-q9pv-f3m4 fixes) and about forty of its tests to read the constant instead of the genesis hash, for a benefit P2Pool's runtime `get_chain_id` already gives. The genesis-hash rule is P2Pool's own suggestion and Tari's behaviour.

**(b) The proxy's chain name, `"agc"`.** The merge-mining proxy reports its chain in the `_aux.chains` array of every response (the xmrig-proxy aux-chain convention); the fork still said Tari's `"xtr"`
(`private-testnet.md` §7 flagged it). A pool that runs both proxies tells the two chains apart by that string, so it is now **`"agc"`** (`proxy/inner.rs`, `AGC_CHAIN_ID`, with a test). A name, not consensus.

## 3. How one Monero coinbase carries both

**The tag** (`[READ]` P2Pool `MERGE_MINING.MD`; Tari's `monero_rx/merkle_tree_parameters.rs` implements it): in the coinbase's `tx_extra`, one sub-field: byte `3` (`TX_EXTRA_MERGE_MINING_TAG`), a length,
a varint of the **parameters**, and the **32-byte merkle root**. The parameters are `bits 0-2: N-1 (the width of the chain count) | the chain count - 1 | the 32-bit aux nonce`; for two chains they are
`(nonce << 4) | 8`. One chain is the plain form, parameters `0` and the root is the chain's hash itself (a zero-depth tree), which is what every block of Story 4.1's network carries.
A test (`merge_mining_the_two_chain_tag_parameters_are_the_p2pool_layout`) checks that layout against the spec's bit table, not against `to_varint`.

**Each chain gets its own merkle path**: for Tari and AGC the other chain's hash is the only sibling. What each node checks, in `verify_header` → `check_aux_chains` `[READ]`, in this order: exactly one tag; the parameters are the canonical encoding of what they decode to;
`hash_position = SHA256(unique_id | nonce | "m") % N` from its own genesis hash; the proof's branch length is the length that position and count imply; no unread path bits; the path bitmap encodes that position;
the root the path reconstructs from its own hash **is the root in the tag**; then the coinbase's own path to the Monero block's merkle root. **A block tagged for another chain fails the position or the root check; a path that does not tie fails the length, position or root check.**

**What the pool does** (`dual_aux_pool`; about 40 lines are the multi-chain part, the rest is monerod and gRPC plumbing): a Monero template from monerod, a block with coinbase from each node, the smallest nonce that gives the chains different slots (P2Pool's `find_aux_nonce`), the hashes
in slot order, the root, `insert_aux_chain_mr_and_info_into_block`, the reserved nonce space shrunk by exactly the tag's size so the block weighs what monerod priced, then `construct_monero_data` per chain and `submit_block`.
**Every piece of the tag is Tari's `tari_core` function.** The one thing the driver writes is the slot rule (`tari_core` keeps it private): the nodes recompute it, so a wrong copy is a rejection, not a silent pass.

## 4. Results `[MEASURED]`

`testnet/scripts/dual_aux.sh --tari --agc --monero regtest`, 2026-09-28, result `testnet/results/story-4-2/dual_aux-20260928T213514.json` (the run of the committed driver and script, after the third review; the runs `…195031.json`, `…204542.json` and `…212252.json` gave the same table): **13 of 13 checks passed.** Every refusal below is a refusal **for the merge-mining reason** (the driver
checks the node's message, which the nodes pass through gRPC because they run with `base_node.report_grpc_error=true`), never for a stale height or a broken coinbase, and after every refusal the node's tip is unchanged. Every acceptance is a node whose **tip became that block**.
**Every `wrong-id` and `bad-path` case has a control:** right after the refusal, the *same aux block* is handed over again with the honest tag and path, and it is accepted, so the only thing that differed is what the case names.
The `cross-chain` case (an AGC-only block handed to Tari) has **no control of its own**: Tari's acceptance of its own blocks in `tari-only` and `dual` shows the node and the driver work, but at other heights, not for the same block.

| scenario | what is built | what happened |
|---|---|---|
| **tari-only** (baseline) | one-chain tag over Tari's hash, 35 bytes in the coinbase | the unmodified Tari node accepts: the pool and Tari interoperate |
| **dual** | two-chain tag, nonce 10 (the smallest that separates the ids), Tari in leaf 0 and AGC in leaf 1, **36 bytes** in the coinbase | **both accept**, from one Monero block (height 2). Each accepted header's `pow_data` carries the same Monero blockhashing blob, and it is the block monerod holds at that height, whose coinbase tag reads back as *2 chains, nonce 10, that root* |
| **dual, other leaf order** | nonce 13, AGC in leaf 0 and Tari in leaf 1 | both accept, the same three checks |
| **agc-only** | one-chain tag over AGC's hash | AGC accepts |
| **cross-chain** | an AGC-only block handed to Tari | **Tari refuses**: *the proof reconstructs root … but the merge mining tag commits to …* |
| **wrong-id (a)** | AGC's hash placed by another chain's `unique_id`, nonce chosen so its leaf is not AGC's | **AGC refuses**: *the path bitmap encodes leaf position 0, but this chain is assigned position 1*. Control (same nonce, AGC's hash in AGC's own leaf): accepted |
| **wrong-id (b)** | a block a Tari-only pool made (tag over Tari's hash), handed to AGC with AGC's own hash | AGC refuses: *the proof reconstructs root … but the tag commits to …*. Control: accepted |
| **wrong-id (c)** | a two-chain tag with no AGC leaf, and AGC's hash relabelled into a proof | AGC refuses: same reason. Control: accepted |
| **bad-path, sibling** | honest tag; the path's sibling is not the other chain's hash | AGC refuses: *reconstructs root … commits to …*. Control: accepted |
| **bad-path, bitmap** | honest tag; the path bitmap names the other leaf | AGC refuses: *encodes leaf position 0, but … assigned position 1*. Control: accepted |
| **bad-path, branch** | honest tag; the branch is empty though two chains need one hash | AGC refuses: *branch length does not match the chain count*. Control: accepted |
| **bad-path, root** | the coinbase's tag commits to a different tree than the proof belongs to | AGC refuses: *reconstructs root … commits to …*. Control: accepted |
| **agc-only again** | after all the above | AGC accepts: the refusals left the node healthy |

`dual_aux.sh --agc --monero regtest` (AGC and monerod only; the "other chain" of the negative cases is a made-up one) and `--tari --monero regtest` (the baseline) were run too, and pass: `dual_aux-20260928T195525.json` (9 checks, AGC accepted 9 blocks) and `dual_aux-20260928T200058.json` (1 check).
After the review's patches (the proxy's chain name asserted where it is written, a sweep test that records real layouts, driver deadlines and a recorded error path, script fixes) the full command was run again on a rebuilt `agc_node` (`--build`): `dual_aux-20260928T204542.json`, **13 of 13 again**,
with the same scenarios, the same verdicts, the same nonces (10 and 13) and the same accepted counts as the first run (Tari 3, AGC 11, Monero 5), and a `command` field saying how the script was called. After the second review's patches (the driver's dependencies locked, a hard-coded tag limit tied to `--reserve_size`, no silent zero height, `listening()` reading the pane log) it was run once more, `dual_aux-20260928T212252.json`: **13 of 13**, the same nonces, verdicts and counts. The third review found that `dual`'s `that_block_is_the_one_monerod_holds` compared the accepted headers with the block the driver assembled, never with monerod's copy; it now also requires monerod's block at that height to have the same blockhashing blob. Run again, `dual_aux-20260928T213514.json`: **13 of 13**, the same nonces, verdicts and counts, and that field true in both `dual` rows. **That is the only run of the committed driver and script** (§8); the tables above quote it.

**Cross-checks from another interface:** the driver counted 3 blocks accepted by Tari, 11 by AGC (2 from `dual`, 2 `agc-only`, 7 controls) and 5 Monero blocks submitted to monerod; each node's HTTP query service says heights 3 and 11, and monerod's height is 6 (a regtest chain starts at 1). `dual_aux.sh` fails if they disagree.
The ids the run used are the ones in §2: AGC `b53fa833…` (localnet: the value the pinned test computes, read back here from a running `agc_node`), Tari `bd2126f3…`.

**The same claims in-process, through the check a node runs** (`cd node && cargo test -p tari_core --release merge_mining`, 8 tests `[MEASURED]`): the two-chain tag is accepted by both chains for either leaf order, and every chain's block is accepted for 2, 3, 4, 5, 6 and 8 chains over several layouts each; AGC alone is accepted and is not Tari's block (and Tari's is not AGC's);
a block tagged for another chain is refused (three shapes); a path that does not tie is refused (wrong sibling, wrong leaf, empty branch, over-long branch, an unread path bit, a coinbase that commits to another tree) for **both** leaf positions; the tag's parameters match the P2Pool spec's bit table; the ids are pinned and never collide.
**The tests can fail:** with `check_aux_chains`' position check and its root check disabled by hand, 4 of the 6 `dual_aux_merge_mining` tests fail (reverted; not kept as a test).

## 5. What a pool operator must change (the M-2 evidence)

**Bottom line.** On **Monero's side** adding AGC to a pool that merge-mines Tari costs **one byte** of coinbase **for two chains and a small nonce** (the tag is 35 bytes for one chain and **36** for two at the nonces measured, 10 and 13) and nothing else: monerod accepted the block, the reserved nonce space absorbs the tag so the block weighs what monerod priced.
The tag's parameters are a varint that grows with the nonce (one more byte from nonce 1,024 up: two chains find a separating nonce in about 2 tries) and with the chain count. On **Tari's side** it needs
no change to Tari's node (the unmodified v6.0.0 accepted its block from the two-chain coinbase) and no change to the miners' software; what it does add is one hash in the merkle proof each Tari header carries (**+32 bytes a header**, `[DERIVED]` from the proof's branch length: one sibling for two chains, none for one), and the same for AGC's. The cost that matters is in the **pool's software**, and it depends on which software that is.

**5.1 Run an `agc_node`** (every pool, every option). Its config is the mining variant of the presets (`c_base_node_b_mining_allow_methods.toml`: gRPC on, and `get_new_block_template_with_coinbases`, `submit_block`, `list_headers`, `get_tip_info` allowed: the same block that makes a Tari node mineable, and what `dual_aux.sh` writes).
It costs ~310 MB resident once it has verified a block (`private-testnet.md` §4), and at 1B wallets ~21 Mbit/s inbound (`design.md` §9). Nothing else on the pool's machine changes.

**5.2 The pool software: three shapes.**

| the pool runs | to add AGC it must | evidence |
|---|---|---|
| **P2Pool v4+** (D-28's launch pool) | add a flag. P2Pool merges Tari over Tari's own gRPC, `p2pool --wallet XMR_ADDRESS --merge-mine tari://TARI_NODE_IP:18102 TARI_ADDRESS`, and any other chain over its JSON-RPC aux API, `--merge-mine IP:PORT ADDRESS`. So **one more `--merge-mine`**: `tari://127.0.0.1:GRPC_PORT AGC_ADDRESS` if P2Pool's Tari client accepts `agc_node`, or `127.0.0.1:PORT AGC_ADDRESS` once `agc_node` implements the JSON-RPC (Story 4.6) | `[READ]` P2Pool's README. ⚠️ **Not run.** The Tari route is a **lead, not a result**: `agc_node` answers the very calls the driver makes (`get_new_block_template_with_coinbases`, `submit_block`, `list_headers`, and `tari_unique_id` with every block), which is what a Tari-native client needs, but whether P2Pool's Tari client accepts it is untested (see the address caveat below) |
| **Tari's `minotari_merge_mining_proxy`** (xmrig → proxy → monerod) | **change code**, not config: the proxy builds one-chain tags and stops at a second (`block_template_manager.rs`: `calculate_aux_chain_merkle_root` is `unimplemented!("Multiple aux chains for Monero is not supported yet, only Tari.")` and `add_monero_data` writes the tag with `(1, 0)`). Two proxies in a row do not work either: the second refuses a coinbase that already has a tag | `[READ]` Tari v6.0.0 (`97aa59ec`, the same file in `node/`). The diff below `[MEASURED]`: it applies to Tari v6.0.0, compiles, and its unit test and every existing test pass |
| **its own software** | the multi-chain part of `dual_aux_pool`: the slot rule, the nonce search, the ordered hashes and their root (`slot`, `find_nonce`, `layout`, `with_root`: about 40 lines), then `construct_monero_data` and a `submit_block` once per chain | `[MEASURED]`, §4 |

**5.3 The diff (Tari's proxy), step 1 of 3.** `testnet/tools/dual_aux_pool/tari-proxy-multi-aux.patch` (3 files, +95 −14; against Tari v6.0.0, `97aa59ec`; the files are Tari's, under Tari's BSD-3-Clause licence, and the patch's first lines say so):
apply it to **a copy** of Tari's tree (`cp -r ~/.cache/agc-testnet/tari-97aa59ec/src /tmp/tari-mm && cd /tmp/tari-mm && git apply <repo>/testnet/tools/dual_aux_pool/tari-proxy-multi-aux.patch`), **never to the checkout `fetch_tari.sh` keeps**, which refuses a modified tree. To re-check the `[MEASURED]` claim in §5.2, run `cargo test -p minotari_merge_mining_proxy` in that copy.
`Cargo.toml` and `Cargo.lock` gain `sha2`, and the function that hard-stops today becomes the working one (abridged here; the patch has it in full):

```diff
-pub fn calculate_aux_chain_merkle_root(hashes: AuxChainHashes) -> Result<(monero::Hash, u32), MmProxyError> {
-    if hashes.len() > 1 {
-        unimplemented!("Multiple aux chains for Monero is not supported yet, only Tari.");
-    }
-    Ok((*hashes.first().ok_or(MmProxyError::MissingDataError("No aux chain hashes provided".to_string()))?, 0))
+pub fn calculate_aux_chain_merkle_root(
+    chains: &[(FixedHash, monero::Hash)],           // (unique_id, merge mining hash) per aux chain
+) -> Result<(monero::Hash, u32, AuxChainHashes), MmProxyError> {   // (root, aux nonce, hashes in leaf order)
+    ... one chain: the hash itself, nonce 0 ...
+    let leaf = |unique_id, nonce| SHA256(unique_id | nonce | "m") % n;
+    let nonce = (0..10_000).find(|nonce| every chain has a leaf of its own)?;    // P2Pool's find_aux_nonce
+    ordered[leaf(unique_id, nonce)] = hash;  ...  tree_hash(&ordered)
 }
 ...
-    monero_rx::insert_aux_chain_mr_and_info_into_block(&mut monero_block, aux_chain_mr.to_bytes(), 1, 0)?;
+    monero_rx::insert_aux_chain_mr_and_info_into_block(&mut monero_block, aux_chain_mr.to_bytes(), aux_chain_count, aux_nonce)?;
```

For one chain it changes nothing at run time (the tag is still `VarInt(0)`), which is why it is safe to take first. **Steps 2 and 3 are not in it:** (2) a second `base_node_grpc_address` in the config, a second gRPC client, and both chains' `(tari_unique_id, merge_mining_hash)` passed to the function above
(`BlockTemplateData` holds one Tari block today: it must hold one per chain), **and the reserved space must follow the tag**: the proxy asks monerod to reserve `TARI_MERGE_MINING_TAG_SIZE` (35 bytes, the one-chain tag) and `remove_reserved_merge_mining_tag_space` later removes exactly that constant,
but a two-chain tag is 36 bytes or more, so a proxy that leaves it at 35 builds a coinbase that weighs more than the template monerod priced (`dual_aux_pool`'s `assemble` shrinks the space by the size of the tag it wrote); (3) `handle_submit_block` (`proxy/inner.rs`) builds one `MoneroPowData` and submits one block: it must call `construct_monero_data` and `submit_block` for each. `dual_aux_pool` (`work`, `submit`) is the working reference for both.
`[DERIVED]` This is a code change of the order of a few hundred lines in a proxy the pool did not write, so for a pool running Tari's proxy **"a config line" is not true**.
⚠️ **The nonce search is capped at 10,000 in the patch and in the in-process tests** (the driver's cap is 100,000). A nonce that gives N chains N different slots turns up about once in N^N / N! tries: 2 for N=2, 11 for N=4, 416 for N=8, 2,755 for N=10, 7,147 for N=11, 18,614 for N=12. The chance that no nonce under the cap works is about `e^(-10,000 / expected tries)` `[DERIVED]`: under 10^-10 to eight chains, ~2.6% at ten, ~25% at eleven, ~58% at twelve. So the cap is sound to about nine chains and fails more and more often above that; the patch's error text ("equal unique_ids?") may then be the cap, not equal ids.

**5.4 What a pool pays per block, beyond Tari `[DERIVED]` from the run:** one more template request when it refreshes, one more `submit_block` when it finds a solution, two SHA-256 (one per chain) per nonce tried (AGC beside Tari on localnet needed nonce 10, so eleven rounds), one merkle hash for the tag's root, one byte of coinbase. No second Monero template, no second RandomX evaluation
for the pool (each *node* evaluates RandomX to verify, as it does today).

**5.5 Two things that would make it dearer than that, and that this run could not show.**
- ⚠️ **AGC's address text is not Tari's** (D-20: `0xA5` does not fit one base58 digit, so an address is one base58 string of its bytes). Pool software that validates the wallet address it is given with Tari's parser before forwarding it will refuse AGC's. `dual_aux_pool` does not parse it (it hands the string to the node). Untested against P2Pool. `[DERIVED]` ⭐ **Tested by Story 19.16 (2026-12-11):** P2Pool v4.18.1's JSON-RPC client does not parse the aux wallet (a 9-character label went through as given), but it drops one over 763 characters, so AGC's 1,186-character pair address arrives as `""` and the node refuses it `-32602` (D-858; `testnet/results/story-19-16/notes.md`); the node pays its own key file whatever the label (§7).
- ⚠️ **Pools that solo-mine Tari only** (P2Pool's README: "Tari will be mined in solo mode (only full Tari blocks can be mined for now)") may have the same restriction for a second chain. ~~Not examined.~~ ⭐ **Examined by Story 19.16 (2026-12-11, `testnet/results/story-19-16/reward-split.md`, from the pinned P2Pool v4.18.1 source): every aux chain is "solo" in P2Pool.** P2Pool sends each aux chain one fixed `address` per node (the `WALLET` of `--merge-mine`) and submits a solution only from the node whose own miner met the aux difficulty (`stratum_server.cpp:428-450`, `p2pool.cpp:938-1018`); its PPLNS window splits Monero's reward alone. So an AGC block found through P2Pool pays the key file of the AGC node that P2Pool node polls (D-858), never the sidechain's miners. `[CANDIDATE]`.

**5.6 What this says about M-2** (*"if adding AGC costs a pool more than a config line, 'pools add AGC at no extra cost' stops being true and the launch plan needs rewriting"*):
- ✅ **The chain side of the claim holds**: Tari's node and AGC's are ordinary, independent aux chains in one coinbase; nothing on either needs to know about the other; one byte of coinbase.
- ⚠️ **The pool side holds for P2Pool only if `agc_node` is acceptable to it, which ~~is untested~~ Story 19.16 tested on a relay rung only (below; DW-2076 open); it does not hold for Tari's own proxy.** D-28's plan is P2Pool first, so **the launch plan is not invalidated, but its evidence is thinner than the spike's S-4 suggested**: S-4 read that Tari implements the multi-aux tag, and it does, on the *verifying* side; the *building* side in Tari's own proxy does not.
  ⭐ **Tested by Story 19.16 (2026-12-11), on a relay rung whose standing is the room's (DW-2076): conditional on that ruling,** `agc_node` is acceptable to the real P2Pool v4.18.1 through the JSON-RPC route (Stories 19.14, 19.15): both chains accepted their own blocks in one run, with no change to P2Pool (`testnet/results/story-19-16/README.md`); its Tari route is UNIMPLEMENTED by `agc_node` (step 1). For M-2 that is a config line for a P2Pool operator, plus an AGC node of their own if they want AGC's reward (§5.5). ⚠️ The run reached P2Pool's client only through a `get_info` relay, because the pinned P2Pool refuses a private regtest chain (§6, DW-2076); a P2Pool on Monero's mainnet does not meet that check.
- 📐 **The cheapest next step before Story 4.6 is built:** run P2Pool against `agc_node` with `--merge-mine tari://…`. If it works, Story 4.6 shrinks to whatever the address text needs; if not, the error says what 4.6 must implement. Not done here: it needs P2Pool (an external download and an experiment on P2Pool's terms), and running it is not the same as asking its maintainers, but the founder should say.
  ⭐ **Done by Story 19.16 (2026-12-11, `testnet/results/story-19-16/step1.md`): it does not work, and the error says why.** The pinned P2Pool release binary (v4.18.1) reaches its merge-mining client only on a Monero chain it accepts (see §6); there, its Tari client connected to `agc_node`'s gRPC port and asked `GetTipInfo` every 0.5 s for two minutes, and every call came back **UNIMPLEMENTED** (gRPC status 12, no message): `agc_node`'s service has none of Tari's `GetTipInfo`, `GetNewBlockTemplateWithCoinbases` or `SubmitBlock`. Serving that mode would mean a second, Tari-shaped block and coinbase interface and a payee taken from P2Pool's address again (D-858 ruled that out); the JSON-RPC route that Stories 19.14 and 19.15 built is the route.

**5.7 Node cost (I-10, D-26): who can make an AGC node dearer through the tag, and must they be real usage?** `[READ]` in the inherited bounds, `[DERIVED]` from them.
The tag lives in the Monero coinbase's `tx_extra`, which the network's `max_extra_field_size` bounds (200 bytes on every AGC network: mainnet, testnet and localnet, `consensus_constants.rs`); the aux proof an AGC header carries is at most one hash per level of the tag's tree, and the chain count is one byte, so at most 8 hashes (**about 260 bytes**;
the inherited hard bound is 31 hashes, `MAX_MERKLE_TREE_PROOF_SIZE`, and the depth binding ties the branch length to the chain count). **A miner can choose the count** and pad the tree with hashes of its own, so it can add up to ~260 bytes to every header it mines without any real use of AGC: **that is a lever, small and bounded, and it does not compound** (it does not grow with the number of chains a pool really merge-mines, which is what real use would look like: two chains cost +32 bytes).
It is dwarfed by an inherited allowance this story did not touch, which is the larger D-26 question: a merge-mined header's `pow_data` may carry a Monero coinbase prefix of up to **44,052 bytes** (`MAX_MONERO_COINBASE_PREFIX_SIZE`: Monero's own 1,000-output limit; P2Pool needs it), inside a **65,535-byte** `PowData` ceiling, all miner-chosen, and stored and synced with every header for good.
That is deferred in this spec's frontmatter for the founder: **the tag does not make it worse; it is not answered here.**

## 6. What this does not show

- ⛔ **No proof-of-work is exercised**: difficulty is 1 on Monero (regtest, `--fixed-difficulty 1`) and on both aux chains (`localnet`), so a nonce is never searched. What Story 4.2 shows is that both chains **verify** a shared Monero coinbase; it says nothing about the economics of solving
  two difficulties at once (a Monero block that satisfies AGC's target but not Tari's is still an AGC block; `dual_aux_pool` does not model it).
- ⚠️ **One machine, loopback, one Monero chain, no reorg.** No Monero reorg is exercised, so no aux block is built on an orphaned Monero parent. The two aux chains do not know each other (different wire bytes, no seed peers, on purpose).
- ⚠️ **P2Pool itself was not run.** Its merge-mining RPC (`merge_mining_get_chain_id`, `merge_mining_get_aux_block`, `merge_mining_submit_solution`) was not implemented by `agc_node` (Story 4.6), nor by Tari's node, when this section was written. ⭐ **Since Story 19.14 (2026-12-09, D-858) `agc_node` serves the first two (§7), and since Story 19.15 (2026-12-10) the third; the real P2Pool runs in Story 19.16.** What is shown is the tag P2Pool defines, built by Tari's code and checked by both chains'.
  ⭐ **Story 19.16 (2026-12-11) ran the real P2Pool** (`testnet/results/story-19-16/`): the pinned release binary, unmodified, with the pinned `monerod` and `xmrig`, against one `agc_node`. **The pinned P2Pool refuses every private Monero chain the spec names:** a regtest `monerod` at natural difficulty answers `get_info` with `mainnet`, `testnet` and `stagenet` all false, and P2Pool stops with "monerod is on invalid, but you're mining to a mainnet sidechain" (`p2pool.cpp:1624-1635` at the pin) whatever the address form (mainnet, testnet, stagenet); a private `--testnet` chain from genesis is accepted but hangs P2Pool at start-up (its seed hash is all zero before RandomX, height 1,308,737 on testnet, so `RandomX_Hasher::set_old_seed` waits forever, `pow_hash.cpp:130-131` and `:290-292`). Only a loopback relay that rewrites `get_info`'s network flags (`testnet/scripts/p2pool_real_relay.py --mode netflag`; P2Pool and `monerod` unmodified) gets P2Pool to its merge-mining client; whether a result on that rung counts as "the real thing" is the room's (DW-2076). **On that rung (and only there, until DW-2076 is ruled) each chain accepted its own:** in ten minutes monerod accepted 11 Monero blocks from P2Pool (difficulty 1 to 6,787); P2Pool found 23 aux blocks, 11 from a share that was also a Monero block and 12 from shares that were not, and `agc_node` accepted 22 of them (its tip 22; `aux_diff` 1 to 3) and refused one duplicate submit `-32002` (which class the duplicate fell in is not shown). The run used xmrig at 2 threads, light mode, beside other work; the spec's run (4 threads, the server alone) is the orchestrator's, owed. Not shown: many miners, propagation, P2Pool's p2p network and payouts, a `-32003` stale template, TestNet's difficulty (`testnet/results/story-19-16/README.md`).
- ⚠️ **The block is a Mimblewimble-coinbase block** (Story 2.6d has not cut AGC over to its note model, D-41): when the coinbase changes shape, `dual_aux_pool`'s node-built coinbase keeps working (the node builds it) but the audit of what was paid is not repeated here.
- ⚠️ **Tari's chain rules were not modified and are not a subject**: the unmodified node is the test's counterparty, on its `localnet`, where every GHSA-3qmx-q9pv-f3m4 rule is live from height 0. Tari's mainnet switches them on at
  `MAINNET_C29_BIPARTITE_ACTIVATION_HEIGHT` (350,000), and below it only the legacy coinbase-prefix wire format is legal: a pool serving a Tari network at another height must choose `CoinbasePrefixMode::for_height` from that network's rules
  (`dual_aux_pool` uses localnet's). The tag itself is the canonical form either side of those heights accepts.
- ⚠️ **The AGC ids are provisional** (§2).

## 7. For the stories that run on it

- **4.6 (P2Pool's API):** ⚠️ **first try P2Pool's `--merge-mine tari://…` against `agc_node`** (§5.6): it may need little or nothing. If the JSON-RPC route is needed: `merge_mining_get_chain_id` must return `aux_chain_unique_id(network)` (the genesis hash, for the network the node runs: any other returns `None`) hex-encoded; `merge_mining_get_aux_block` returns the block's `merge_mining_hash` as `aux_hash`; `merge_mining_submit_solution` takes P2Pool's Monero block and merkle proof and builds the pow data the way `construct_monero_data` does. `dual_aux_pool` is a working reference for all three.
  - ⭐ **Built by Story 19.14 (2026-12-09, D-834, D-858; `node/applications/agc_node/src/merge_mining_rpc.rs`) `[CANDIDATE]`:** `agc_node` serves `merge_mining_get_chain_id` (the genesis id, `ticker` `AGC`, `denomination` 10^9) and `merge_mining_get_aux_block` (`aux_blob` = `aux_hash || height u64 BE || parent hash`, 72 bytes; `aux_diff` the template's target as a JSON integer; `aux_hash` the template's merge-mining hash as given, never a hash of the blob; `aux_height`; no `aux_reward` or `aux_fees`) over JSON-RPC on `POST /json_rpc` (P2Pool's path) and `POST /`, on a port of its own: **off unless `merge_mining_rpc_listen_address` is set, loopback unless `merge_mining_rpc_allow_non_loopback = true`, no authentication, no TLS** (a proxy in front if needed). Budget: 8,192-byte body, 20 requests a second with a burst of 40 for the whole port, 4 in flight, nesting depth 8, no batch; 16 templates held for 600 s each; a poll on an unchanged tip is answered from the held template for 30 s; a tip read or a template build that takes longer than 30 s (`TEMPLATE_BUILD_TIMEOUT_SECS`) is answered `-32000`. `merge_mining_submit_solution` answered `-32601` until Story 19.15 (the next item, which also gives that call alone a 600,000-byte body). Errors are JSON-RPC error objects; ⚠️ P2Pool v4.18.1 logs an error OBJECT of these two calls as "an unknown error occurred", so **the node's own log is where the reason is read**.
  - ⭐ **Story 19.15 (2026-12-10) serves the third call, `merge_mining_submit_solution`** `[CANDIDATE]`: it takes P2Pool's v4.18.1 fields (`aux_blob`, `aux_hash`, `blob`, `merkle_proof`, `path`, `seed_hash`; read at the pin, `merge_mining_client_json_rpc.cpp:349-388`), finds the template by `aux_hash` (`-32002` if none is held; a replay of an accepted one says so), refuses one whose parent is no longer the tip (`-32003`), builds the proof of work from P2Pool's Monero block, seed and aux proof with `monero_rx`'s own `construct_monero_data` (no edit of `proof_of_work/`), and applies the held block through the node's one submit path; a refusal is `-32004` naming the error's class and the node's reason, and an accepted block answers `{"status":"accepted"}`. **P2Pool's path and AGC's are the same bit order** (both read bit `depth - d - 1` at level `d`: P2Pool `merkle.cpp:376-392`, AGC `merkle_tree.rs`), so the path is carried as sent. Its own budget: `SUBMIT_IN_FLIGHT` 1 (held until the node's apply really ends), `SUBMIT_RATE` 2 a second (spent only once the fields, the template and the tip pass, so small junk does not starve a real solution; ⚠️ a body over 8,192 B that names the call pays its token before its parse, so a caller of the port that floods such bodies can still spend it and P2Pool's real submit, often over 8,192 B, is then answered `-32001`: the port is loopback by default and the caller is the operator's own pool), a body of at most 600,000 B (the other calls stay at 8,192 B), a blob of at most 262,144 B, a proof of at most 31 hashes. ⚠️ **P2Pool v4.18.1 gives up on a call after 10 s** (`json_rpc_request.cpp:224-237` at the pin: `CURLOPT_TIMEOUT` is ten times the connect timeout, 1 s without a SOCKS5 proxy, 5 s with one, so 10 s or 50 s), while the node's reply waits up to `SUBMIT_TIMEOUT_SECS` (120 s) and the apply goes on past that: a slow apply (a fresh seed's RandomX VM to build) can be ACCEPTED after P2Pool has logged the submit as failed. The node's log line "merge-mined block accepted from P2Pool" is the record. ⚠️ **What is not shown:** a real P2Pool against it (Story 19.16; here a scripted stand-in transcribed from P2Pool's source, with Story 19.11's solver), and Monero's reading of a tag whose size byte is wrong (AGC ignores the byte, Monero reads it: `[UNVERIFIED]`, DW-2019).
  - ⛔ **Who is paid (D-858): the NODE operator names the payee, never P2Pool.** P2Pool v4.18.1 writes the request into a 1,023-byte buffer and drops an `address` over 763 characters (it then sends `""`); AGC's pair address is about 1,188 (1,186 measured by Story 19.16, `testnet/results/story-19-16/long_label.json`). So the node pays the block at height H to the key its operator's key file holds for H (`merge_mining_coinbase_keys`: `HEIGHT PK_HEX TAG_HEX`, written by `agc-wallet coinbase-keys --from H --count N`, at most 8,192 a run; the node takes a file of at most 100,000 keys, refuses a duplicate height or key at load, and refuses a height the file does not cover: it is never paid to a repeated, default or burn key). A key handed out is written to `merge_mining_used_keys.txt` in the data directory before the template is answered, and a key file that pays a used key at another height is refused at start-up. ⚠️ That record protects ONE data directory: a wiped data directory, or a second node given the same key file, has no record and can pay a key twice. The key file is read only at start-up (a relative path is under the node's base path): a new file needs a restart. P2Pool's `address` (the `WALLET` of `--merge-mine HOST:PORT WALLET`) is a **label** of at most 763 characters (letters, digits, `- _ . :`): it has no authority over the payee; `merge_mining_expected_label` makes the node refuse any other label (the node logs the key file's fingerprint at start-up as a label to use: a hash of the file's height range and first row only; an empty value means not set), and an empty label is refused unless `merge_mining_allow_empty_label = true`. **What this means for the people involved:** the node operator (usually the pool operator) controls the payee and consumes one key a block, so the file must be refilled before it runs out (the node warns at 10 % left); a miner whose rewards should arrive at its wallet learns that the operator paid someone else only when none arrive (its wallet's `scan` finds the coinbases of its own root, by `pk` and height); competing templates at one height pay the same key, which links nothing. The coinbase is `(pk, tag)` and nothing else: there is no per-block handshake to supply.
  - ⭐ **Story 19.16 (2026-12-11): the real P2Pool, once** `[CANDIDATE]`. `testnet/scripts/p2pool_real.sh --step 1|2` (pins: `P2POOL_BIN_*` and `XMRIG_*` in `toolchain/pins.env`, fetched by `fetch_p2pool_bin.sh` and `fetch_xmrig.sh`; the record `testnet/results/story-19-16/`). Step 1: P2Pool's Tari mode gets UNIMPLEMENTED from `agc_node` (§5.6). Step 2: P2Pool's JSON-RPC mode against the node's merge-mining port, through a request-logging tap. LS-8: P2Pool does not split an aux chain's reward (§5.5; `reward-split.md`). ⚠️ P2Pool's coinbase pays one output per wallet of its PPLNS window and nothing in its code caps that at 1,000, so a large window can exceed `MAX_MONERO_COINBASE_PREFIX_SIZE` (DW-2075).
- **2.6d (the cutover):** the genesis changes, so the aux-chain id does; re-pin `AGC_AUX_CHAIN_IDS` in the same change (the test says so).
- **7.4 (the genesis release):** the id is final when the genesis is; add "the AGC id differs from Tari mainnet's and a nonce separates them" (already a test) to the release checklist, and do not re-pin after.
- **2.9 (merge-mining negative tests):** the wrong-id and bad-path cases here are the merge-mining half of it; a bad RandomX proof, a replay and a timestamp out of range are not covered.

## 8. Reproduce

Needs what `private-testnet.md` §8 lists, plus `git` and network access to `github.com/tari-project/tari` for the first `fetch_tari.sh` (a shallow fetch of one commit, ~50 MB) and the crates of Tari's own `Cargo.lock`. State, logs and results live in `testnet/run/dual_aux/`
(replaced by the next run); the results the tables above quote are committed under `testnet/results/story-4-2/`. Each records the repo commit, the sha256 of `agc_node`, the Tari node (and the Tari commit and that its tree is clean), `monerod`, the driver and its source, and the script. ⚠️ **Every result was made on an uncommitted working tree**: `repo_head` is the commit it was built on (`af82d1b` for the first four; `d7b2c4c`, Story 4.2's own commit, for `…212252`, made on the second review's uncommitted edits; `c3d3fd3` for `…213514`, made on the third review's), and `repo_uncommitted_files` is the number of lines `git status --porcelain` printed when the run started (modified and untracked entries; a directory counts once, and an untracked results directory is one of them, so the count moves between runs). It is **not** a count of files that differ from `repo_head`. The driver's source and the script's own sha256 are what pin a result to the committed files, and **only `dual_aux-20260928T213514.json` matches them** (`dual_aux_pool_source_sha256` `cd5da212…`, `dual_aux_sh_sha256` `e9add081…`). The five earlier files were made by earlier revisions of the driver and script: `…195031`, `…195525` and `…200058` by the first (`a5b66a2c…`, `d03a3611…`), `…204542` by the one after the first review (`97bdbaad…`, `379217b3…`), neither committed, and `…212252` by the one after the second (`bb2aed75…`, `a390fc27…`, committed in `c3d3fd3`); they record what that revision showed, and the `--agc` and `--tari` subsets have not been re-run on the committed one.
The driver's dependencies are pinned by its committed `Cargo.lock` (Tari's lockfile plus the driver's own crates) and built `--locked`.

**Story 19.16 (the real P2Pool).** `testnet/scripts/p2pool_real.sh --step 1` then `--step 2`, on the server, alone (the ten-node network down, no build or test beside it, `free -g` at least 6 GB): one `agc_node` built with `--features localnet-free-difficulty`, the throwaway keys made under `testnet/run/p2pool_real/wallets/` (never committed), every process on loopback in the tmux session `agc-p2pool` (`tmux attach -r -t agc-p2pool`; stop: `p2pool_real.sh --stop`). Each rung writes `step<N>/attemptN.md`; step 2 writes `step2/run/` and `p2pool_real_report.py` the `README.md`. The tooling's offline self-test: `python3 testnet/scripts/test_story_19_16.py`.
The `command` field records how the script was called, so a `--scenario` subset does not read as a full run.
