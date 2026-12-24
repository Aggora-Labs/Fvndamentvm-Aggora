//! Story 21.26b (D-835, E-2): a payer can hand over a receipt, and anyone can check it. `[CANDIDATE]`; nothing here clears I-9.
//! Run (from `wallet/`): `AGC_PLONK_DIR=$PWD/target/plonk-assets cargo test --release story_21_26b_` (OWED in the no-test window of 2026-12-09).
//!
//! The receipt is built from a payment the way `receipt` builds it (`Receipt::assemble` over a sent record, the scan's record and the evidence), and checked
//! by `check` against a node played over a SCRIPTED transport (the real encoding and the real checks on every answer, no socket). Each way a receipt can lie
//! is changed one at a time, with an untouched control that passes, so each assertion can fail.
#![allow(dead_code)]
use agc_constants::Network;
use prost::Message;
use wallet::enc::note_r;
use wallet::evidence::{self, forge_for_test, Evidence};
use wallet::grpc::GrpcTransport;
use wallet::hash::{Field, Hasher};
use wallet::inclusion::{Fact, PaymentRecord};
use wallet::keys::Address;
use wallet::receipt::{check, Asked, Receipt, ReceiptError, MAGIC, VERSION};
use wallet::send::Paid;
use wallet::store::SentRecord;
use wallet::submit::TransportError;

#[path = "common/stub.rs"]
mod stub;
use stub::{CtOut, CtReq, CtResp, EncBlock, EncOut, EncResp};

#[derive(Clone, PartialEq, prost::Message)]
struct EncReq {
    #[prost(uint64, tag = "1")]
    start_height: u64,
    #[prost(uint64, tag = "2")]
    end_height: u64,
}

const NET: Network = Network::LocalNet;
const HEIGHT: u64 = 7;
const FIRST_INDEX: u64 = 100;
/// The recipient's leaf and the change leaf: adjacent, the recipient's first.
const FIRST_LEAF: u64 = 102;

struct World {
    sent: SentRecord,
    record: PaymentRecord,
    evidence: Evidence,
    /// What the scripted node serves: the block's hash and its leaves' commitments.
    hash: Field,
    leaves: Vec<Field>,
}

fn world() -> World {
    let mut h = Hasher::new().unwrap();
    let pk: Field = [0x11; 32];
    let pk_d = [0x22u8; 32];
    let (amount, rseed, stamp) = (5_000_000_000u64, [0x33u8; 32], 4u32);
    let commitment = h.note(&pk, amount, &note_r(&rseed), stamp).unwrap();
    let change = [0x44u8; 32];
    let wire = vec![0xC3u8; wallet::pair_pay::WIRE_LEN];
    let evidence = forge_for_test(evidence::network_byte(NET), &wire, 1, 3);
    let paid = Paid { recipient: Address { pk, pk_d }, amount, rseed, stamp };
    let sent = SentRecord { paid, commitment, change_commitment: change, payment: "0011223344556677".into(), network: NET, anchor_height: None, anchor_leaves: None };
    let record = PaymentRecord { fact: Fact::Included { first_leaf: FIRST_LEAF }, height: HEIGHT, block_hash: evidence.block_hash, served_by: "127.0.0.1:1".into(), checked: true };
    // The block's four leaves: two of other payments, then the recipient's output and the change.
    let leaves = vec![[1; 32], [2; 32], commitment, change];
    World { hash: evidence.block_hash, sent, record, evidence, leaves }
}

fn receipt() -> (World, Receipt) {
    let w = world();
    let r = Receipt::assemble(&w.sent, Some(&w.record), Some(w.evidence.clone())).expect("an honest receipt assembles");
    (w, r)
}

/// A node serving the block `hash` at `HEIGHT` with `leaves`.
fn node(hash: Field, leaves: Vec<Field>) -> GrpcTransport {
    GrpcTransport::scripted(Box::new(move |path: &str, bytes: &[u8]| {
        let name = path.rsplit('/').next().unwrap();
        match name {
            "GetAgcEncryptedOutputs" => {
                let r = EncReq::decode(bytes).unwrap();
                let blocks: Vec<EncBlock> = (r.start_height..r.end_height.min(HEIGHT + 1))
                    .filter(|h| *h == HEIGHT)
                    .map(|h| EncBlock {
                        height: h,
                        hash: hash.to_vec(),
                        first_index: FIRST_INDEX,
                        output_count: leaves.len() as u32,
                        outputs: (0..leaves.len() as u32).map(|o| EncOut { offset: o, tag: o, trailer: vec![] }).collect(),
                        nullifiers: vec![],
                    })
                    .collect();
                // The node's blocks start at HEIGHT in this script: a request for a lower one gets nothing, which the decoder refuses as a gap.
                if blocks.is_empty() {
                    return Err(TransportError::Unreachable(format!("no such block ({})", tonic::Code::NotFound)));
                }
                Ok(EncResp { tip_height: HEIGHT, tip_hash: hash.to_vec(), max_range: 32, max_outputs: 1 << 20, blocks, next_height: r.start_height + 1 }.encode_to_vec())
            },
            "GetAgcCiphertexts" => {
                let r = CtReq::decode(bytes).unwrap();
                Ok(CtResp {
                    height: r.height,
                    hash: hash.to_vec(),
                    max_positions: 4_096,
                    outputs: r.positions.iter().map(|&p| CtOut { offset: p, commitment: leaves[p as usize].to_vec(), ciphertext: vec![0u8; wallet::enc::CT_LEN] }).collect(),
                }
                .encode_to_vec())
            },
            other => Err(TransportError::Unreachable(format!("the fake node does not serve {other} ({})", tonic::Code::PermissionDenied))),
        }
    }))
}

fn run(r: &Receipt, t: &GrpcTransport) -> Result<wallet::receipt::Checked, ReceiptError> {
    check(r, &[Asked { name: "your node (n1)", transport: t }])
}

#[test]
fn story_21_26b_a_receipt_from_a_scanned_payment_checks_out_against_an_honest_node() {
    let (w, r) = receipt();
    let c = run(&r, &node(w.hash, w.leaves.clone())).expect("the honest node holds the leaf");
    assert_eq!((c.height, c.block_hash, c.leaf_index), (HEIGHT, w.hash, FIRST_LEAF));
    assert_eq!(c.nodes, vec!["your node (n1)".to_string()]);
    // The change leaf first and the recipient's second (either order is a payment's, D-836): found at the second position.
    let mut swapped = w.leaves.clone();
    swapped.swap(2, 3);
    assert_eq!(run(&r, &node(w.hash, swapped)).unwrap().leaf_index, FIRST_LEAF + 1);
    // Two nodes that agree are both named.
    let (a, b) = (node(w.hash, w.leaves.clone()), node(w.hash, w.leaves.clone()));
    let two = check(&r, &[Asked { name: "your node (a)", transport: &a }, Asked { name: "your second node (b)", transport: &b }]).unwrap();
    assert_eq!(two.nodes.len(), 2);
    // The file round-trips byte for byte.
    assert_eq!(Receipt::decode(&r.encode()).unwrap(), r);
}

#[test]
fn story_21_26b_a_changed_opening_is_refused_as_not_opening_the_commitment() {
    let (_, r) = receipt();
    let mut amount = r.clone();
    amount.amount += 1;
    assert_eq!(amount.check_local(), Err(ReceiptError::OpeningDoesNotOpen));
    let mut rseed = r.clone();
    rseed.rseed[0] ^= 1;
    assert_eq!(rseed.check_local(), Err(ReceiptError::OpeningDoesNotOpen));
    let mut pk = r.clone();
    pk.pk[0] ^= 1;
    assert_eq!(pk.check_local(), Err(ReceiptError::OpeningDoesNotOpen));
    let mut stamp = r.clone();
    stamp.stamp += 1;
    assert_eq!(stamp.check_local(), Err(ReceiptError::OpeningDoesNotOpen));
    // The control: untouched.
    assert_eq!(r.check_local(), Ok(()));
    // The second key is not in the commitment (it binds `pk`): a change there is NOT caught, and the words say so (see the words test).
    let mut pk_d = r.clone();
    pk_d.pk_d[0] ^= 1;
    assert_eq!(pk_d.check_local(), Ok(()));
}

#[test]
fn story_21_26b_a_changed_block_hash_is_refused() {
    let (w, r) = receipt();
    // The receipt names another block than the evidence holds.
    let mut other = r.clone();
    other.block_hash[0] ^= 1;
    assert!(matches!(other.check_local(), Err(ReceiptError::EvidenceDoesNotHold(_))));
    // The receipt and its evidence agree, and the node serves a different block at that height.
    let err = run(&r, &node([0xEE; 32], w.leaves.clone())).unwrap_err();
    assert_eq!(err, ReceiptError::BlockDiffers { node: "your node (n1)".into(), served: [0xEE; 32] });
    // A height the evidence's header does not carry.
    let mut height = r.clone();
    height.height += 1;
    assert_eq!(height.check_local(), Err(ReceiptError::HeightDiffers { header: HEIGHT, receipt: HEIGHT + 1 }));
}

#[test]
fn story_21_26b_a_leaf_missing_from_the_block_is_refused() {
    let (w, r) = receipt();
    let mut leaves = w.leaves.clone();
    leaves[2] = [0x99; 32];
    assert_eq!(run(&r, &node(w.hash, leaves)).unwrap_err(), ReceiptError::LeafMissing { node: "your node (n1)".into() });
    // The commitment is in the block, but not where the receipt says: not found at its pair.
    let mut moved = w.leaves.clone();
    moved.insert(0, w.leaves[2]);
    moved[3] = [0x98; 32];
    assert_eq!(run(&r, &node(w.hash, moved)).unwrap_err(), ReceiptError::LeafMissing { node: "your node (n1)".into() });
    // A leaf position past the block's leaves.
    let mut far = r.clone();
    far.first_leaf = FIRST_INDEX + 40;
    assert_eq!(run(&far, &node(w.hash, w.leaves.clone())).unwrap_err(), ReceiptError::LeafOutsideBlock { node: "your node (n1)".into() });
    let mut before = r.clone();
    before.first_leaf = FIRST_INDEX - 1;
    assert_eq!(run(&before, &node(w.hash, w.leaves.clone())).unwrap_err(), ReceiptError::LeafOutsideBlock { node: "your node (n1)".into() });
}

#[test]
fn story_21_26b_evidence_that_does_not_recompute_to_the_body_root_is_refused() {
    let (_, r) = receipt();
    let mut ids = r.clone();
    ids.evidence.payment_ids[0] ^= 1;
    assert!(matches!(ids.check_local(), Err(ReceiptError::EvidenceDoesNotHold(why)) if why.contains("body_root")));
    let mut roots = r.clone();
    roots.evidence.list_roots[0] ^= 1;
    assert!(matches!(roots.check_local(), Err(ReceiptError::EvidenceDoesNotHold(why)) if why.contains("body_root")));
    let mut header = r.clone();
    *header.evidence.header.last_mut().unwrap() ^= 1;
    assert!(matches!(header.check_local(), Err(ReceiptError::EvidenceDoesNotHold(why)) if why.contains("block hash")));
    // `assemble` refuses the same evidence, so no such receipt is written.
    let w = world();
    let mut bad = w.evidence.clone();
    bad.payment_ids[0] ^= 1;
    assert!(matches!(Receipt::assemble(&w.sent, Some(&w.record), Some(bad)), Err(ReceiptError::EvidenceDoesNotHold(_))));
}

#[test]
fn story_21_26b_a_payment_the_scan_never_put_in_a_block_gets_no_receipt() {
    let w = world();
    assert!(matches!(Receipt::assemble(&w.sent, None, Some(w.evidence.clone())), Err(ReceiptError::NotScannedIntoBlock(p)) if p == "0011223344556677"));
    let mut superseded = w.record.clone();
    superseded.fact = Fact::Superseded;
    assert!(matches!(Receipt::assemble(&w.sent, Some(&superseded), Some(w.evidence.clone())), Err(ReceiptError::Superseded(_))));
    let mut unchecked = w.record.clone();
    unchecked.checked = false;
    assert!(matches!(Receipt::assemble(&w.sent, Some(&unchecked), Some(w.evidence.clone())), Err(ReceiptError::NotChecked(_))));
    // The scan decided, but the store holds no evidence for the block.
    assert!(matches!(Receipt::assemble(&w.sent, Some(&w.record), None), Err(ReceiptError::NoEvidence(_))));
}

#[test]
fn story_21_26b_a_malformed_file_is_refused_by_name_and_never_panics() {
    let (_, r) = receipt();
    let good = r.encode();
    assert_eq!(&good[..7], MAGIC);
    assert!(Receipt::decode(&good).is_ok());
    // Truncated at every length: an error each time, never a panic.
    for n in 0..good.len() {
        assert!(Receipt::decode(&good[..n]).is_err(), "{n} bytes");
    }
    assert_eq!(Receipt::decode(&good[..3]), Err(ReceiptError::NotAReceipt));
    // Trailing byte, and many.
    let mut longer = good.clone();
    longer.push(0);
    assert_eq!(Receipt::decode(&longer), Err(ReceiptError::TrailingBytes(1)));
    longer.extend_from_slice(&[0; 99]);
    assert_eq!(Receipt::decode(&longer), Err(ReceiptError::TrailingBytes(100)));
    // Another version, another magic, an unknown network byte.
    let mut v = good.clone();
    v[7] = VERSION + 1;
    assert_eq!(Receipt::decode(&v), Err(ReceiptError::WrongVersion(VERSION + 1)));
    let mut m = good.clone();
    m[0] ^= 1;
    assert_eq!(Receipt::decode(&m), Err(ReceiptError::NotAReceipt));
    let mut n = good.clone();
    n[8] = 0x77;
    assert!(matches!(Receipt::decode(&n), Err(ReceiptError::UnknownCode(_))));
    // A header length no honest header has (the field sits right after the fixed part: 7+1+1+32+32+8+32+4+32+8+32+8 = 197).
    let mut big = good.clone();
    big[197..201].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(matches!(Receipt::decode(&big), Err(ReceiptError::LengthOutOfBounds(_))));
    // A header length that fits the bound but not the file.
    let mut past = good.clone();
    past[197..201].copy_from_slice(&60_000u32.to_le_bytes());
    assert_eq!(Receipt::decode(&past), Err(ReceiptError::Truncated));
    // A file longer than any receipt can be is refused before it is read.
    assert_eq!(Receipt::decode(&vec![0u8; wallet::receipt::MAX_FILE_BYTES + 1]), Err(ReceiptError::TooLarge));
}

#[test]
fn story_21_26b_the_file_holds_no_seed_no_spending_key_and_not_the_change_opening() {
    // A real store: its seed and spend key are the ones the receipt is built from (the recipient here is the wallet's own address).
    let mut h = Hasher::new().unwrap();
    let (entropy, keys) = wallet::keys::Keys::generate(NET, &mut h).unwrap();
    let dir = std::env::temp_dir().join(format!("agc-21-26b-seed-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let store = wallet::store::Store::create(&dir.join("w.agcw"), "pw", wallet::store::Kdf::TESTING, &entropy, NET, keys.address(), true).unwrap();
    let (mut w, own) = (world(), *keys.address());
    w.sent.paid.recipient = own;
    w.sent.commitment = h.note(&own.pk, w.sent.paid.amount, &note_r(&w.sent.paid.rseed), w.sent.paid.stamp).unwrap();
    let r = Receipt::assemble(&w.sent, Some(&w.record), Some(w.evidence.clone())).unwrap();
    let bytes = r.encode();
    let has = |needle: &[u8]| bytes.windows(needle.len()).any(|x| x == needle);
    // The recipient's opening is in it (the control: the search can find things).
    assert!(has(&w.sent.paid.rseed) && has(&w.sent.commitment) && has(&own.pk));
    // The seed, the store's own copy of it, the spend key and the change output's commitment are not.
    assert!(!has(&entropy[..]) && !has(&store.entropy().unwrap()[..]));
    assert!(!has(keys.spend_key()));
    assert!(!has(&w.sent.change_commitment));
    // And the printed words never carry them.
    let said = wallet::words::receipt_checked("5 AGC", "aa", HEIGHT, "cc", FIRST_LEAF, &["your node (n1)".into()]);
    for text in [wallet::words::RECEIPT_PROVES, wallet::words::RECEIPT_REVEALS, said.as_str()] {
        assert!(!text.contains("seed phrase") && !text.to_lowercase().contains("spending key is"), "{text}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn story_21_26b_two_nodes_that_disagree_are_refused() {
    let (w, r) = receipt();
    // The second node has the leaves in the other order: it finds the commitment one leaf later.
    let mut swapped = w.leaves.clone();
    swapped.swap(2, 3);
    let (a, b) = (node(w.hash, w.leaves.clone()), node(w.hash, swapped));
    let err = check(&r, &[Asked { name: "your node (a)", transport: &a }, Asked { name: "your second node (b)", transport: &b }]).unwrap_err();
    assert_eq!(err, ReceiptError::NodesDisagree { first: "your node (a)".into(), first_leaf: FIRST_LEAF, other: "your second node (b)".into(), other_leaf: FIRST_LEAF + 1 });
    // A second node that lacks the leaf is refused and named.
    let mut missing = w.leaves.clone();
    missing[2] = [0x97; 32];
    let c = node(w.hash, missing);
    assert_eq!(
        check(&r, &[Asked { name: "your node (a)", transport: &a }, Asked { name: "your second node (c)", transport: &c }]).unwrap_err(),
        ReceiptError::LeafMissing { node: "your second node (c)".into() }
    );
    // A second node that cannot answer is refused and named.
    let down = GrpcTransport::scripted(Box::new(|_: &str, _: &[u8]| Err(TransportError::Unreachable("down".into()))));
    assert!(matches!(
        check(&r, &[Asked { name: "your node (a)", transport: &a }, Asked { name: "your second node (d)", transport: &down }]),
        Err(ReceiptError::NodeAnswered { node, .. }) if node == "your second node (d)"
    ));
    // No node at all: nothing was checked, so it is refused. And a height at the end of the range does not overflow.
    assert_eq!(check(&r, &[]).unwrap_err(), ReceiptError::NoNodeAsked);
    let mut top = r.clone();
    top.height = u64::MAX;
    assert!(check(&top, &[Asked { name: "your node (a)", transport: &a }]).is_err());
}

#[test]
fn story_21_26b_evidence_that_says_not_in_block_is_refused_and_a_write_leaves_no_partial_file() {
    let (_, r) = receipt();
    let mut absent = r.clone();
    absent.evidence.listed = evidence::Listed::NotInBlock;
    assert!(matches!(absent.check_local(), Err(ReceiptError::EvidenceDoesNotHold(why)) if why.contains("not in the block")));
    // A file that is there is never written over, and the error names it.
    let file = std::env::temp_dir().join(format!("agc-21-26b-{}.agcreceipt", std::process::id()));
    let _ = std::fs::remove_file(&file);
    wallet::receipt::write(&file, &r).unwrap();
    assert_eq!(Receipt::read(&file).unwrap(), r);
    let err = wallet::receipt::write(&file, &r).unwrap_err().to_string();
    assert!(err.contains(&file.display().to_string()) && err.contains("already exists"), "{err}");
    let _ = std::fs::remove_file(&file);
}

#[test]
fn story_21_26b_the_words_say_whose_word_and_what_a_receipt_does_and_does_not_show() {
    let one = wallet::words::receipt_checked("5 AGC", "aa", HEIGHT, "cc", FIRST_LEAF, &["your node (n1)".into()]);
    assert!(one.contains("the word of your node (n1) alone") && one.contains("does not check proof of work"), "{one}");
    let two = wallet::words::receipt_checked("5 AGC", "aa", HEIGHT, "cc", FIRST_LEAF, &["your node (n1)".into(), "your second node (n2)".into()]);
    assert!(two.contains("your node (n1) and of your second node (n2)"), "{two}");
    assert!(wallet::words::RECEIPT_PROVES.contains("does NOT show who paid"));
    // DW-2263: one output paid twice is one coin with two receipts, so a receipt alone never says that a coin can be spent.
    assert!(wallet::words::RECEIPT_PROVES.contains("does NOT show that the coin can be spent") && wallet::words::RECEIPT_PROVES.contains("scan with your own wallet"));
    assert!(wallet::words::RECEIPT_PROVES.contains("`pk_d`") && wallet::words::RECEIPT_PROVES.contains("NOT covered by the commitment"));
    assert!(one.contains("pk_d") && one.contains("not covered by the commitment"), "{one}");
    assert!(wallet::words::RECEIPT_REVEALS.contains("unlinkable") && wallet::words::RECEIPT_REVEALS.contains("nullifier needs the spending key"));
}

#[test]
fn story_21_26b_the_evidence_kept_in_the_archive_reads_back_as_it_was_written() {
    let w = world();
    let json = wallet::archive::evidence_json(&w.evidence);
    assert_eq!(wallet::receipt::evidence_from_json(&json), Some(w.evidence.clone()));
    // A field changed to not-hex, or removed, reads as no evidence.
    let mut bad = json.clone();
    bad["header"] = serde_json::json!("zz");
    assert_eq!(wallet::receipt::evidence_from_json(&bad), None);
    let mut gone = json.clone();
    gone.as_object_mut().unwrap().remove("listed");
    assert_eq!(wallet::receipt::evidence_from_json(&gone), None);
}
