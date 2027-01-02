//! `check-blocks` against a hostile node, through the real binary. A node that serves the true note root with one bent byte of a payment hides it from `scan`
//! (`story_21_12`'s third way); `check-blocks` reads the whole block, holds it to the hash the wallet stored, and finds the payment.
//!
//! `[CANDIDATE]`. The blocks are made by `wallet::blocks::forge_for_test`; the reading of them is held to the node's own bytes in `src/blocks/tests.rs`.
use super::*;
use wallet::pair_pay as pay;

#[derive(Clone, PartialEq, prost::Message)]
struct RangeResp {
    #[prost(uint64, tag = "1")]
    tip_height: u64,
    #[prost(message, repeated, tag = "6")]
    blocks: Vec<RangeBlock>,
    #[prost(uint64, tag = "7")]
    next_height: u64,
    #[prost(uint64, repeated, tag = "8")]
    too_large: Vec<u64>,
}
#[derive(Clone, PartialEq, prost::Message)]
struct RangeBlock {
    #[prost(uint64, tag = "1")]
    height: u64,
    #[prost(bytes = "vec", tag = "2")]
    hash: Vec<u8>,
    #[prost(bytes = "vec", tag = "3")]
    block: Vec<u8>,
}

/// The whole blocks of a chain, block 1 first, and their hashes.
#[derive(Clone)]
struct Whole {
    blocks: Vec<Vec<u8>>,
    hashes: Vec<Field>,
}

/// `coinbases.len()` blocks linked from LocalNet's genesis, block `k` holding `payments(k)`.
fn whole(coinbases: &[[u8; 64]], payments: impl Fn(u64) -> Vec<Vec<u8>>) -> Whole {
    let mut parent = wallet::chain::genesis_id(agc_constants::Network::LocalNet);
    let mut w = Whole { blocks: Vec::new(), hashes: Vec::new() };
    for (i, coinbase) in coinbases.iter().enumerate() {
        let k = i as u64 + 1;
        let (block, hash) = wallet::blocks::forge_for_test(NET, k, parent, coinbase, &payments(k));
        parent = hash;
        w.blocks.push(block);
        w.hashes.push(hash);
    }
    w
}

/// The payment of `paying_chain` as its block carries it: 1,551 B, the fields the wallet reads and zeros elsewhere.
fn wire(tx: &PayingTx) -> Vec<u8> {
    let mut w = vec![0u8; pay::WIRE_LEN_FIRST];
    w[pay::OFF_FLAG] = 1;
    for (i, (out, ct, tag)) in [(pay::OFF_OUT0, pay::OFF_CT0, pay::OFF_TAG0), (pay::OFF_OUT1, pay::OFF_CT1, pay::OFF_TAG1)].into_iter().enumerate() {
        let o = &tx.outputs[i];
        w[out..out + 32].copy_from_slice(&o.commitment);
        w[ct..ct + o.ciphertext.len()].copy_from_slice(&o.ciphertext);
        w[tag..tag + 4].copy_from_slice(&o.tag);
    }
    w[pay::OFF_TRAILER..pay::OFF_TRAILER + tx.trailer.len()].copy_from_slice(&tx.trailer);
    w
}

/// `paying_chain` with whole blocks behind it: the block hashes its stub serves are the ones those blocks make.
fn paid(r: &Rig) -> (Arc<Paying>, Whole, Vec<[u8; 64]>) {
    let mut c = Arc::try_unwrap(paying_chain(r)).ok().expect("one holder");
    let coinbases: Vec<[u8; 64]> = c.notes.iter().map(|n| std::array::from_fn(|i| if i < 32 { n.pk[i] } else { 0 })).collect();
    let w = whole(&coinbases, |k| if k == PAID { vec![wire(&c.tx)] } else { vec![] });
    c.hashes = w.hashes.clone();
    (Arc::new(c), w, coinbases)
}

/// `inner`, and `GetAgcBlockRange` over `w` as a node serves it, each answer passed through `lie`.
fn serving(inner: Handler, w: Whole, lie: impl Fn(&mut RangeResp) + Send + Sync + 'static) -> Handler {
    Arc::new(move |name: &str, bytes: &[u8]| {
        if name != "GetAgcBlockRange" {
            return inner(name, bytes);
        }
        let req = PubReq::decode(bytes).unwrap();
        let tip = w.blocks.len() as u64;
        let (first, stop) = (req.start.max(1), req.end.min(tip + 1));
        let blocks = (first..stop).map(|k| RangeBlock { height: k, hash: w.hashes[k as usize - 1].to_vec(), block: w.blocks[k as usize - 1].clone() }).collect();
        let mut answer = RangeResp { tip_height: tip, blocks, next_height: stop.max(first), too_large: vec![] };
        lie(&mut answer);
        Ok(answer.encode_to_vec())
    })
}

/// Changes block `k` of an answer.
fn at(answer: &mut RangeResp, k: u64, with: impl FnOnce(&mut Vec<u8>)) {
    if let Some(b) = answer.blocks.iter_mut().find(|b| b.height == k) {
        with(&mut b.block);
    }
}

fn check(r: &Rig, node: &str, more: &[&str]) -> (bool, String) {
    let mut args = vec!["check-blocks", "--node", node, "--network", "local"];
    args.extend(more);
    let (ok, out, err) = r.cli(&args);
    (ok, format!("{out}{err}"))
}

fn scanned(r: &Rig, node: &str) {
    let (ok, out, err) = r.cli(&["scan", "--node", node, "--network", "local"]);
    assert!(ok, "{out}{err}");
}

/// One message type decoded, changed and encoded again.
fn bend<M: prost::Message + Default>(bytes: Vec<u8>, with: impl FnOnce(&mut M)) -> Vec<u8> {
    let mut m = M::decode(bytes.as_slice()).unwrap();
    with(&mut m);
    m.encode_to_vec()
}

/// The three bytes a wallet finds a payment with, and no root of the note tree covers: each one bent hides the payment from `scan`, and `check-blocks` names the
/// block and the amount. NEGATIVE CONTROL: the honest node passes, before and after.
#[test]
fn check_blocks_finds_the_payment_a_bent_tag_ciphertext_or_ephemeral_key_hid() {
    let control = rig("blocks-honest");
    let (c, w, _) = paid(&control);
    let honest = serve(serving(paying_handler(c, |_| {}), w, |_| {}));
    scanned(&control, &honest);
    let (ok, text) = check(&control, &honest, &[]);
    assert!(ok && text.contains("Checked blocks 1 to 12") && text.contains("1 payment(s)"), "{text}");
    assert!(text.contains("no proof of work is checked") && text.contains("[CANDIDATE]"), "the limits are said: {text}");

    type Lie = fn(&str, Vec<u8>) -> Vec<u8>;
    let lies: [(&str, Lie); 3] = [
        ("tag", |name, a| if name == "GetAgcEncryptedOutputs" { bend::<EncResp>(a, |m| outputs_of(m, |o| o.tag ^= 1)) } else { a }),
        ("ciphertext", |name, a| if name == "GetAgcCiphertexts" { bend::<CtResp>(a, |m| m.outputs[0].ciphertext[0] ^= 1) } else { a }),
        ("ephemeral-key", |name, a| {
            if name == "GetAgcEncryptedOutputs" {
                bend::<EncResp>(a, |m| outputs_of(m, |o| if !o.trailer.is_empty() { o.trailer[0] ^= 1 }))
            } else {
                a
            }
        }),
    ];
    for (what, lie) in lies {
        let r = rig(&format!("blocks-{what}"));
        let (c, w, _) = paid(&r);
        let true_node = paying_handler(c.clone(), |_| {});
        let inner = paying_handler(c, |_| {});
        let bent: Handler = Arc::new(move |name: &str, bytes: &[u8]| inner(name, bytes).map(|a| lie(name, a)));
        // The whole blocks this node serves are the true ones: it lies in the compact read only.
        let node = serve(serving(bent, w.clone(), |_| {}));
        scanned(&r, &node);
        assert_eq!(unspent_count(&r), HONEST_NOTES - 1, "{what}: the scan misses the payment in silence");
        let before = std::fs::read(&r.path).unwrap();
        let (ok, text) = check(&r, &node, &[]);
        assert!(!ok, "{what}: {text}");
        assert!(text.contains(&format!("Block {PAID} holds a payment of 7.000000000 AGC to this wallet, and this wallet does not have it.")), "{what}: {text}");
        assert!(text.contains(&format!("rescan --node HOST:PORT --from {PAID}")) && text.contains(&node) && text.contains("Do not trust that node"), "{what}: {text}");
        assert!(!text.contains("Checked blocks"), "{what}: no pass is said: {text}");
        assert_eq!(std::fs::read(&r.path).unwrap(), before, "{what}: the check changes nothing");
        // What the message says to do works.
        let good = serve(serving(true_node, w, |_| {}));
        let (ok, out, err) = r.cli(&["rescan", "--node", &good, "--from", "11", "--network", "local"]);
        assert!(ok, "{out}{err}");
        let (ok, text) = check(&r, &good, &[]);
        assert!(ok, "{what}: {text}");
    }
}

fn outputs_of(m: &mut EncResp, with: impl Fn(&mut EncOut)) {
    m.blocks.iter_mut().flat_map(|b| b.outputs.iter_mut()).for_each(with);
}

/// Anything the wallet cannot hold to the chain it scanned is an error that names the height, and never a pass.
#[test]
fn check_blocks_refuses_a_bent_missing_or_pruned_block_and_names_the_height() {
    let r = rig("blocks-refused");
    let (c, w, coinbases) = paid(&r);
    let tx_wire = wire(&c.tx);
    let paying = paying_handler(c, |_| {});
    scanned(&r, &serve(paying.clone()));
    let refused = |w: Whole, lie: fn(&mut RangeResp), height: u64, why: &str| {
        let (ok, text) = check(&r, &serve(serving(paying.clone(), w, lie)), &[]);
        assert!(!ok && !text.contains("Checked blocks"), "{text}");
        assert!(text.contains(&format!("stopped at block {height}")) && text.contains(why) && text.contains("NOT a pass"), "block {height}, {why}: {text}");
    };
    // The payment's tag in block 11, a coinbase, and the header's body_root.
    refused(w.clone(), |a| at(a, 11, |b| { let n = b.len() - 24 - pay::WIRE_LEN_FIRST + pay::OFF_TAG0; b[n] ^= 1 }), 11, "do not hash to the body_root");
    refused(w.clone(), |a| at(a, 3, |b| { let n = b.len() - 24 - 4 - 1; b[n] ^= 1 }), 3, "do not hash to the body_root");
    refused(w.clone(), |a| at(a, 5, |b| b[82] ^= 1), 5, "do not hash to the body_root");
    // A header bent where no root looks (its timestamp): the block is not the one scanned. The same for the last block.
    refused(w.clone(), |a| at(a, 5, |b| b[42] ^= 1), 5, "not the block this wallet scanned");
    refused(w.clone(), |a| at(a, HEIGHT, |b| b[42] ^= 1), HEIGHT, "not the block this wallet scanned");
    refused(w.clone(), |a| at(a, 5, |b| b.truncate(b.len() - 1)), 5, "ends inside a field");
    refused(w.clone(), |a| at(a, 5, |b| b.push(0)), 5, "1 bytes follow");
    refused(w.clone(), |a| at(a, 5, |b| b[2..10].fill(0xFF)), 5, "the block served is block 18446744073709551615");
    // A whole other chain, self-consistent, with the payment bent in it: the hash the response names is not what counts.
    let mut other = tx_wire;
    other[pay::OFF_TAG0] ^= 1;
    let rewritten = whole(&coinbases, |k| if k == PAID { vec![other.clone()] } else { vec![] });
    refused(rewritten, |_| {}, PAID, "not the block this wallet scanned");
    // Blocks not served: one in the middle, the last, all of them, and one named too large.
    refused(w.clone(), |a| a.blocks.retain(|b| b.height != 11), 11, "the node served block 12 where this one belongs");
    refused(w.clone(), |a| a.blocks.retain(|b| b.height != HEIGHT), HEIGHT, "did not serve it");
    refused(w.clone(), |a| { a.blocks.clear(); a.next_height = 1 }, 1, "did not serve it");
    refused(
        w.clone(),
        |a| {
            a.blocks.retain(|b| b.height != 11);
            a.too_large = vec![11];
        },
        11,
        "over the size",
    );
    // A node without the method, and one that has pruned.
    let (ok, text) = check(&r, &serve(paying.clone()), &[]);
    assert!(!ok && text.contains("does not serve whole blocks") && text.contains("get_agc_block_range"), "{text}");
    let full = serving(paying.clone(), w.clone(), |_| {});
    let pruned = serve(Arc::new(move |name: &str, bytes: &[u8]| {
        if name == "GetAgcBlockRange" && PubReq::decode(bytes).unwrap().start < 9 {
            return Err(tonic::Status::not_found("pruned below 9: this node holds no whole block at height 1; ask from 9"));
        }
        full(name, bytes)
    }));
    let (ok, text) = check(&r, &pruned, &[]);
    assert!(!ok && text.contains("is a pruning node") && text.contains("below 9") && text.contains(&pruned), "{text}");
    // From the floor up it checks, and says no more than that.
    let (ok, text) = check(&r, &pruned, &["--from", "9"]);
    assert!(ok && text.contains("Checked blocks 9 to 12"), "{text}");
    // The range.
    let honest = serve(serving(paying.clone(), w, |_| {}));
    let (ok, text) = check(&r, &honest, &["--from", "2", "--to", "8"]);
    assert!(ok && text.contains("Checked blocks 2 to 8") && text.contains("0 payment(s)"), "{text}");
    for range in [["--from", "5", "--to", "3"], ["--from", "1", "--to", "13"]] {
        let (ok, text) = check(&r, &honest, &range);
        assert!(!ok && text.contains("nothing to check") && text.contains("scanned up to block 12"), "{text}");
    }
    let (ok, text) = check(&r, &honest, &["--to", "soon"]);
    assert!(!ok && text.contains("--to needs a block height"), "{text}");
    // A wallet that has scanned nothing says so.
    let fresh = rig("blocks-unscanned");
    let (ok, text) = check(&fresh, &honest, &[]);
    assert!(!ok && text.contains("has scanned no block"), "{text}");
}

/// Older than the block hashes the wallet keeps: the read goes on, parent by parent, up to the first block whose hash it has.
#[test]
fn check_blocks_holds_old_blocks_to_the_scanned_chain_through_their_parents() {
    const LONG: u64 = 2_070;
    let r = rig("blocks-long");
    let coinbases = vec![[7u8; 64]; LONG as usize];
    let w = whole(&coinbases, |_| vec![]);
    let mut h = Hasher::new().unwrap();
    let root = hand_root(&mut h, &[agc_constants::agc_network_leaf(agc_constants::Network::LocalNet)]);
    let hashes = w.hashes.clone();
    let compact: Handler = Arc::new(move |name: &str, bytes: &[u8]| {
        let hash_at = |k: u64| if k == 0 { wallet::chain::genesis_id(agc_constants::Network::LocalNet).to_vec() } else { hashes[k as usize - 1].to_vec() };
        let req = PubReq::decode(bytes).unwrap();
        let end = req.end.min(LONG + 1);
        match name {
            "GetAgcPublicNotes" => {
                let blocks =
                    (req.start..end).map(|k| PubBlock { height: k, hash: hash_at(k), prev_hash: hash_at(k - 1), epoch: epoch_at(k), first_index: 1, output_count: 0, notes: vec![] }).collect();
                Ok(PubResp { tip_height: LONG, tip_hash: hash_at(LONG), max_range: 128, blocks, tip_note_root: root.to_vec() }.encode_to_vec())
            },
            "GetAgcEncryptedOutputs" => {
                let blocks: Vec<EncBlock> = (req.start..end).map(|k| EncBlock { height: k, hash: hash_at(k), first_index: 1, output_count: 0, outputs: vec![], nullifiers: vec![] }).collect();
                let next = req.start + blocks.len() as u64;
                Ok(EncResp { tip_height: LONG, tip_hash: hash_at(LONG), max_range: 32, max_outputs: 1 << 20, blocks, next_height: next }.encode_to_vec())
            },
            other => Err(tonic::Status::unimplemented(format!("{other} is not served by this stub"))),
        }
    });
    let honest = serve(serving(compact.clone(), w.clone(), |_| {}));
    scanned(&r, &honest);
    let kept_from = Store::open(&r.path, "pw").unwrap().scanned_heights_desc().into_iter().min().unwrap();
    assert!(kept_from > 5, "the wallet keeps the last hashes only: {kept_from}");
    let (ok, text) = check(&r, &honest, &[]);
    assert!(ok && text.contains(&format!("Checked blocks 1 to {LONG}")), "{text}");
    let (ok, text) = check(&r, &honest, &["--to", "5"]);
    assert!(ok && text.contains("Checked blocks 1 to 5") && text.contains(&format!("up to block {kept_from}")), "{text}");
    // A header bent below the kept hashes: its child does not name it.
    let bent = serve(serving(compact.clone(), w, |a| at(a, 3, |b| b[42] ^= 1)));
    let (ok, text) = check(&r, &bent, &["--to", "5"]);
    assert!(!ok && text.contains("stopped at block 4") && text.contains("its parent is not the block before it"), "{text}");
    // A chain rewritten from block 3 on, self-consistent: it is caught at the first hash the wallet kept, above the range asked for.
    let mut other = coinbases;
    other[2] = [8; 64];
    let rewritten = serve(serving(compact, whole(&other, |_| vec![]), |_| {}));
    let (ok, text) = check(&r, &rewritten, &["--to", "5"]);
    assert!(!ok && text.contains(&format!("stopped at block {kept_from}")) && text.contains("not the block this wallet scanned"), "{text}");
}
