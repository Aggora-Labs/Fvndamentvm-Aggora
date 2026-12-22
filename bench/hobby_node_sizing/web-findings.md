# Web findings: what a hobbyist AGC node must store and download at 1.5 B payments/month

Research date: 2026-10-26. Every figure has a URL; "UNVERIFIED" marks what I could not confirm at a primary source.
Context assumed: AGC payment 6,920 B on the wire, proof 6,528 B, one 32-byte nullifier per payment, Poseidon2 note tree depth 40,
120 s blocks, target 1.5e9 payments/month = 579/s.

Baseline arithmetic (mine, from the brief's numbers, not from any source):
- 1.5e9 x 6,920 B = 10.38 TB/month of payment bytes (~124.6 TB/year); 579/s x 6,920 B = 4.0 MB/s = 32 Mbit/s sustained.
- 1.5e9 x 32 B nullifiers = 48 GB/month = 576 GB/year of nullifier set growth (before any index overhead).
- 1.5e9 note commitments/month (if one output per payment; 2 if change) x 32 B = 48-96 GB/month of leaves.
- Proof bytes alone: 1.5e9 x 6,528 B = 9.79 TB/month, i.e. 94.3% of the payment bytes are proof.
- Per 120 s block: 69,480 payments, 481 MB.

---

## 1. Zcash Tachyon (Bowe & Miers)

### Primary source: the paper
- Sean Bowe and Ian Miers, "A Note on Notes: Towards Scalable Anonymous Payments via Evolving Nullifiers and Oblivious
  Synchronization", IACR ePrint 2025/2031, received 2025-11-02, revised 2025-11-03. https://eprint.iacr.org/2025/2031
  (eprint PDF returned 403 to my fetcher; a byte copy is hosted as an EIP-8222 asset:
  https://eips.ethereum.org/assets/eip-8222/evolving-nullifiers/evolving-nullifiers.pdf, which I read in full, 8 pages).
- It is a SHORT NOTE (8 pages). It contains **no benchmarks, no state sizes, no bandwidth figures, no proof sizes**.
- The one number it gives: "assume a transaction consumes two notes, revealing two 32-byte nullifiers. At 100 transactions per
  second, the nullifier set would grow by half a GB each day" (§1.1, p.3-4). (Check: 200 x 32 B x 86,400 = 553 MB/day. Consistent.)
  - Scaled to AGC: 579/s x 32 B x 86,400 = 1.60 GB/day = 48 GB/month of raw nullifiers.
- Construction (§1.3): nullifier changes from `η = PRF(k_note, ρ)` to `η_e = PRF(k_note, ρ || e)`, where `e` is an epoch counter;
  "Without loss of generality, we will assume it is incremented per block, though in practice we expect it to change less
  frequently." `e` is revealed in the spend and validators enforce it is current.
- What validators store: only "a database of that epoch's spent nullifiers" (§1.3, p.5-6). Within an epoch the ordinary
  duplicate check catches a double spend; across epochs the spender must carry an **incremental unspent proof** that every
  previous version of its nullifier was not spent, computed by recursion: proof for epochs up to i-2, plus the epoch-(i-1)
  version, gives a proof up to i-1 (§1.3).
- The oblivious syncing service: untrusted; it only ever sees old nullifier versions, which are unlinkable to the current one;
  "these services only keep ephemeral state per client and users can freely switch between services" (abstract).
- Privacy pitfall the paper names itself: a wallet that updates all its notes' proofs at the same moment links them; "This is not
  a small problem; in fact, it would be fatal to the entire approach" (§1.3). Mitigation: re-randomise the recursive proof
  (accumulation-scheme PCD, BCMS20).
- Batching (§1.4): a syncing service "can compute one proof for a batch of disparate transactions from different clients."
- The catch for a hobbyist (§1.4): SOMEONE must still store the historical per-epoch nullifier sets to build unspent proofs.
  With long epochs "exchanges, wallet providers, and hobbyists running syncing services" might hold them; "to achieve a scale
  approaching that of traditional payment providers, epochs must become much shorter, perhaps even as short as a single block",
  and then "the historical nullifier database grows so large that it can only be stored by a few highly centralized providers",
  "a critical point of failure" whose shutdown "could render the funds of all their dependent users unspendable". They propose
  a separate data-availability layer (possibly PoS) to hold old-epoch nullifier sets.
  => Tachyon moves the nullifier set off the VALIDATOR, not out of existence.
- The paper also dismisses the simpler alternative: expiring notes and nullifiers after a window forces users to "move their
  funds into a new note, once per window, or lose their funds... weekly or even daily" at scale (§1.1).
- And it names the core lower bound: a client "cannot compute the initial non-membership proof without access to the full
  nullifier history" (§1.2, citing Christ & Bonneau, ePrint 2022/1478, "Limits on revocable proof systems").

### Primary source: Bowe's blog
- "Tachyon: Scaling Zcash with Oblivious Synchronization", 2025-04-02. https://seanbowe.com/blog/tachyon-scaling-zcash-oblivious-synchronization/
  - Validators today "remember all of the nullifiers seen before"; under Tachyon "almost everything in a block can be permanently
    pruned by validators and ultimately all users of the system as well."
  - Out-of-band payments: "The on-chain ciphertexts can then be removed from the protocol entirely." Trial decryption of every
    transaction "simply does not scale." Existing out-of-band channels: ZIP-321 payment requests, ZIP-324 URI payments.
  - Consequence stated in the post: the chain can no longer be free storage for seed-phrase recovery or view-key history.
  - Six changes listed: out-of-band payments; PCD-based shielded transaction aggregation; new nullifier derivation (circuit
    change); batch insertion into a PCD-friendly accumulator; removal of in-band secret distribution; wallet PCD state augmenting
    the tx SNARK so validators prune old state.
  - No byte sizes, no window length, no TPS.
- "Tachyaction at a Distance", 2025-05-15. https://seanbowe.com/blog/tachyaction-at-a-distance/
  - "Consensus validators only need to retain the last [N] blocks worth of nullifiers and reject transactions that reveal duplicate
    nullifiers within this range, after which older nullifiers can be pruned permanently by the validator. In exchange users are
    required to prove their notes were spendable up until a recent point in the history of the chain (well within [N] blocks)."
    (N is a symbol in the post; no value given.)
  - Nullifiers and note commitments both become 32-byte "tachygrams", one accumulator for membership and non-membership.
  - A "tachystamp" is PCD (list of tachygrams + anchor-like range + recursive SNARK). "Tachystamps, being PCD, can be combined
    together so that a transaction (or ultimately, an entire block) contains just one recursive SNARK." Block producers replace a
    transaction's tachystamp with a reference to the block aggregate ("strictly authorizing data"). Signatures are NOT aggregated
    (RedPallas per action stays).
  - Tachyon removes diversifiers, viewing keys and payment addresses from the core protocol.
- Bowe's blog index (https://seanbowe.com/blog/) lists only five posts; nothing on Tachyon after 2025-05-15 except
  "Ragu for Orchard: Recursion Al Dente" (2025-04-17), "Zcash and Quantum Computers" (2025-10-16), "Disabling Sprout the Right
  Way" (2026-09-04). The promised posts on oblivious sync mechanics and aggregation sizes were NOT found.

### Status in 2026
- Tachyon roadmap (undated page): Ragu "Still under construction"; payment protocol has two tracks, PIR + post-quantum key
  exchange with a partner team, or dedicated note-delivery infrastructure as fallback; a new shielded pool separate from Orchard;
  mainnet only after community consensus. https://tachyon.z.cash/roadmap/
- QEDIT audit of Ragu, 2026-02-01 to 2026-04-24: 126 Rust files, 23,193 lines; 0 critical, 0 high, 3 medium, 37 low; "No
  soundness-breaking vulnerabilities"; but "no zero-knowledge, compression, or serialization is present in the audited version",
  verifier incomplete; follow-up audit recommended. https://qed-it.com/services/audits/ragu-tachyon/
- Ragu: Halo-style PCD over the Pasta curves, no trusted setup; repo active (last update 2026-10-26).
  https://github.com/tachyon-zcash (repos `ragu`, `tachyon` "zcash_tachyon Rust library").
- CoinDesk research, 2026-06-30 (updated 2026-07-29): a first release candidate reached Zcash testnet 2026-05-22 trialling
  25-second blocks and doubled Orchard throughput (built by Valar Group, NOT Project Tachyon); the full Tachyon architecture
  including oblivious sync ships "in later stages" with no date; Ragu "under heavy development and not yet audited" (sic; the
  QEDIT audit had finished in April). https://www.coindesk.com/research/building-the-zcash-machine-tachyon-and-quantum-readiness
- CryptoBriefing, 2026-09-29: a crate "Udon" (Pasta/Halo 2 arithmetic tuned for recursion) merged into "Zakura Common" on
  2026-09-28; "more than 50,000 shielded transactions per second" target attributed to "the team" with no document.
  https://cryptobriefing.com/zcash-tachyon-udon-zakura-common-integration/ — the 50k TPS figure is UNVERIFIED at a primary source.
- **No published Tachyon number exists for: validator state bytes, window length, tachystamp/aggregate proof size, per-action
  bytes, oblivious-sync bandwidth. All UNVERIFIED / not published as of 2026-10-26.**

### What it implies for an AGC hobby node
- The design that removes the nullifier set from validators replaces it with (a) recursive client-side or service-side proving,
  (b) out-of-band note delivery (no ciphertext on chain), and (c) somebody storing historical nullifier sets. At AGC's 48 GB/month
  of raw nullifiers, a validator keeping only a window (say 1 month) holds ~48 GB, not 576 GB/year growing. The cost moves to the
  syncing/DA tier, and Bowe & Miers themselves warn that at payment-network scale that tier centralises.
- Proof aggregation into "one recursive SNARK per block" is the real bandwidth lever (94% of AGC's bytes are proof), but Tachyon
  gets it from a Halo/PCD stack built for it from scratch (Ragu, not production-ready, no ZK in the audited version).

---

## 2. Zcash wallet witness maintenance (ShardTree, GetSubtreeRoots, ZIP-307 compact blocks)

- ZIP-307 (Light Client Protocol for Payment Detection), status Draft, created 2018-09-17. https://zips.z.cash/zip-0307
  - Compact Sapling output = cmu 32 + epk 32 + first 52 bytes of ciphertext = **116 B**, an "80% reduction" from 580-byte
    ciphertext + 32-byte epk. Compact spend = the 32-byte nullifier only, a "90% improvement" over the 384-byte Spend description.
  - Wallet: downloads compact blocks in order, trial-decrypts each output with its IVK, recomputes the note commitment against cmu,
    appends every cmu to its local tree, updates witnesses for its unspent notes, and checks nullifiers to detect spends.
- Current wire format (zcash/lightwallet-protocol, `walletrpc/compact_formats.proto`, last commit 2026-10-22):
  https://github.com/zcash/lightwallet-protocol/blob/main/walletrpc/compact_formats.proto
  - `CompactSaplingOutput`: "Total size is 116 bytes."
  - `CompactOrchardAction`: nullifier [32] + cmx [32] + ephemeralKey [32] + ciphertext [52] = **148 B per action**.
  - `CompactSaplingSpend`: nf (32 B).
  - CompactTx also now carries transparent vin/vout and an `ironwoodActions` list (a third shielded pool, "Ironwood", appears in
    the protocol: NU 6.3 / ZIP 258 per CoinDesk above).
  - `ChainMetadata` carries per-block tree sizes for Sapling, Orchard and Ironwood.
- `GetSubtreeRoots(GetSubtreeRootsArg{startIndex, shieldedProtocol, maxEntries}) returns (stream SubtreeRoot)` where
  `SubtreeRoot{rootHash (32 B), completingBlockHash, completingBlockHeight}`.
  https://github.com/zcash/lightwallet-protocol/blob/main/walletrpc/service.proto
- Subtree size: librustzcash `SAPLING_SHARD_HEIGHT = sapling::NOTE_COMMITMENT_TREE_DEPTH / 2` and
  `ORCHARD_SHARD_HEIGHT = orchard::NOTE_COMMITMENT_TREE_DEPTH / 2` (depth 32, so shard height **16 = 2^16 leaves**; an
  `IRONWOOD_SHARD_HEIGHT` is defined the same way). https://github.com/zcash/librustzcash/blob/main/zcash_client_backend/src/data_api.rs
- Zebra serves `z_getsubtreesbyindex`: each entry is "the Merkle root of the 2^16-leaf subtree" plus the height of the block that
  completed it; consensus bounds a block to < 2^16 Sapling and < 2^16 Orchard outputs, so one block completes at most one level-16
  subtree. https://zebra.zfnd.org/internal/src/zebra_state/service/finalized_state/disk_format/upgrade/add_subtrees.rs.html ,
  https://doc-internal.zebra.zfnd.org/zebra_rpc/methods/trees/index.html
- ShardTree crate (incrementalmerkletree family), v0.8.0 dated 2026-09-30: the tree is a sequence of fixed-depth shards whose
  roots form the "cap"; to witness a marked leaf the wallet needs only the roots of complete shards between it and the frontier plus
  the path inside its own shard; "leaf and node data not specifically required to maintain these witnesses is not retained".
  https://docs.rs/shardtree/latest/shardtree/
- Sync strategy built on this ("spend before sync"): fetch subtree roots, scan the chain tip first, then build scan ranges per
  shard so a found note becomes spendable before the whole chain is scanned. pepper-sync docs https://docs.rs/pepper-sync ;
  zcash_client_backend sync state machine https://docs.rs/zcash_client_backend/
- What a SERVING node stores: the chain (or a compact-block cache) plus one 32-byte root per 2^16 leaves per pool. For AGC at
  1.5e9-3e9 leaves/month that is 22,900-45,800 subtree roots/month = 0.7-1.5 MB/month of roots. Tiny. (My arithmetic.)
- What a WALLET still downloads to maintain its witness: every leaf of each shard that contains one of its notes (2^16 x 32 B =
  2 MB per shard of raw commitments; ZIP-307 compact format adds epk+ciphertext prefix for detection). Detection, not witnessing,
  is the expensive part: trial-decrypting every output means downloading 116-148 B per output for the whole chain.
  - AGC at 1.5e9 outputs/month x 148 B = **222 GB/month** for a ZIP-307-style wallet that trial-decrypts everything. This is the
    cost Tachyon's out-of-band payments delete.

### Implication for a hobby node
- The serving side of witness maintenance is cheap (subtree roots are ~1 MB/month). The wallet side is dominated by payment
  DETECTION. A depth-40 tree with 2^16-leaf shards has a 24-level cap (2^24 possible shard roots); a wallet needs the cap roots plus
  one ~2 MB shard (2^16 x 32 B) per note; but trial decryption at AGC scale is ~0.2 TB/month per wallet, impossible on mobile.
  (Note: at 1.5-3e9 leaves/month AGC fills 2^40 leaves in ~30-60 years: 1.1e12 / 1.5e9 = 733 months.) Out-of-band delivery (ZIP-321/324, Tachyon) or
  detection keys / PIR are required, not optional.

---
## 3. Bitcoin

### Pruned node minimum
- `MIN_DISK_SPACE_FOR_BLOCK_FILES{550_MiB}` in `src/validation.h` (Bitcoin Core master, read 2026-10-26). The comment derives it:
  288 blocks x 1 MB = 288 MB, +15% undo = 331 MB, +20% orphan rate = 397 MB low-water mark, + one 128 MB block file with 15% undo
  (147 MB) = 545 MB, rounded to 550 MiB. https://github.com/bitcoin/bitcoin/blob/master/src/validation.h
  - The point: a pruned node keeps ~2 days (288 blocks) of blocks plus the UTXO set (chainstate, below). The 550 MiB is block files
    ONLY; the chainstate is extra.
- bitcoin.org full-node page (references Bitcoin Core 31.0, undated): pruning cuts disk "from over 750GB to around 7GB"; minimum
  "7 gigabytes of free disk space", "2 gigabytes of memory", upload "at least 400 kilobits (50 kilobytes) per second";
  high-speed nodes often upload "200 gigabytes upload or more a month", download ~20 GB/month, plus a one-time ~740 GB IBD.
  https://bitcoin.org/en/full-node
- Full chain size 2026-10-26: 778,693,743,493 B (778.7 GB) at height 973,276; 834,799 tx in the last 24 h; 1,468,911,443 tx total.
  Blockchair API https://api.blockchair.com/bitcoin/stats (queried 2026-10-26 19:16 UTC).

### UTXO set and assumeutxo
- UTXO set: 173,190,861 entries at block 892,385 (2025-04-14), ~11 GB on disk; 49.1% under 1,000 sats; 29.6% inscription-related.
  mempool.space research https://research.mempool.space/utxo-set-report/ . No 2026 count found at a primary source (UNVERIFIED for 2026).
- Serialized UTXO snapshot sizes (assumeutxo.com registry, torrent `xl=` byte lengths): height 840,000 = 9,772,098,907 B (9.77 GB);
  height 965,000 = 9,468,312,119 B (9.47 GB); height 976,000 ("xbt") = 9,517,597,408 B. The set SHRANK slightly 840k -> 965k.
  http://assumeutxo.com/
- Mainnet assumeutxo heights compiled into Bitcoin Core master (`src/kernel/chainparams.cpp`, read 2026-10-26): 840,000; 880,000;
  910,000; 935,000; 965,000. `defaultAssumeValid` = block 966,143. https://github.com/bitcoin/bitcoin/blob/master/src/kernel/chainparams.cpp
- Timeline (Bitcoin Optech topic page): #27596 background validation of snapshot chainstate (2023-10); #28553 mainnet params at 840,000
  (2024-08, shipped in v28.0); #30320 load a snapshot only if it is an ancestor of the most-PoW chain (2024-07); #33477 snapshot creation
  via temporary chainstate (2026-04); draft BIP for P2P UTXO-set sharing (2026-05). https://bitcoinops.org/en/topics/assumeutxo/
  - That draft is BIP452 "P2P UTXO Set Sharing" (fjahr), bitcoin/bips PR #2137, implementation bitcoin/bitcoin PR #35054: `NODE_UTXO_SET`
    service bit, ~3.9 MiB chunks under a Merkle root (per search summary of the PR; not read in full: treat chunk size as UNVERIFIED).
    https://github.com/bitcoin/bips/pull/2137 , https://github.com/bitcoin/bitcoin/pull/35054
- Bitcoin Core 32.0 (release notes on master; binaries at test.rc4 dated 2026-10-14, final not yet out on 2026-10-26):
  `getblockchaininfo` gains a `backgroundvalidation` object for assumeutxo; `dumptxoutset` can write to a named pipe.
  https://github.com/bitcoin/bitcoin/blob/master/doc/release-notes/release-notes-32.0.md , https://bitcoincore.org/bin/bitcoin-core-32.0/
- Trust model (Lopp, 2024-11-24): Core only loads a snapshot whose hash matches one hard-coded in the source, so the file's origin does
  not matter; old history is then verified in the background, after which security equals a node that never used assumeutxo. Measured:
  ~10 min load + 84 min to tip vs 659 min full IBD. https://blog.lopp.net/bitcoin-node-sync-with-utxo-snapshots/
  Optech: "revisions of the assumeutxo hash would be checked for correctness by developers during code review."
- assumevalid: skips script checks for ancestors of a hard-coded block (here 966,143); everything else (PoW, UTXO accounting) is checked.

### Relay bandwidth
- BIP-152 Compact Block Relay, Status: Deployed. 6-byte short IDs (SipHash truncated to 48 bits). High-bandwidth mode can relay a block in
  0.5 RTT; the BIP expects blocks relayed "without the extra getblocktxn/blocktxn RTT around 90% of the time". The BIP gives NO percentage
  bandwidth figure; the saving is that a block costs ~6 B per already-relayed transaction instead of the whole transaction again.
  https://github.com/bitcoin/bips/blob/master/bip-0152.mediawiki
- Inventory vector = 4-byte type + 32-byte hash = 36 B per announcement per peer; `inv` max 50,000 entries.
  https://en.bitcoin.it/wiki/Protocol_documentation#Inventory_Vectors
- Erlay (Naumenko, Maxwell, Wuille, Fedorova, Beschastnikh, arXiv 1905.10518, 2019; CCS 2019): "Half of the total bandwidth needed to operate
  a Bitcoin node is currently used to just announce transactions"; Erlay "reduces the bandwidth used to announce transactions by 84%"
  and overall node bandwidth "by 40% assuming current connectivity"; cost: a constant latency overhead of "just 2.6 seconds".
  https://arxiv.org/abs/1905.10518
- BIP-330 (Erlay): Status Draft, assigned 2019-09-25; PinSketch over GF(2^32), capacity-c sketch = 4c bytes; minisketch library.
  https://github.com/bitcoin/bips/blob/master/bip-0330.mediawiki
- Erlay status 2026: NOT in any release. Tracking issue #30249 (open, updated 2026-07-29): minisketch merged (#23114, 2021); peer negotiation
  merged (#23443); reconciliation request/response NOT merged. Full implementation PR #35591 opened 2026-06-23, titled "[DO NOT MERGE]",
  redesigned as a fallback: 4 extra reconciliation-only outbound connections for eclipse resistance rather than replacing flooding.
  RFC #34542 (opened 2026-02-09) asks "whether it's worth continuing to pursue". Measured savings listed in #30249: 40% of
  announcement bandwidth (kcalvinalvin), 31.3% overall (0xB10C), 23.8% overall (hebasto).
  https://github.com/bitcoin/bitcoin/issues/30249 , https://github.com/bitcoin/bitcoin/pull/35591 , https://github.com/bitcoin/bitcoin/issues/34542
- Bitcoin Core 32.0 (rc) adds a global tx-relay backlog: default 14 tx/s (x2.5 for outbound) and a new bandwidth rate-limit of
  "12MB of transactions per 10 minutes"; `-maxconnections` default 125 -> 200 (tx-relaying peers capped at 50% of inbound).
  https://github.com/bitcoin/bitcoin/blob/master/doc/release-notes/release-notes-32.0.md

### Implication for a hobby node
- Bitcoin's hobby node is cheap because the per-node state (UTXO set, ~9.5-11 GB) is bounded by unspent outputs, not by history, and
  pruning keeps 2 days of blocks. AGC's nullifier set is the opposite: it is bounded by HISTORY (every spend ever), so it is the analogue of
  Bitcoin's full spent-TXO set, not the UTXO set.
- Announce-then-fetch already costs Bitcoin ~half its bandwidth at 36 B per tx per peer; at AGC's 579 tx/s and 8-12 peers that is
  ~0.2 MB/s of inv traffic alone (my arithmetic: 579 x 36 x 10 peers), small next to the 4 MB/s of payload but real. Compact blocks are the
  key lever: with BIP-152, a 6,920 B payment is downloaded once (as a tx), and the block costs 6 B per payment, so block relay at AGC scale
  is ~0.4 MB per block instead of 481 MB.

---

## 4. Monero

- Monero docs (systemd guide), sizes "as of 2026-10-05": full node 265 GiB, pruned 105 GiB; recommended free SSD 662.5 GiB+ full,
  262.5 GiB+ pruned; 4 GB+ RAM; "Pruning saves 2/3 of disk space w/o degrading functionality but contributes less to the network."
  https://docs.getmonero.org/running-node/monerod-systemd/
- Monero README (master): "As of June 2026, the full Monero blockchain file is about 280 GB... a pruned blockchain, which is about 95 GB."
  https://github.com/monero-project/monero/blob/master/README.md (the two official pages disagree by ~5-10%; LMDB file size vs data)
- How pruning works (Moneropedia): "removing 7/8 of unnecessary ring signature data"; each pruned node keeps a random 1/8 stripe; full
  transaction history is kept; "There are no privacy or security downsides". https://www.getmonero.org/resources/moneropedia/pruning.html
- Constants (`src/cryptonote_config.h`, master): `CRYPTONOTE_PRUNING_STRIPE_SIZE 4096` blocks, `CRYPTONOTE_PRUNING_LOG_STRIPES 3`
  (2^3 = 8 stripes), `CRYPTONOTE_PRUNING_TIP_BLOCKS 5500` (the most recent 5,500 blocks, ~7.6 days at 120 s, are kept unpruned);
  `DIFFICULTY_TARGET_V2 120` s. https://github.com/monero-project/monero/blob/master/src/cryptonote_config.h
  - What is prunable is the signature/proof data (the "prunable" part of a tx: ring signatures/CLSAGs, Bulletproofs); what is kept is
    key images, outputs, commitments, i.e. everything needed to validate future spends.
- Default P2P limits: `P2P_DEFAULT_LIMIT_RATE_UP 8192` kB/s, `P2P_DEFAULT_LIMIT_RATE_DOWN 32768` kB/s, `P2P_DEFAULT_CONNECTIONS_COUNT 12`
  outbound. (same file)
- Chain stats 2026-10-26: height 3,792,761; 65,025,621 transactions total. https://api.blockchair.com/monero/stats
  (265 GiB / 65.0 M tx ~ 4.4 KB per tx all-in, including pre-RingCT history: my arithmetic.)
- Monthly node bandwidth: no measured figure found at any primary source. UNVERIFIED.

### Implication for a hobby node
- Monero is the closest precedent for AGC's split: a pruned node discards 7/8 of the proof bytes older than ~1 week and keeps the
  spend-relevant state (key images = AGC's nullifiers; outputs = AGC's note commitments). Applied to AGC, where proof is 94% of bytes,
  "keep 1/8 of proofs older than a week, all non-proof bytes" would cut 10.38 TB/month of stored history to ~1.22 TB/month of proof
  stripe (9.79 TB / 8) + 0.59 TB/month of non-proof bytes (392 B x 1.5e9) = ~1.8 TB/month (my arithmetic). Dropping old proofs
  entirely leaves 0.59 TB/month = 7.1 TB/year. Still large for a hobbyist over years, and pruning does nothing for download.

---

## 5. Ethereum

- Partial history expiry (EF blog, 2025-07-08): all execution clients support dropping pre-Merge block bodies and receipts, saving
  "300-500 GB"; a node can "fit comfortably on a 2 TB disk"; otherwise new nodes download "over 1 TB". Headers are still kept from genesis.
  Geth v1.16.0 (`geth prune-history`, `--history.chain postmerge`), Nethermind 1.32.2 (default on new syncs), Besu 25.7.0, Erigon v3.0.12,
  Reth v1.5.0. "work on full, rolling history expiry is ongoing." https://blog.ethereum.org/2025/07/08/partial-history-exp
- Rolling EIP-4444 expiry: no fork date found as of 2026-10-26. ethereumjs tracking issue lists it under an "unknown 2026 hardfork"
  (placeholder). https://github.com/ethereumjs/ethereumjs-monorepo/issues/3931 — status UNVERIFIED beyond that.
- Portal Network: the Trin client README says "THIS PROJECT IS NO LONGER ACTIVELY MAINTAINED" (last push 2025-09-23). The spec repo is
  still updated (last push 2026-10-23). https://github.com/ethereum/trin , https://github.com/ethereum/portal-network-specs
  => Post-expiry history today comes from era1 files, torrents and institutional providers, not a production DHT.
- EIP-7864 (unified binary tree, replaces the hexary MPT; Verkle was the earlier plan): Draft, created 2025-01-20; hash not final
  (BLAKE3 in the reference implementation; Keccak, Poseidon2 named as candidates); 256-key stems; motivation: one hexary MPT branch at
  2^32 entries ~ 3,840 B; binary proofs ~768 B at N = 2^24 vs 2,880 B for arity 16; worst-case MPT block witness ~330 MB because code
  is not chunkified. https://eips.ethereum.org/EIPS/eip-7864
  - EF roadmap: verifiable binary trie work "Paused since Q3 2026 following a team change"; a mainnet binary-trie node was built in Q2;
    Ethrex binary trie "Sync stable on Hoodi as of April 2026". https://reads.ethereum.foundation/roadmap/
- State size: "As of January 2026, the current database size in a Geth node dedicated to state is ~390 GiB"; nodes degrade past ~650 GiB;
  after the 30M -> 60M gas-limit raise daily new state rose "from ~105 MiB to ~326 MiB" (~116 GiB/year); at 200M gas ~387 GiB/year
  extrapolated. EIP-8037 (Last Call, deadline 2026-11-01). https://eips.ethereum.org/EIPS/eip-8037
- Geth docs: a snap-synced node needs ">650 GB"; DB grows ~14 GB/week with default cache; offline pruning returns it to ~650 GB.
  https://geth.ethereum.org/docs/fundamentals/dbpruning (page possibly dated; growth figure may be stale)
- What a home node needs (ethereum.org, page updated 2026-08-17): minimum 2+ cores, 16 GB RAM, "2 TB NVMe SSD" (likely exceeded by 2027),
  25+ Mbit/s; recommended (EIP-7870) 4+ cores, 32 GB, 4 TB NVMe (DRAM-less and QLC discouraged), 50 Mbit/s down / 15+ Mbit/s up.
  Snap sync: Geth 500 GB+, Nethermind 500 GB+, Besu 800 GB+; Reth full ~1.2 TB, Erigon ~2 TB; consensus client ~200 GB more.
  https://ethereum.org/developers/docs/nodes-and-clients/run-a-node/
- PeerDAS (EIP-7594, Final; shipped in Fusaka, mainnet 2025-12-03): a node needs only "1/8 of the total data" of blobs for an
  availability check; could fall to 1/16 or 1/32 with more columns. https://eips.ethereum.org/EIPS/eip-7594 ; Fusaka date:
  https://www.theblock.co/post/377065/ethereum-devs-officially-target-dec-3-for-fusaka-upgrade
  Fulu spec: `NUMBER_OF_COLUMNS` 128 (2x erasure-extended), `SAMPLES_PER_SLOT` 8, `CUSTODY_REQUIREMENT` 4 custody groups.
  https://github.com/ethereum/consensus-specs/blob/master/specs/fulu/das-core.md

### Implication for a hobby node
- Ethereum's 2026 answer is: keep current state (~390 GiB) + recent history, drop old history to external providers, and get the
  "home node" to 2-4 TB NVMe and 25-50 Mbit/s. That is the scale budget a hobbyist will accept. PeerDAS is the relevant precedent for
  DOWNLOAD: a node verifies availability of data it never fully downloads (1/8 today). For AGC, a DA-sampled proof layer could let a
  hobby node avoid downloading the 94% of bytes that are proofs, IF someone else verifies them (which is what aggregation buys).

---
## 6. Mina (succinct blockchain)

- The "22 KB" figure is marketing-level and old. Mina's own technical reference (2021-03-12) measured: proof 7,063 B + protocol state
  822 B + one account 181 B + its Merkle path 741 B = 8,807 B, plus the blockchain-SNARK verification key 2,039 B, ~11 KB total; "Mina's
  cryptography has evolved since we initially crunched the numbers and arrived at 22kB." Block producers keep the full ledger and the
  last k = 290 blocks; a non-consensus node asks a ledger-holder for an account + Merkle path and checks it against the SNARKed root.
  The article says that non-consensus client "is not yet implemented". https://minaprotocol.com/blog/22kb-sized-blockchain-a-technical-reference
- Mina docs still describe "a single 22KB recursive zero knowledge proof"; proof system Kimchi (PLONK variant) + Pickles recursion.
  https://docs.minaprotocol.com/llms-full.txt (glossary, "Kimchi")
- Trade-offs:
  - History: "Mina nodes are succinct by default, so they don't need to maintain historical information"; history lives only in
    archive nodes (PostgreSQL via `mina-archive`). https://docs.minaprotocol.com/node-operators/archive-node
  - Hardware (every node type, incl. archive): 32 GB RAM (seed node 64 GB), 64 GB storage, "1 Mbps Internet Connection"; block producers
    need an 8-core CPU with BMI2/ADX/AVX; SNARK workers 4 cores/8 threads per worker; "Block producers and SNARK workers hold several
    large proving keys." https://docs.minaprotocol.com/node-operators/validator-node/requirements
  - Proving cost is outsourced to a market: block producers must buy SNARK work ("snarketplace") for the scan state before including
    transactions; per-block tx capacity = 2^transaction_capacity_log_2 (mainnet value not confirmed at source: commonly cited 128, UNVERIFIED).
    https://docs.minaprotocol.com/mina-protocol/scan-state
  - Throughput is tiny: Mesa (2026) halves slot time 180 s -> 90 s; zkApp transactions per block temporarily cut 24 -> 12 because
    "High-load stress tests ... revealed RAM spikes that could lead to 'Out of Memory' (OOM) issues". Post dated 2026-02-06.
    https://minaprotocol.com/blog/road-to-mesa-feb-2026 . A "Welcome to Mesa" post says it landed on mainnet (date not confirmed).

### Implication for a hobby node
- A succinct chain proof fixes SYNC (a new node checks ~10 KB instead of the history) but not steady-state download: whoever builds the
  next proof must still receive every transaction. Mina keeps the hobby node cheap only because Mina carries a handful of tx per
  block and pays specialised SNARK workers. At 69,480 payments per AGC block, the "producer" tier is a proving farm (see §7-8).

---

## 7. Proof sizes on BN254, and Barretenberg recursion

### Sizes (BN254: compressed G1 = 32 B, uncompressed G1 = 64 B, G2 = 128 B uncompressed / 64 B compressed)
| System | Elements | Bytes | Source |
|---|---|---|---|
| Groth16 | 2 G1 + 1 G2 | 256 B uncompressed; 128 B compressed (derived: 32+64+32) | Groth 2016 (https://eprint.iacr.org/2016/260); 256 B: https://docs.zkverify.io/architecture/verification_pallets/groth16 |
| PLONK (small proofs) | 7 G1 + 7 F | 672 B (uncompressed G1); 448 B compressed (derived) | SLONK post, Buterin 2019-11-07 https://ethresear.ch/t/slonk-a-simple-universal-snark/6420 |
| PLONK (fast prover) | 9 G1 + 7 F | 800 B; 512 B compressed (derived) | same |
| fflonk | 4 G1 + 15 F (secondary) | 736 B uncompressed / 608 B compressed (derived) | Gabizon & Williamson, ePrint 2021/1167 (verifier: 2 pairings + 5 scalar muls vs 16-18; prover ~3x PLONK) https://eprint.iacr.org/2021/1167 ; element count from secondary review https://hackmd.io/@sin7y/rkSZyZbvY (UNVERIFIED at primary) |
| Halo2-KZG | circuit-dependent | e.g. "~4K bytes" for one BN254 zkVM | https://github.com/cryptape/ckb-bf-zkvm (single example; no general figure) |
| UltraPlonk (bb) | - | REMOVED: deprecated by bb v0.82-0.87 (2025); bb docs now call UltraPlonk "legacy" | https://docs.zkverify.io/architecture/verification_pallets/ultraplonk ; bb docs index |
| UltraHonk non-ZK, Keccak (bb 0.87) | 456 fields | 14,592 B (legacy 440 fields = 14,080 B) | third-party verifier docs (secondary) https://deepwiki.com/indextree/ultrahonk_soroban_contract/2-ultrahonkverifiercontract |
| UltraHonk ZK, Keccak (bb 3.0.x) | - | 7,488 B; bb 5.0.0 "256 bytes shorter" | third-party issue (secondary) https://github.com/abutlabs/jam-privacy-service/issues/15 |
| UltraHonk ZK, Keccak (AGC) | - | 6,528 B (AGC's own measurement, from the brief) | - |
| UltraHonk ZK, Poseidon2 (noir-recursive), as Noir input | 458 fields | `RECURSIVE_ZK_PROOF_LENGTH = 450 + 8`; VK 115 fields | https://github.com/AztecProtocol/aztec-packages/blob/next/barretenberg/noir/bb_proof_verification/src/lib.nr |

- bb's own compressor (for Chonk proofs): "Every element compresses to exactly 32 bytes regardless of type" (BN254 commitment 4 Fr -> 32 B
  via x-coordinate + sign bit). https://barretenberg.aztec.network/api/classbb_1_1_proof_compressor
- Latest Barretenberg/aztec-packages releases: v6.0.0 (2026-10-22), v5.2.1 (2026-10-08), v5.0.1 (2026-07-15).
  https://github.com/AztecProtocol/aztec-packages/releases

### Can Barretenberg recursively verify a Keccak-transcript UltraHonk proof? NO (as of `next`, 2026-10-26)
- bb CLI `--verifier_target` (added 2025-12): `evm` = keccak, ZK; `evm-no-zk`; `noir-recursive` = poseidon2, ZK, "Recursively verifying
  proofs inside Noir circuits. Poseidon2 is efficient as a circuit-native hash"; `noir-recursive-no-zk`; `noir-rollup` = poseidon2 + IPA;
  `starknet` reserved. "Use the same --verifier_target for prove, write_vk, and verify." https://github.com/AztecProtocol/aztec-packages/blob/next/barretenberg/docs/docs/cli_options.md
- The in-circuit verifiers exist only for Poseidon2-transcript flavors: `ultra_recursive_flavor.hpp` has `NativeFlavor = UltraFlavor`
  with `StdlibTranscript`; the recursion opcode's proof types are `HONK, OINK, HN, AVM, ROLLUP_HONK, ROOT_ROLLUP_HONK, HONK_ZK, HN_FINAL,
  CHONK`; `UltraKeccakFlavor` / `UltraKeccakZKFlavor` exist only natively (no `*Keccak*RecursiveFlavor` file in the tree).
  https://github.com/AztecProtocol/aztec-packages/blob/next/barretenberg/cpp/src/barretenberg/flavor/ultra_recursive_flavor.hpp ,
  https://github.com/AztecProtocol/aztec-packages/blob/next/barretenberg/cpp/src/barretenberg/dsl/acir_format/recursion_constraint.hpp ,
  https://github.com/AztecProtocol/aztec-packages/blob/next/barretenberg/cpp/src/barretenberg/flavor/flavor_concepts.hpp
  => To aggregate AGC payments by recursion, the payment proof must be produced with the Poseidon2 transcript (`noir-recursive`), which is
  a DIFFERENT proof (and VK target) from the committed Keccak one. Verifying Keccak in-circuit is possible in principle but very costly:
  one benchmark shows 100 Keccak256 calls = 1,736,940 gates vs 100 Poseidon = 7,357 gates.
  https://github.com/Savio-Sou/noir-benchmarks-keccak256-poseidon (via search result; not re-run)
- Recursive verifier gate counts (pinned constants in `dsl/acir_format/gate_count_constants.hpp`, branch `next`, read 2026-10-26):
  - UltraHonk (non-ZK inner) verified in an Ultra circuit: 680,937 gates; ZK inner (`UltraZKRecursiveFlavor`): 702,688 gates.
  - Same verifications in a Mega circuit (Goblin: EC ops deferred to ECCVM): 10,566 gates + 73 ECC ops (non-ZK), 13,164 gates + 77 ECC ops (ZK).
  - Chonk (client IVC) proof verified in a rollup circuit: 1,439,066 gates. ECCVM recursive verifier: 238,260 gates. Root rollup: 6,350,020.
  https://github.com/AztecProtocol/aztec-packages/blob/next/barretenberg/cpp/src/barretenberg/dsl/acir_format/gate_count_constants.hpp
  - Noir usage: `bb_proof_verification::verify_honk_proof(vk, proof, public_inputs, key_hash)`; final pairing is deferred into a pairing-point
    accumulator, not computed in-circuit. https://github.com/AztecProtocol/aztec-packages/blob/next/barretenberg/docs/docs/how_to_guides/recursive_aggregation.md
- Proving time: bb 0.63.0 on an i7-13700HX laptop: 2^19 = 10.3 s, 2^20 = 20.3 s, 2^21 = 39.5 s, 2^22 = 77.4 s; 2^23 ran out of memory.
  https://github.com/Savio-Sou/noir-benchmarks (old bb version; current bb is likely faster: no 2026 benchmark found, UNVERIFIED).
- My arithmetic for AGC: a 2-to-1 aggregation node verifies two ZK proofs = ~1.41M gates -> a 2^21 circuit -> ~40 s on that laptop. A binary
  tree over N proofs needs N-1 such nodes. At 579 payments/s that is ~579 x 703k = 4.1e8 recursive-verifier gates/s; at ~52k gates/s per laptop
  (2^20 in 20.3 s) that is ~7,900 laptop-equivalents proving continuously (even a 5x faster bb leaves ~1,600). The Goblin/Mega route
  (~13k gates + 77 ECC ops per proof) is ~50x cheaper per proof in the main circuit but pushes work into ECCVM/Translator proofs.

---

## 8. Aggregating proofs WITHOUT the provers' witnesses

- SnarkPack (Gailly, Maller, Nitulescu; ePrint 2021/529, FC 2022): aggregates Groth16 proofs; "can aggregate 8192 proofs in 8.7s and verify
  them in 163ms" (abstract; blog says 33 ms incl. deserialisation); "logarithmic size proofs and a verifier that runs in logarithmic time";
  "does not require any extra trusted setup" (reuses Groth16 powers-of-tau). https://eprint.iacr.org/2021/529
  Protocol Labs blog: aggregated proofs "smaller than 40 KiB" for 8192 proofs vs 1.1 MiB individually ("38x smaller"); 64-thread Threadripper.
  https://research.protocol.ai/blog/2021/snarkpack-how-to-aggregate-snarks-efficiently/
  - Inputs are the proofs + public inputs only (it combines the proofs' group elements under random linear combinations: an untrusted
    aggregator can run it). Break-even vs batch verification at "slightly more than 100 proofs" (LambdaClass, 2023-01-27).
    https://blog.lambdaclass.com/proof-aggregation-schemes/ . The verifier still touches every proof's public inputs (O(n) field work).
- aPlonK (Ambrona, Beunardeau, Schmitt, Toledo, Nomadic Labs; ePrint 2022/1352): "aggregated proof size and the verification complexity of
  aPlonK are logarithmic" in the number of statements; but statements are "proven in a batch": all polynomials are opened at one shared
  Fiat-Shamir challenge, so "the proofs of each statement run coordinately" (LambdaClass) => it is BATCH PROVING by a party holding all
  witnesses, NOT aggregation of independent users' proofs. https://eprint.iacr.org/2022/1352
- SnarkMux (ePrint 2023/1946, received 2023-12-22; formerly "SnarkFold"): 256 proofs -> "0.7 KB Groth16 aggregate" (18 ms verify) and
  "0.5 KB Plonk one" (2 ms verify). Whether witnesses are needed is not stated in the abstract (aggregates verification instances; my reading:
  no witnesses; UNVERIFIED). https://eprint.iacr.org/2023/1946
- Mira (Beal & Fisch, ePrint 2024/2025): folding scheme that "directly supports pairing-based arguments" (Groth16, KZG); constant-size proof;
  "5.8x faster prover time and 9.7x lower memory usage than the state-of-the-art proof aggregation system". https://eprint.iacr.org/2024/2025
- Atomic accumulation (Halo, Bowe-Grigg-Hopwood ePrint 2019/1021; formalised by Bünz-Chiesa-Mishra-Spooner, "Proof-Carrying Data from
  Accumulation Schemes", ePrint 2020/499, TCC 2020): the accumulator is succinct; accumulating a proof needs only that proof (the expensive
  opening check is deferred), so PCD works "even if the argument itself does not have a sublinear-time verifier". https://eprint.iacr.org/2020/499
- Split accumulation (Bünz-Chiesa-Lin-Mishra-Spooner, "Proof-Carrying Data without Succinct Arguments", ePrint 2020/1618, CRYPTO 2021):
  "a weak form of accumulation"; the accumulator has a short instance part and a long witness part, verifiable "via a (small) constant number of
  group and field operations". https://eprint.iacr.org/2020/1618
- Folding: Nova (Kothapalli, Setty, Tzialla, ePrint 2021/370) "reduces the task of checking two instances in some relation to the task of
  checking a single instance"; recursion overhead "dominated by two group scalar multiplications". https://eprint.iacr.org/2021/370 .
  ProtoGalaxy (Eagen & Gabizon, ePrint 2023/1106) folds many instances at once; marginal verifier work per instance constant.
  https://eprint.iacr.org/2023/1106 . HyperNova (Kothapalli & Setty, ePrint 2023/573).
  - Folding operates on instance-WITNESS pairs: to fold users' payment statements you need their witnesses (keys, notes): privacy loss, so
    no. What an untrusted aggregator CAN fold is the VERIFIER computation of each user's proof (its witness is the proof itself). That is
    exactly what Aztec does: clients fold privately (Chonk/HyperNova), and the rollup recursively verifies each client's final proof
    (1,439,066 gates each, §7).
- Pairing deferral: every KZG-based verifier ends in a pairing check; these can be batched by random linear combination by anyone holding the
  proofs (this is bb's "pairing point object"/accumulator). It removes ~1 pairing per proof from verification time, not bytes.

### Answer: can an untrusted aggregator compress N independent UltraHonk/PLONK proofs into one small proof?
- Yes, by recursive verification (needs only the proofs and public inputs), at ~0.7M gates per UltraHonk-ZK proof in an Ultra circuit
  (Poseidon2 transcript only), i.e. ~2^21 circuit per 2-to-1 step and thousands of laptop-equivalents at 579/s (§7). Groth16 has cheaper
  dedicated aggregators (SnarkPack, SnarkMux, Mira). PLONK-specific aPlonK is not applicable (coordinated batch proving).
- Bytes: the aggregate is one proof per block (~0.5-15 KB), so 69,480 x 6,528 B = 453 MB of proofs per block becomes a few KB, a ~17.7x cut in
  total payment bytes (6,920 -> 392 B per payment + one proof per block). The users' individual proofs still have to travel to the
  aggregator once (that is the hobby node's choice: be an aggregator, or trust/verify only the aggregate).

---

## 9. Approximate-membership filters and "presence proofs"

### Bits per entry (b = log2(1/ε); computed from each paper's formula)
| Filter | Formula | ε = 2^-10 | ε = 2^-20 | ε = 2^-32 | Source |
|---|---|---|---|---|---|
| Lower bound | b | 10 | 20 | 32 | Fan et al. 2014 |
| Bloom (optimal k) | 1.44 b | 14.4 | 28.9 | 46.2 | Fan et al. 2014 ("an optimal Bloom filter uses 1.44 log2(1/ε) bits per item, for a 44% overhead") |
| Cuckoo (b=4 slots, α=95.5%) | (b+3)/α | 13.6 | 24.1 | 36.6 | Fan et al. 2014 |
| Cuckoo + semi-sort | (b+2)/α | 12.6 | 23.0 | 35.6 | Fan et al. 2014 |
| Xor | ~1.23 b | 12.3 | 24.6 | 39.4 | "within 23% of the theoretical lower bound" |
| Binary fuse (3-wise) | ~1.13 b | 11.3 | 22.6 | 36.2 | "within 13% of the storage lower bound" |
| Binary fuse (4-wise) | ~1.08 b | 10.8 | 21.6 | 34.6 | "within 8% of the lower bound" |
| Golomb-coded set (BIP-158) | ≥ P+1, P≈b | ≥ 11 | ≥ 21 | ≥ 33 | BIP-158: minimum size N*(P+1) bits; P=19, M=784,931 (ε = 1/M ≈ 2^-19.6) |
- Fan, Andersen, Kaminsky, Mitzenmacher, "Cuckoo Filter: Practically Better Than Bloom", CoNEXT 2014. https://www.cs.cmu.edu/~dga/papers/cuckoo-conext2014.pdf
- Graf & Lemire, "Xor Filters: Faster and Smaller Than Bloom and Cuckoo Filters", JEA 2020. https://arxiv.org/abs/1912.08258
- Graf & Lemire, "Binary Fuse Filters: Fast and Smaller Than Xor Filters", 2022. https://arxiv.org/abs/2201.01174
- BIP-158 (Status: Deployed): basic filter contains spent output scripts and new output scripts per block (for light-client matching, NOT a
  consensus spent-set). https://github.com/bitcoin/bips/blob/master/bip-0158.mediawiki
- Caveats that matter: xor/binary-fuse/GCS are STATIC (built once over a fixed set), so a growing spent-set needs per-epoch filters (query
  cost and false positives add up over epochs) or a dynamic filter (cuckoo, Bloom). False positives are adversarially reachable: a payer can
  grind note randomness until its nullifier hits the filter (~2^b tries), so a filter "maybe" can never be resolved by the ABSENCE of a proof.

### AGC scale (my arithmetic: 18e9 nullifiers/year)
- Raw 32-byte set: 576 GB/year. Binary-fuse 4-wise: 2^-10 -> 24 GB/yr; 2^-20 -> 49 GB/yr; 2^-32 -> 78 GB/yr (7-24x smaller). Cuckoo at 2^-20:
  54 GB/yr. Truncating to 8-byte fingerprints in a sorted table: 144 GB/yr with per-query collision rate n/2^64 ≈ 2^-30 after a year.

### Blockchain precedents
- No production chain found that stores its CONSENSUS spent-set as an approximate filter or truncated fingerprints (searched; none found:
  UNVERIFIED negative). Zcash/Monero/Bitcoin store full 32-byte nullifiers / key images / outpoints.
- Utreexo (Dryja, ePrint 2019/611): nodes keep only accumulator roots ("just a few kilobytes", BIP-181) and transactions carry inclusion
  proofs from "bridge nodes"; "the proofs only add approximately 25% to the amount otherwise downloaded" (2019 simulation). BIPs 181/182/183
  are Draft (BIP-181 created 2025-06-18); utreexod is for "development purposes or for negligible amounts".
  https://eprint.iacr.org/2019/611 , https://github.com/utreexo/biptreexo/blob/main/bip-0181.md , https://github.com/utreexo/utreexod/releases/
  Utreexo proves PRESENCE (the UTXO IS in the set): the right shape for UTXOs, the wrong shape for nullifiers, where a spender must show
  ABSENCE.
- Non-membership against a committed sorted set: Aztec's nullifier tree is an indexed Merkle tree (leaf = value + next-value pointer); absence
  is proven by the "low leaf" whose range brackets the key. https://docs.aztec.network/protocol-specs/state/tree-implementations ,
  https://docs.aztec.network/aztec/concepts/storage/trees/indexed_merkle_tree . A path in a depth-40 tree is 40 x 32 = 1,280 B (my arithmetic).
- Fraud proofs (Al-Bassam, Sonnino, Buterin, arXiv 1809.09044, FC 2019): light clients "receive fraud proofs generated by fully validating
  nodes" and reject invalid blocks, replacing the honest-majority assumption with "a minimum number of honest nodes that rebroadcast data".
  https://arxiv.org/abs/1809.09044 . A double-spend fraud proof = a membership proof of the nullifier in the committed set as of an earlier
  block.
- Bitcoin Cash double-spend proofs (dsproof) exist for zero-conf mempool conflicts (not a spent-set design). https://github.com/gcash/bchd/pull/732

### Implication for a hobby node
- A filter node is sound only paired with a COMMITTED nullifier structure: the filter answers "definitely unspent" locally (no false
  negatives), and a "maybe" is resolved by a 1.3 KB proof from any peer: a membership proof (reject) or a low-leaf non-membership proof
  (accept). That needs every block to commit the nullifier-tree root, and someone to hold the full tree to serve proofs. It cuts the hobby
  node's nullifier storage 7-24x (576 GB/yr -> 24-78 GB/yr) but not its download.

---

## 10. Hobbyist economics, October 2026

### Storage prices (US, Amazon listings via diskprices.com, scraped 2026-10-26 18:53 UTC; my statistics over the listed rows)
- New 3.5" internal HDD (131 listings): min $22.50/TB (6 TB old enterprise stock), 25th percentile $44.78/TB, median $51.87/TB; 16-24 TB NAS
  drives $39-44/TB (Seagate IronWolf Pro 16 TB $630). Used 3.5" HDD median $33.42/TB. https://diskprices.com/?locale=us
- New M.2 NVMe (315 listings): min $123/TB (2 TB QLC/Gen3), 25th percentile $176/TB, median $226/TB; 4-8 TB NVMe median $191/TB.
  https://diskprices.com/?locale=us
- Secondary trackers agree: NVMe floor $137.50/TB (datacenterdisk, 2026-10-26), retail sample $133-250/TB (cheapestssd, 2026-10-16);
  HDD $30-51/TB, "up 11.2% over the past 3 months" (maxmybuild). https://datacenterdisk.com/price-forecast/ssd ,
  https://cheapestssd.com/1tb-nvme-ssd/ , https://www.maxmybuild.com/storage/prices (secondary)

### The 2025-2026 memory surge (TrendForce, primary press releases)
- 2026-02-02: 1Q26 conventional DRAM contract +90-95% QoQ (raised from 55-60%); "PC DRAM prices in 1Q26 are projected to increase by over
  100% QoQ"; NAND contract +55-60% QoQ (raised from 33-38%); enterprise SSD +53-58%. https://www.trendforce.com/presscenter/news/20260202-12911.html
- 2026-07-03: 3Q26 conventional DRAM +13-18% QoQ, NAND +10-15% QoQ. https://www.trendforce.com/presscenter/news/20260703-13134.html
- 2026-09-30: 4Q26 conventional DRAM +10-15% QoQ, NAND +15-20% QoQ, enterprise SSD the only category accelerating; client SSD increases
  restrained by PC buyers' inventory. https://www.trendforce.com/presscenter/news/20260930-13258.html
  => Consumer NVMe at ~$125-225/TB in Oct 2026 is roughly 2-4x the 2023 trough (~$50/TB for 1 TB; secondary, UNVERIFIED at primary).
  RAM is the scarcer resource for an in-memory filter or index.

### Residential data caps
- Comcast/Xfinity: "The 1.2 TB data limit only applies to older (legacy) internet plans"; "New Xfinity Internet plans include unlimited data";
  legacy overage $10 per 50 GB up to $100/month after one courtesy month; never applied in CT, DE, MD, ME, MA, NH, NJ, NY, PA, VT, VA, DC, WV and
  parts of NC/OH. https://www.xfinity.com/support/articles/data-usage-plan (no date on page)
- Cox: "All Cox Internet plans include 1.25 TB (1280 GB) per month"; $10 per 50 GB, max $100/month; Unlimited add-on $50/month standalone
  ($30 in bundles) per an October 2026 Phoenix/Tucson pricing guide. https://www.cox.com/aboutus/policies/speeds-and-data-plans.html ,
  https://www.cox.com/static/rc-new/520-3358-RC-PHX-TUC.pdf (via search result; Cox pages did not render for my fetcher). Reports that Spectrum
  took over Cox and new plans from 2026-09-16 are unlimited are secondary and UNVERIFIED.
- AT&T (support article updated 2026-08-26): unlimited for "Internet 100 or higher", Internet Air, and Fiber; 1.5 TB for AT&T Internet tiers
  768 kbps-75 Mbps; 150 GB for DSL; $10 per 50 GB, capped $100 (Internet) / $200 (DSL); unlimited add-on $30/month.
  https://www.att.com/support/article/u-verse-high-speed-internet/KM1010099/
- Mediacom: caps reported at 400 GB-6,000 GB by tier (Sept 2026 comparison sites), $10 per 50 GB (2021 report). Secondary; Mediacom's page
  returned 503. UNVERIFIED. https://www.compareinternethub.com/?p=37152
- India: JioFiber and Airtel Xstream Fiber "unlimited" plans carry a 3,300 GB (Jio) / 3,333 GB (Airtel) monthly FUP; Jio/Airtel AirFiber
  (fixed wireless) 1 TB FUP. https://www.techradar.com/news/reliance-jiofiber-airtel-xstream-plans-data-packages-and-the-fine-print (undated),
  https://www.smartprix.com/bytes/jio-airfiber-vs-airtel-xstream-airfiber-best-plans-prices-comparison-2026/ (secondary)
- EU/UK: fixed broadband is generally sold without volume caps (BT forum: all packages unlimited since 2020; German court ruled against
  Telekom's 2013 throttling plan). No current regulator survey found: UNVERIFIED. BT 4G Home Broadband treats >1 TB/month as non-personal use.
  https://community.bt.com/t5/Bills-Packages/Is-all-BT-broadband-unlimited/td-p/2258130 , https://www.bt.com/terms/post-10th-april-2024-mobile-service

### Residential speeds (Ookla Speedtest Global Index, "Updated September 2026", MEDIAN fixed broadband)
- Global median fixed: 134.75 Mbps down / 67.99 Mbps up, 8 ms. US 314.35 Mbps (7th); UK 192.62; Germany 103.26; India 63.96.
  (The page's MEAN view shows global fixed 259.98/165.40.) https://www.speedtest.net/global-index (scraped 2026-10-26)
- US fixed upload median ~73 Mbps (secondary, allconnect, Sept 2026). https://www.allconnect.com/blog/us-internet-speeds-globally
- AT&T advertised: Fiber 5-5,000 Mbps symmetric; Internet Air 90-300 down / 8-30 up (support page updated 2026-08-25).
  https://www.att.com/support/article/u-verse-high-speed-internet/KM1010095/

### Implication for a hobby node (my arithmetic)
- Raw AGC at 1.5e9 payments/month = 10.38 TB/month down: 8.6x Xfinity-legacy, 8.3x Cox, 6.9x AT&T-1.5 TB, 3.1x India's 3.3 TB FUP. Even on
  "unlimited" plans, relaying it to one peer doubles it; 32 Mbit/s sustained down is fine for a 135-314 Mbit/s median link, but upload to
  8 peers (256 Mbit/s) is not.
- Storing it: 124.6 TB/year = ~$5,600-6,500/year on new HDD at $45-52/TB (or 6-8 x 20 TB drives a year); ~$15,000-28,000/year on NVMe.
- Pruned to non-proof bytes (392 B/payment): 7.1 TB/year = ~$320-370/year on HDD; nullifier set 576 GB/year must sit on fast random-access
  storage: ~$70-130 per year of growth on NVMe, cumulative.

---

## Synthesis: what each technique cuts for an AGC hobby node at 579 payments/s (my arithmetic on the sources above)

| Technique | Store (per month) | Download (per month) | Status / who pays |
|---|---|---|---|
| Baseline (full node, every payment 6,920 B) | 10.38 TB, growing | 10.38 TB (+ relay) | - |
| Monero-style pruning (keep 1/8 of proofs > 1 week old) | ~1.8 TB | 10.38 TB | Deployed in Monero |
| Drop proofs after verification (store 392 B/payment) | 0.59 TB | 10.38 TB | Equivalent to assumevalid-style trust for old history |
| Nullifier set as binary-fuse filter (2^-20) + committed tree for proofs | nullifiers 48 GB -> ~4 GB | +1.3 KB per "maybe" | Needs nullifier-root commitment; no precedent found |
| Compact blocks (BIP-152 style) | - | removes the block-time re-download (481 MB/block -> ~0.4 MB) | Deployed in Bitcoin |
| Erlay-style reconciliation | - | announcement overhead -40..84% (inv is 36 B/tx/peer) | Not shipped in Bitcoin Core as of 2026-10 |
| Block-level proof aggregation (one proof per block) | 0.59 TB (no per-tx proofs) | ~0.59 TB (hobby node fetches only the aggregate) | Needs Poseidon2-transcript proofs + an aggregator farm (~0.7M gates/proof) |
| Out-of-band note delivery (Tachyon) | removes on-chain ciphertext | wallets stop trial-decrypting (~148 B/output/wallet) | Tachyon design; not deployed |
| Evolving nullifiers / windowed nullifier set (Tachyon) | nullifiers: one window, not all history | - | Moves history to sync/DA services; unspent-proof PCD (Ragu) not production-ready |
| Succinct chain proof (Mina) / assumeutxo-style snapshot | sync cost only | one-time IBD avoided | Mina deployed (low TPS); assumeutxo deployed in Bitcoin Core |
