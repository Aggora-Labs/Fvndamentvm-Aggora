// Story 4.2: a stand-in for a merge-mining pool that puts Tari AND AGC into ONE Monero coinbase, the way P2Pool's
// merge-mining tag does (SChernykh/p2pool docs/MERGE_MINING.MD), and then hands each chain its own block.
//
// It is throwaway test tooling, NOT part of AGC and not a pool anyone should run. It exists to show, against real
// processes (a regtest monerod, an UNMODIFIED Tari v6.0.0 node and an `agc_node`), that:
//   - one Monero block whose coinbase carries both chains' hashes is accepted by both chains;
//   - a block carrying AGC's hash alone is accepted by AGC;
//   - a block tagged for another chain, or whose merkle path does not tie to the coinbase, is rejected by AGC.
//
// **It does not implement the tag.** Every piece of the tag comes from Tari's `tari_core::proof_of_work::monero_rx`
// (the merge-mining tx_extra tag, `MerkleTreeParameters`, the aux merkle tree, `MoneroPowData`), the code both nodes verify
// with. The one thing written here is the slot rule that decides where in the tree a chain's hash goes,
// `SHA256(unique_id | nonce | "m") % N` (the P2Pool spec's `get_aux_slot`), because tari_core keeps it private; the nodes
// recompute it and refuse any block it disagrees with, so a wrong copy here shows up as a rejection, not as a silent pass.
//
// It is built against TARI'S crates (see Cargo.toml.in and testnet/scripts/build_dual_aux_pool.sh): the AGC fork's gRPC
// block header dropped two fields of Tari's, so only Tari's own messages round-trip a Tari block byte for byte. AGC's
// header is a subset, so Tari's message round-trips AGC's too.
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
    time::Duration,
};

use anyhow::{anyhow, bail, ensure, Context, Result};
use borsh::BorshSerialize;
use clap::Parser;
use minotari_node_grpc_client::grpc::{self, base_node_client::BaseNodeClient};
use monero::{
    blockdata::transaction::{ExtraField, SubField},
    VarInt,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tari_common::configuration::Network;
use tari_common_types::{
    tari_address::TariAddress,
    types::{CompressedPublicKey, FixedHash, PrivateKey},
};
use tari_core::{
    consensus::BaseNodeConsensusManager,
    proof_of_work::monero_rx::{
        construct_monero_data,
        create_blockhashing_blob_from_block,
        deserialize_monero_block_from_hex,
        insert_aux_chain_mr_and_info_into_block,
        serialize_monero_block_to_hex,
        tree_hash,
        CoinbasePrefixMode,
        FixedByteArray,
        MerkleTreeParameters,
        MoneroPowData,
    },
    AuxChainHashes,
};
use tari_utilities::{hex::Hex, ByteArray};
use tonic::transport::Channel;

#[derive(Parser)]
#[command(about = "Story 4.2: mine Tari and AGC in one Monero coinbase (test tooling, not a pool)")]
struct Args {
    /// print the genesis block hash of every Tari network in this build (Tari's `unique_id`s: docs/operations/merge-mining-beside-tari.md) and exit
    #[arg(long)]
    print_tari_genesis_ids: bool,
    /// monerod's RPC, e.g. http://127.0.0.1:28501 (a regtest chain at difficulty 1)
    #[arg(long, default_value = "")]
    monerod: String,
    /// the Monero address monerod pays the (worthless, regtest) coinbase to
    #[arg(long, default_value = "")]
    xmr_addr: String,
    /// the Tari node's gRPC, e.g. http://127.0.0.1:28511; omit to run without Tari
    #[arg(long)]
    tari_grpc: Option<String>,
    /// the AGC node's gRPC; omit to run without AGC
    #[arg(long)]
    agc_grpc: Option<String>,
    /// an AGC localnet address the AGC node pays its coinbase to (AGC's address text is not Tari's, so this driver only
    /// passes it on; testnet/scripts/lib.sh has twelve). Required with --agc-grpc.
    #[arg(long)]
    agc_address: Option<String>,
    /// where the machine-readable result goes
    #[arg(long, default_value = "dual_aux_pool.json")]
    out: PathBuf,
    /// scenarios to run, in order (default: every one the given chains allow):
    /// tari-only dual agc-only wrong-id bad-path cross-chain agc-again
    #[arg(long = "scenario")]
    scenarios: Vec<String>,
    /// bytes monerod reserves in the coinbase for the tag (a tag is 35-36 bytes for one or two chains; the driver refuses one that does not fit)
    #[arg(long, default_value_t = 64)]
    reserve_size: u64,
}

/// One aux chain: a node's gRPC, and the `unique_id` it goes by in the tag (its genesis block's hash: docs/operations/merge-mining-beside-tari.md).
struct Chain {
    name: &'static str,
    client: BaseNodeClient<Channel>,
    unique_id: FixedHash,
    /// where the node pays the coinbase, in the text form THAT node parses (each network has its own address format and byte)
    address: String,
}

/// One aux block waiting for a Monero coinbase to carry its hash.
struct Work {
    block: grpc::Block,
    /// `BlockHeader::merge_mining_hash`: what the tag commits to for this chain.
    mm_hash: monero::Hash,
    height: u64,
}

/// The tag: how many chains, the nonce, and the hashes in slot order.
#[derive(Clone)]
struct Layout {
    n: u8,
    nonce: u32,
    ordered: Vec<monero::Hash>,
    root: monero::Hash,
}

/// A Monero block with a tag in its coinbase, plus what monerod said about the template it came from.
struct Assembled {
    block: monero::Block,
    seed: FixedByteArray,
    height: u64,
    /// what the tag added to the coinbase's tx_extra: tag byte, length, varint of the parameters, the 32-byte root
    tag_bytes: usize,
}

enum Submit {
    Accepted { hash: String, height: u64 },
    Rejected { message: String },
}

struct Ctx {
    http: reqwest::Client,
    monerod: String,
    xmr_addr: String,
    reserve: u64,
    consensus: BaseNodeConsensusManager,
    chains: Vec<Chain>,
    results: Vec<Value>,
    failures: usize,
    /// blocks each party accepted (`tari`, `agc`, `monero`): every one is a height, which dual_aux.sh cross-checks over HTTP
    accepted: BTreeMap<String, u64>,
}

// ---- the slot rule (P2Pool's get_aux_slot) and the tag layout ------------------------------------------------

/// `SHA256(unique_id | nonce (4 bytes LE) | "m") % n`, the chain's leaf in the aux tree. The low 32 bits of the digest read
/// as little-endian, as `tari_core`'s `check_aux_chains` does; the nodes recompute it and refuse a block that disagrees.
fn slot(unique_id: &FixedHash, nonce: u32, n: u8) -> u32 {
    if n <= 1 {
        return 0;
    }
    let digest = Sha256::new()
        .chain_update(unique_id.as_slice())
        .chain_update(nonce.to_le_bytes())
        .chain_update([109u8])
        .finalize();
    let low = u32::from_le_bytes([digest[0], digest[1], digest[2], digest[3]]);
    low % u32::from(n)
}

/// P2Pool's `find_aux_nonce`: the smallest nonce that gives every chain its own slot; `also` adds a further requirement.
fn find_nonce(ids: &[&FixedHash], also: impl Fn(u32) -> bool) -> Result<u32> {
    let n = u8::try_from(ids.len())?;
    for nonce in 0..=100_000u32 {
        let slots: BTreeSet<u32> = ids.iter().map(|id| slot(id, nonce, n)).collect();
        if slots.len() == ids.len() && also(nonce) {
            return Ok(nonce);
        }
    }
    bail!("no aux nonce gives {} chains distinct slots in 100,000 tries", ids.len())
}

/// The tag for `chains` (a claimed `unique_id` and a hash each): the nonce, the hashes in slot order and their root.
fn layout(chains: &[(&FixedHash, monero::Hash)], also: impl Fn(u32) -> bool) -> Result<Layout> {
    let n = u8::try_from(chains.len())?;
    let ids: Vec<&FixedHash> = chains.iter().map(|(id, _)| *id).collect();
    let nonce = if n == 1 { 0 } else { find_nonce(&ids, also)? };
    let mut ordered = vec![monero::Hash::null(); usize::from(n)];
    for (id, hash) in chains {
        ordered[slot(id, nonce, n) as usize] = *hash;
    }
    Ok(with_root(n, nonce, ordered)?)
}

fn with_root(n: u8, nonce: u32, ordered: Vec<monero::Hash>) -> Result<Layout> {
    // One chain: the tag's root is the chain's hash itself (a zero-depth tree), exactly as Tari's proxy writes it.
    let root = if ordered.len() == 1 { ordered[0] } else { tree_hash(&ordered).map_err(|e| anyhow!("{e:?}"))? };
    Ok(Layout { n, nonce, ordered, root })
}

fn mm(hash: &FixedHash) -> monero::Hash {
    monero::Hash::from_slice(hash.as_slice())
}

fn sha(label: &str) -> FixedHash {
    FixedHash::from(<[u8; 32]>::from(Sha256::digest(label.as_bytes())))
}

// ---- monerod ----------------------------------------------------------------------------------------------------

impl Ctx {
    async fn monero(&self, method: &str, params: Value) -> Result<Value> {
        let body = json!({"jsonrpc": "2.0", "id": "0", "method": method, "params": params});
        let resp: Value = self
            .http
            .post(format!("{}/json_rpc", self.monerod))
            .json(&body)
            .send()
            .await
            .with_context(|| format!("monerod {method}"))?
            .json()
            .await?;
        if !resp["error"].is_null() {
            bail!("monerod {method}: {}", resp["error"]);
        }
        Ok(resp["result"].clone())
    }

    /// A fresh Monero template with `layout`'s tag in its coinbase. The reserved nonce space shrinks by exactly the tag's
    /// size so the block weighs what monerod computed its reward for (what Tari's proxy does).
    async fn assemble(&self, lay: &Layout) -> Result<Assembled> {
        let t = self
            .monero(
                "get_block_template",
                json!({"wallet_address": self.xmr_addr, "reserve_size": self.reserve}),
            )
            .await?;
        let blob = t["blocktemplate_blob"].as_str().ok_or_else(|| anyhow!("no blocktemplate_blob"))?;
        let seed = FixedByteArray::from_hex(t["seed_hash"].as_str().ok_or_else(|| anyhow!("no seed_hash"))?)
            .map_err(|e| anyhow!("seed hash: {e:?}"))?;
        let height = t["height"].as_u64().ok_or_else(|| anyhow!("no height"))?;
        let mut block = deserialize_monero_block_from_hex(blob).map_err(|e| anyhow!("{e:?}"))?;
        // The raw bytes of tx_extra, not their serialised form: that one carries a length prefix that itself grows when the
        // field crosses 127 bytes, which would make the tag look a byte larger than it is and shrink the block by one.
        let before = block.miner_tx.prefix.extra.0.len();
        insert_aux_chain_mr_and_info_into_block(&mut block, lay.root.as_bytes(), lay.n, lay.nonce)
            .map_err(|e| anyhow!("{e:?}"))?;
        let inserted = block.miner_tx.prefix.extra.0.len() - before;
        ensure!(inserted as u64 <= self.reserve, "the tag ({inserted} bytes) does not fit the {} reserved bytes", self.reserve);
        let mut extra = ExtraField::try_parse(&block.miner_tx.prefix.extra).map_err(|_| anyhow!("coinbase extra"))?;
        let nonce = extra
            .0
            .iter_mut()
            .find_map(|f| if let SubField::Nonce(n) = f { Some(n) } else { None })
            .ok_or_else(|| anyhow!("no extra nonce in the coinbase"))?;
        ensure!(nonce.len() >= inserted, "the reserved nonce is smaller than the tag");
        nonce.truncate(nonce.len() - inserted);
        block.miner_tx.prefix.extra = extra.into();
        // Difficulty 1: every nonce is a solution, so the "miner" does no hashing (docs/operations/private-testnet.md section 6).
        block.header.nonce = 0x0dd5_a17e;
        Ok(Assembled { block, seed, height, tag_bytes: inserted })
    }

    async fn submit_monero(&mut self, a: &Assembled) -> Result<()> {
        let hex = serialize_monero_block_to_hex(&a.block).map_err(|e| anyhow!("{e:?}"))?;
        let r = self.monero("submit_block", json!([hex])).await?;
        ensure!(r["status"] == "OK", "monerod did not accept the block: {r}");
        *self.accepted.entry("monero".into()).or_default() += 1;
        Ok(())
    }

    /// The Monero block at `height` as monerod stores it, and its id.
    async fn monero_block(&self, height: u64) -> Result<(monero::Block, String)> {
        let r = self.monero("get_block", json!({"height": height})).await?;
        let blob = r["blob"].as_str().ok_or_else(|| anyhow!("get_block: no blob"))?;
        let id = r["block_header"]["hash"].as_str().ok_or_else(|| anyhow!("get_block: no block_header.hash"))?.to_string();
        Ok((deserialize_monero_block_from_hex(blob).map_err(|e| anyhow!("{e:?}"))?, id))
    }

    fn chain(&mut self, name: &str) -> Result<&mut Chain> {
        self.chains.iter_mut().find(|c| c.name == name).ok_or_else(|| anyhow!("chain {name} is not part of this run"))
    }

    fn has(&self, name: &str) -> bool {
        self.chains.iter().any(|c| c.name == name)
    }

    fn id_of(&self, name: &str) -> Result<FixedHash> {
        Ok(self.chains.iter().find(|c| c.name == name).ok_or_else(|| anyhow!("no chain {name}"))?.unique_id)
    }

    // ---- an aux chain -------------------------------------------------------------------------------------------

    /// A block for the chain's next height, with its coinbase, built BY THE NODE: `get_new_block_template_with_coinbases` is the
    /// call P2Pool-style software uses, and it is what lets one pool process serve two chains. A coinbase is signed under the
    /// network it belongs to (Tari's localnet and AGC's differ in the byte that domain-separates every hash), so a client that
    /// signed its own could serve one of them. One coinbase of value 0 means "the whole reward".
    async fn work(&mut self, name: &str) -> Result<Work> {
        let chain = self.chains.iter_mut().find(|c| c.name == name).ok_or_else(|| anyhow!("no chain {name}"))?;
        let res = chain
            .client
            .get_new_block_template_with_coinbases(grpc::GetNewBlockTemplateWithCoinbasesRequest {
                algo: Some(grpc::PowAlgo { pow_algo: grpc::pow_algo::PowAlgos::Randomxm.into() }),
                max_weight: 0,
                coinbases: vec![grpc::NewBlockCoinbase {
                    address: chain.address.clone(),
                    value: 0,
                    stealth_payment: true,
                    revealed_value_proof: true,
                    coinbase_extra: b"dual_aux_pool".to_vec(),
                }],
            })
            .await
            .with_context(|| format!("{name}: get_new_block_template_with_coinbases"))?
            .into_inner();
        // The node states its own unique_id with every block (its genesis hash). It must be the one read from the genesis header.
        ensure!(
            res.tari_unique_id == chain.unique_id.as_slice(),
            "{name}: the node's tari_unique_id is not its genesis header's hash"
        );
        let block = res.block.ok_or_else(|| anyhow!("{name}: no block"))?;
        let height = block.header.as_ref().map(|h| h.height).ok_or_else(|| anyhow!("{name}: a block without a header"))?;
        let mm_hash = FixedHash::try_from(res.merge_mining_hash).map_err(|e| anyhow!("{name}: mm hash: {e:?}"))?;
        Ok(Work { block, mm_hash: mm(&mm_hash), height })
    }

    /// Give the chain its block, with `proof_ordered` as the source of its merkle proof (the honest ordered list, or a
    /// deliberately wrong one), and say whether the node took it.
    async fn submit(&mut self, name: &str, work: &Work, a: &Assembled, proof_ordered: &[monero::Hash]) -> Result<Submit> {
        let mode = CoinbasePrefixMode::for_height(&self.consensus, work.height);
        let data = construct_monero_data(
            a.block.clone(),
            a.seed.clone(),
            AuxChainHashes::try_from(proof_ordered.to_vec()).map_err(|e| anyhow!("{e:?}"))?,
            FixedHash::try_from(work.mm_hash.as_bytes()).map_err(|e| anyhow!("{e:?}"))?,
            mode,
        )
        .map_err(|e| anyhow!("{name}: pow data: {e:?}"))?;
        let mut block = work.block.clone();
        let pow = block
            .header
            .as_mut()
            .and_then(|h| h.pow.as_mut())
            .ok_or_else(|| anyhow!("{name}: the block has no pow field"))?;
        pow.pow_data.clear();
        BorshSerialize::serialize(&data, &mut pow.pow_data)?;
        let before = self.tip(name).await?;
        let chain = self.chain(name)?;
        match chain.client.submit_block(block).await {
            Ok(r) => {
                let hash = r.into_inner().block_hash.to_hex();
                // Accepted means the node's tip is that block: wait for it, do not take the reply's word.
                for _ in 0..100 {
                    let now = self.tip(name).await?;
                    if now.1 == hash {
                        *self.accepted.entry(name.to_string()).or_default() += 1;
                        return Ok(Submit::Accepted { hash, height: now.0 });
                    }
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
                bail!("{name}: submit_block returned {hash}, but the node's tip never became that block")
            },
            Err(status) => {
                let after = self.tip(name).await?;
                ensure!(after == before, "{name}: rejected a block and yet its tip moved {before:?} -> {after:?}");
                Ok(Submit::Rejected { message: format!("{:?}: {}", status.code(), status.message()) })
            },
        }
    }

    async fn tip(&mut self, name: &str) -> Result<(u64, String)> {
        let chain = self.chain(name)?;
        let t = chain.client.get_tip_info(grpc::Empty {}).await?.into_inner();
        let m = t.metadata.ok_or_else(|| anyhow!("{name}: no chain metadata"))?;
        Ok((m.best_block_height, m.best_block_hash.to_hex()))
    }

    async fn header_at(&mut self, name: &str, height: u64) -> Result<grpc::BlockHeader> {
        let chain = self.chain(name)?;
        let mut s = chain
            .client
            .list_headers(grpc::ListHeadersRequest {
                from_height: height,
                num_headers: 1,
                sorting: grpc::Sorting::Asc.into(),
            })
            .await?
            .into_inner();
        let r = s.message().await?.ok_or_else(|| anyhow!("{name}: no header at {height}"))?;
        r.header.ok_or_else(|| anyhow!("{name}: empty header at {height}"))
    }

    fn record(&mut self, scenario: &str, ok: bool, detail: Value) {
        println!("{} {scenario}: {}", if ok { "PASS" } else { "FAIL" }, detail);
        if !ok {
            self.failures += 1;
        }
        self.results.push(json!({"scenario": scenario, "pass": ok, "detail": detail}));
    }
}

// ---- scenarios ------------------------------------------------------------------------------------------------------

fn verdict(s: &Submit) -> Value {
    match s {
        Submit::Accepted { hash, height } => json!({"accepted": true, "height": height, "hash": hash}),
        Submit::Rejected { message } => json!({"accepted": false, "reason": message}),
    }
}

fn accepted(s: &Submit) -> bool {
    matches!(s, Submit::Accepted { .. })
}

/// Refused, and for the merge-mining reason `marker` names. A rejection for any other cause (a stale height, a broken
/// coinbase, a node that is down) would prove nothing about the tag, so it does not count. The node's message is the
/// text of `check_aux_chains` (base_layer/core/src/proof_of_work/monero_rx/helpers.rs), passed through gRPC
/// because the nodes run with `base_node.report_grpc_error=true` (dual_aux.sh).
fn refused_for(s: &Submit, marker: &str) -> bool {
    matches!(s, Submit::Rejected { message } if message.contains("Aux chain merkle proof rejected") && message.contains(marker))
}

/// The tag as monerod stored it in its own copy of the block: how many chains, the nonce, the root.
fn tag_of(block: &monero::Block) -> Result<(u8, u32, monero::Hash)> {
    let extra = ExtraField::try_parse(&block.miner_tx.prefix.extra).map_err(|_| anyhow!("coinbase extra"))?;
    let mut tags = extra.0.into_iter().filter_map(|f| if let SubField::MergeMining(d, h) = f { Some((d, h)) } else { None });
    let (depth, root) = tags.next().ok_or_else(|| anyhow!("no merge-mining tag in the coinbase"))?;
    ensure!(tags.next().is_none(), "more than one merge-mining tag in the coinbase");
    if depth == VarInt(0) {
        return Ok((1, 0, root));
    }
    let p = MerkleTreeParameters::from_varint(depth).map_err(|e| anyhow!("{e:?}"))?;
    Ok((p.number_of_chains(), p.aux_nonce(), root))
}

/// Which Monero block a chain's accepted header proves work of: the blockhashing blob inside its `pow_data`.
async fn pow_blob(cx: &mut Ctx, name: &str, height: u64) -> Result<String> {
    let header = cx.header_at(name, height).await?;
    let pow = header.pow.ok_or_else(|| anyhow!("{name}: header without pow"))?;
    let mode = CoinbasePrefixMode::for_height(&cx.consensus, height);
    let data = MoneroPowData::deserialize_with_mode(&mut pow.pow_data.as_slice(), mode)
        .map_err(|e| anyhow!("{name}: pow_data: {e:?}"))?;
    Ok(hex::encode(data.to_blockhashing_blob()))
}

/// One chain alone in the tag. Tari's proxy writes exactly this shape for Tari, and AGC's proxy for AGC (4.1).
async fn only(cx: &mut Ctx, name: &str, scenario: &str) -> Result<()> {
    let work = cx.work(name).await?;
    let lay = layout(&[(&cx.id_of(name)?, work.mm_hash)], |_| true)?;
    let a = cx.assemble(&lay).await?;
    cx.submit_monero(&a).await?;
    let s = cx.submit(name, &work, &a, &lay.ordered).await?;
    let (mb, _) = cx.monero_block(a.height).await?;
    let tag = tag_of(&mb)?;
    let ok = accepted(&s) && tag == (1, 0, lay.root);
    cx.record(scenario, ok, json!({"chain": name, "verdict": verdict(&s), "monero_height": a.height, "tag_chains": tag.0, "tag_bytes_in_coinbase": a.tag_bytes}));
    Ok(())
}

/// Tari and AGC in one Monero coinbase; both must accept their own block, and both accepted headers must name the very
/// same Monero block, which monerod also holds with a two-chain tag. Run twice: once with the nonce P2Pool's `find_aux_nonce`
/// picks, once with a nonce that puts the two chains in the other order (a pool may land on either).
async fn dual(cx: &mut Ctx, other_order: bool) -> Result<()> {
    let (tari, agc) = (cx.work("tari").await?, cx.work("agc").await?);
    let (id_t, id_a) = (cx.id_of("tari")?, cx.id_of("agc")?);
    let canonical = find_nonce(&[&id_t, &id_a], |_| true)?;
    let canonical_slot = slot(&id_a, canonical, 2);
    let lay = if other_order {
        layout(&[(&id_t, tari.mm_hash), (&id_a, agc.mm_hash)], |nonce| slot(&id_a, nonce, 2) != canonical_slot)?
    } else {
        layout(&[(&id_t, tari.mm_hash), (&id_a, agc.mm_hash)], |_| true)?
    };
    let a = cx.assemble(&lay).await?;
    cx.submit_monero(&a).await?;
    let st = cx.submit("tari", &tari, &a, &lay.ordered).await?;
    let sa = cx.submit("agc", &agc, &a, &lay.ordered).await?;
    let (mb, monero_id) = cx.monero_block(a.height).await?;
    let tag = tag_of(&mb)?;
    let want = create_blockhashing_blob_from_block(&a.block).map_err(|e| anyhow!("{e:?}"))?;
    // monerod's own copy of the block at that height, not the one this driver assembled: the same blockhashing blob.
    let held = create_blockhashing_blob_from_block(&mb).map_err(|e| anyhow!("{e:?}"))? == want;
    let (mut blob_t, mut blob_a) = (String::new(), String::new());
    if let Submit::Accepted { height, .. } = &st {
        blob_t = pow_blob(cx, "tari", *height).await?;
    }
    if let Submit::Accepted { height, .. } = &sa {
        blob_a = pow_blob(cx, "agc", *height).await?;
    }
    let slots = json!({"tari": slot(&id_t, lay.nonce, 2), "agc": slot(&id_a, lay.nonce, 2)});
    let same_block = !blob_t.is_empty() && blob_t == blob_a;
    let ok = accepted(&st) && accepted(&sa) && tag == (2, lay.nonce, lay.root) && same_block && blob_t == want && held;
    cx.record(
        if other_order { "dual, the chains in the other leaf order" } else { "dual" },
        ok,
        json!({
            "tari": verdict(&st), "agc": verdict(&sa),
            "monero_height": a.height, "monero_block_id": monero_id,
            "tag": {"chains": tag.0, "nonce": tag.1, "root": hex::encode(tag.2.as_bytes()), "slots": slots, "bytes_in_coinbase": a.tag_bytes},
            "both_headers_prove_work_of_the_same_monero_block": same_block,
            "that_block_is_the_one_monerod_holds": same_block && blob_t == want && held,
        }),
    );
    Ok(())
}

/// The chain that shares the tag with AGC in the negative tests: Tari if the run has it (a real second chain), else a
/// made-up one. Only its id and hash matter; nothing is submitted to it.
async fn other(cx: &mut Ctx) -> Result<(String, FixedHash, monero::Hash)> {
    if cx.has("tari") {
        let w = cx.work("tari").await?;
        Ok(("tari".into(), cx.id_of("tari")?, w.mm_hash))
    } else {
        Ok(("foreign".into(), sha("dual_aux_pool: a foreign chain"), mm(&sha("dual_aux_pool: a foreign chain's block"))))
    }
}

/// The control of a negative case: the very aux block that was just refused, with the honest tag and the honest path.
/// It must be accepted, or the refusal above proves nothing about the tag (a stale height, a broken coinbase or a wedged
/// node would refuse it just as well). It also makes the point that the only thing that differed is what the case names.
async fn control(cx: &mut Ctx, agc: &Work, honest: &Layout) -> Result<Submit> {
    let a = cx.assemble(honest).await?;
    cx.submit("agc", agc, &a, &honest.ordered).await
}

/// A block tagged for a different aux chain must be rejected by AGC (I/O matrix). Three shapes of "different":
/// AGC's hash placed by an id that is not AGC's; a block a Tari-only pool made; a tag with no AGC in it at all.
async fn wrong_id(cx: &mut Ctx) -> Result<()> {
    let id_a = cx.id_of("agc")?;

    // (a) The pool believes AGC's unique_id is `wrong`. The nonce is chosen so its slot for AGC is not AGC's real one.
    let agc = cx.work("agc").await?;
    let (label, id_o, hash_o) = other(cx).await?;
    let wrong = sha("dual_aux_pool: not AGC's unique_id");
    ensure!(wrong != id_a && wrong != id_o);
    let nonce_ok = |nonce: u32| slot(&wrong, nonce, 2) != slot(&id_a, nonce, 2);
    let lay = layout(&[(&wrong, agc.mm_hash), (&id_o, hash_o)], nonce_ok)?;
    let a = cx.assemble(&lay).await?;
    let s = cx.submit("agc", &agc, &a, &lay.ordered).await?;
    // The control: the same nonce, but AGC's hash in the leaf AGC's own id assigns.
    let mut right = vec![monero::Hash::null(); 2];
    right[slot(&id_a, lay.nonce, 2) as usize] = agc.mm_hash;
    right[1 - slot(&id_a, lay.nonce, 2) as usize] = hash_o;
    let c = control(cx, &agc, &with_root(2, lay.nonce, right)?).await?;
    cx.record(
        "wrong-id: AGC placed by another chain's unique_id",
        refused_for(&s, "is assigned position") && accepted(&c),
        json!({"other_chain": label, "nonce": lay.nonce, "slot_used": slot(&wrong, lay.nonce, 2), "slot_agc_is_assigned": slot(&id_a, lay.nonce, 2), "verdict": verdict(&s), "control_same_nonce_agc_in_its_own_leaf": verdict(&c)}),
    );

    // (b) A block the other chain's pool made: a one-chain tag over the other chain's hash, which AGC's node is handed with AGC's own pow data.
    let agc = cx.work("agc").await?;
    let (label, id_o, hash_o) = other(cx).await?;
    let lay = layout(&[(&id_o, hash_o)], |_| true)?;
    let a = cx.assemble(&lay).await?;
    let s = cx.submit("agc", &agc, &a, &[agc.mm_hash]).await?;
    let c = control(cx, &agc, &layout(&[(&id_a, agc.mm_hash)], |_| true)?).await?;
    cx.record(
        "wrong-id: a block tagged for the other chain alone",
        refused_for(&s, "the proof reconstructs root") && accepted(&c),
        json!({"other_chain": label, "verdict": verdict(&s), "control_tagged_for_agc": verdict(&c)}),
    );

    // (c) A two-chain tag in which AGC has no leaf: two other chains.
    let agc = cx.work("agc").await?;
    let (label, id_o, hash_o) = other(cx).await?;
    let third = sha("dual_aux_pool: a third chain");
    let lay = layout(&[(&id_o, hash_o), (&third, mm(&sha("dual_aux_pool: a third chain's block")))], |_| true)?;
    let a = cx.assemble(&lay).await?;
    // AGC's pool would have to invent a proof; the most plausible one is the honest proof of the other chain's leaf, relabelled.
    let mut relabelled = lay.ordered.clone();
    relabelled[slot(&id_a, lay.nonce, 2) as usize] = agc.mm_hash;
    let s = cx.submit("agc", &agc, &a, &relabelled).await?;
    let c = control(cx, &agc, &layout(&[(&id_a, agc.mm_hash), (&id_o, hash_o)], |_| true)?).await?;
    cx.record(
        "wrong-id: a tag with no AGC leaf",
        refused_for(&s, "the proof reconstructs root") && accepted(&c),
        json!({"other_chain": label, "verdict": verdict(&s), "control_tagged_for_agc_and_the_other_chain": verdict(&c)}),
    );
    Ok(())
}

/// A merge-mining proof that does not tie to the coinbase must be rejected by AGC. The tag is honest in every case but
/// the last; what differs is the merkle path AGC is handed. Each case is followed by its control: the same aux block with the
/// honest tag and path, accepted.
async fn bad_path(cx: &mut Ctx) -> Result<()> {
    let id_a = cx.id_of("agc")?;
    let decoy = mm(&sha("dual_aux_pool: a decoy sibling"));
    let cases: [(&str, &str); 4] = [
        ("bad-path: the sibling hash is not the other chain's", "the proof reconstructs root"),
        ("bad-path: the path bitmap names the other leaf", "is assigned position"),
        ("bad-path: the branch is empty for a two-chain tag", "branch length does not match"),
        ("bad-path: the tag's root is not the tree the proof belongs to", "the proof reconstructs root"),
    ];
    for (i, (name, marker)) in cases.into_iter().enumerate() {
        let agc = cx.work("agc").await?;
        let (label, id_o, hash_o) = other(cx).await?;
        let honest = layout(&[(&id_a, agc.mm_hash), (&id_o, hash_o)], |_| true)?;
        let s_a = slot(&id_a, honest.nonce, 2) as usize;
        let (tag, proof) = match i {
            0 => {
                let mut sibling = honest.ordered.clone();
                sibling[1 - s_a] = decoy;
                (honest.clone(), sibling)
            },
            1 => {
                let mut swapped = honest.ordered.clone();
                swapped.swap(0, 1);
                (honest.clone(), swapped)
            },
            2 => (honest.clone(), vec![agc.mm_hash]),
            _ => (with_root(2, honest.nonce, vec![decoy, mm(&sha("dual_aux_pool: another decoy"))])?, honest.ordered.clone()),
        };
        let a = cx.assemble(&tag).await?;
        let s = cx.submit("agc", &agc, &a, &proof).await?;
        let c = control(cx, &agc, &honest).await?;
        cx.record(
            name,
            refused_for(&s, marker) && accepted(&c),
            json!({"other_chain": label, "agc_slot": s_a, "expected_reason": marker, "verdict": verdict(&s), "control_honest_path_same_block": verdict(&c)}),
        );
    }
    Ok(())
}

/// Neither chain takes the other's block: a Tari-only block is refused by AGC (covered in wrong-id) and an AGC-only block by Tari.
async fn cross_chain(cx: &mut Ctx) -> Result<()> {
    let (tari, agc) = (cx.work("tari").await?, cx.work("agc").await?);
    let lay = layout(&[(&cx.id_of("agc")?, agc.mm_hash)], |_| true)?;
    let a = cx.assemble(&lay).await?;
    let s = cx.submit("tari", &tari, &a, &[tari.mm_hash]).await?;
    cx.record(
        "cross-chain: an AGC-only block is refused by Tari",
        refused_for(&s, "the proof reconstructs root"),
        json!({"verdict": verdict(&s)}),
    );
    Ok(())
}

fn payout_address() -> Result<TariAddress> {
    // A canonical Ristretto scalar needs a top byte below 0x10, hence the zeroed last byte (testnet/tools/genaddr.rs).
    let scalar = |b: u8| {
        let mut bytes = [b; 32];
        bytes[31] = 0;
        PrivateKey::from_canonical_bytes(&bytes).map_err(|e| anyhow!("{e:?}"))
    };
    let view = CompressedPublicKey::from_secret_key(&scalar(1)?);
    let spend = CompressedPublicKey::from_secret_key(&scalar(101)?);
    TariAddress::new_dual_address_with_default_features(view, spend, Network::LocalNet).map_err(|e| anyhow!("{e:?}"))
}

/// How long any one gRPC call may take before the run fails instead of hanging (a localnet node answers in milliseconds; this
/// is a wedged node, not a slow one).
const GRPC_DEADLINE: Duration = Duration::from_secs(120);

/// Every scenario name `--scenario` accepts.
const SCENARIOS: [&str; 7] = ["tari-only", "dual", "agc-only", "wrong-id", "bad-path", "cross-chain", "agc-again"];

async fn connect(name: &'static str, url: &str, address: String) -> Result<Chain> {
    let channel = tonic::transport::Endpoint::from_shared(url.to_string())
        .with_context(|| format!("{name}: gRPC address {url}"))?
        .connect_timeout(Duration::from_secs(10))
        .timeout(GRPC_DEADLINE)
        .connect()
        .await
        .with_context(|| format!("{name}: gRPC at {url}"))?;
    let mut client = BaseNodeClient::new(channel);
    let mut s = client
        .list_headers(grpc::ListHeadersRequest { from_height: 0, num_headers: 1, sorting: grpc::Sorting::Asc.into() })
        .await
        .with_context(|| format!("{name}: list_headers (is it in grpc_server_allow_methods?)"))?
        .into_inner();
    let genesis = s.message().await?.and_then(|r| r.header).ok_or_else(|| anyhow!("{name}: no genesis header"))?;
    let unique_id = FixedHash::try_from(genesis.hash).map_err(|e| anyhow!("{name}: genesis hash: {e:?}"))?;
    ensure!(genesis.height == 0, "{name}: the first header is at height {}", genesis.height);
    Ok(Chain { name, client, unique_id, address })
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();
    if args.print_tari_genesis_ids {
        // Every hash is domain-separated by the current network, which tari_common reads from TARI_NETWORK on each call until one is set.
        for network in [Network::MainNet, Network::StageNet, Network::NextNet, Network::LocalNet, Network::Igor, Network::Esmeralda] {
            std::env::set_var("TARI_NETWORK", network.as_key_str());
            ensure!(Network::get_current_or_user_setting_or_default() == network, "could not select {network}");
            let genesis = tari_core::blocks::genesis_block::get_genesis_block(network);
            println!("{} {}", network.as_key_str(), genesis.hash().to_hex());
        }
        return Ok(());
    }
    ensure!(!args.monerod.is_empty() && !args.xmr_addr.is_empty(), "give --monerod and --xmr-addr");
    ensure!(args.tari_grpc.is_some() || args.agc_grpc.is_some(), "give --tari-grpc, --agc-grpc or both");
    let mut chains = Vec::new();
    if let Some(u) = &args.tari_grpc {
        chains.push(connect("tari", u, payout_address()?.to_base58()).await?);
    }
    if let Some(u) = &args.agc_grpc {
        let address = args.agc_address.clone().ok_or_else(|| anyhow!("--agc-grpc needs --agc-address"))?;
        chains.push(connect("agc", u, address).await?);
    }
    if chains.len() == 2 {
        ensure!(chains[0].unique_id != chains[1].unique_id, "Tari and AGC report the same unique_id: no tag can carry both");
    }
    let mut cx = Ctx {
        http: reqwest::Client::builder().timeout(Duration::from_secs(30)).build()?,
        monerod: args.monerod.trim_end_matches('/').to_string(),
        xmr_addr: args.xmr_addr,
        reserve: args.reserve_size,
        consensus: BaseNodeConsensusManager::builder(Network::LocalNet).build().map_err(|e| anyhow!("{e:?}"))?,
        chains,
        results: vec![],
        failures: 0,
        accepted: BTreeMap::new(),
    };
    let ids: Value = cx.chains.iter().map(|c| (c.name.to_string(), json!(c.unique_id.to_hex()))).collect::<serde_json::Map<_, _>>().into();
    println!("unique_ids (genesis hashes): {ids}");
    let (t, a) = (cx.has("tari"), cx.has("agc"));
    // Every name is checked before the first scenario mutates a node: a typo must not cost a half-run.
    if let Some(bad) = args.scenarios.iter().find(|name| !SCENARIOS.contains(&name.as_str())) {
        bail!("unknown scenario {bad} (known: {})", SCENARIOS.join(" "));
    }
    let mut wanted = args.scenarios.clone();
    if wanted.is_empty() {
        if t {
            wanted.push("tari-only".into());
        }
        if t && a {
            wanted.push("dual".into());
            wanted.push("cross-chain".into());
        }
        if a {
            wanted.extend(["agc-only", "wrong-id", "bad-path", "agc-again"].map(String::from));
        }
    }
    let mut aborted: Option<&str> = None;
    for name in &wanted {
        let ran: Result<()> = match name.as_str() {
            "tari-only" => only(&mut cx, "tari", "tari-only").await,
            "dual" => async {
                dual(&mut cx, false).await?;
                dual(&mut cx, true).await
            }
            .await,
            "agc-only" => only(&mut cx, "agc", "agc-only").await,
            "wrong-id" => wrong_id(&mut cx).await,
            "bad-path" => bad_path(&mut cx).await,
            "cross-chain" => cross_chain(&mut cx).await,
            // After every rejection above: the node still takes an honest block (it was not left wedged, and the rejections
            // were about the merge-mining proof, not a stale height or a broken template).
            "agc-again" => only(&mut cx, "agc", "agc-only again, after the rejections").await,
            other => Err(anyhow!("unknown scenario {other}")),
        };
        // An error (a node that stopped answering, a broken template) is a failed check with its reason, and the result is
        // still written with everything that ran before it; later scenarios would run against a node in an unknown state.
        if let Err(e) = ran {
            cx.record(name, false, json!({"error": format!("{e:#}")}));
            aborted = Some(name);
            break;
        }
    }
    let summary = json!({
        "unique_ids": ids,
        "scenarios": cx.results,
        "accepted": cx.accepted,
        "failures": cx.failures,
        "aborted_at": aborted,
        "pass": cx.failures == 0,
    });
    std::fs::write(&args.out, serde_json::to_string_pretty(&summary)?)?;
    println!("{} of {} checks failed; result in {}", cx.failures, cx.results.len(), args.out.display());
    if cx.failures > 0 {
        std::process::exit(1);
    }
    Ok(())
}
