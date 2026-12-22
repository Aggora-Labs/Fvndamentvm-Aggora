//! Story 21.17 (D-835): killing tests for the survivors of the mutation run of `src/evidence.rs` and `src/route.rs` (`wallet/scripts/wallet_mutants.py`; the tests
//! for `submit.rs` are in `tests/submit.rs`, the ones for `reconcile` in `tests/scan.rs`). Every test is named `story_21_17_` and says the mutant it kills.
//!
//! Why this is a file of its own: `evidence::forge_for_test` builds "self-consistent" evidence with THE MODULE'S OWN hash functions, so a mutant of a hash
//! function changes the evidence and the check together and nothing fails. The tests below recompute every hash HERE, from the construction in the module's
//! documentation (a domain-separated Blake2b-256), and hold `check` to the result: a known answer from outside the module.
use blake2b_simd::Params;
use wallet::evidence::{check, Evidence, Listed, MAX_HEADER_BYTES, MAX_IDS};
use wallet::pair_pay::{STATEMENT_LEN, STATEMENT_LEN_2, WIRE_LEN, WIRE_LEN_FIRST, WIRE_LEN_TWO, WIRE_LEN_TWO_FIRST};

const NET: u8 = 0x29;
const DOMAIN: &[u8] = b"com.tari.base_layer.core.blocks";

fn dom(label: &str) -> blake2b_simd::State {
    let label = format!("{label}.n{NET}");
    let mut s = Params::new().hash_length(32).to_state();
    s.update(&((DOMAIN.len() + 4 + label.len()) as u64).to_le_bytes());
    s.update(DOMAIN);
    s.update(b".v0.");
    s.update(label.as_bytes());
    s
}
fn fin(s: blake2b_simd::State) -> [u8; 32] {
    s.finalize().as_bytes().try_into().unwrap()
}
fn plain(d: &[u8]) -> [u8; 32] {
    Params::new().hash_length(32).hash(d).as_bytes().try_into().unwrap()
}
fn tx_id(label: &str, wire: &[u8], at: usize) -> [u8; 32] {
    let mut s = dom(label);
    s.update(&plain(&wire[..at]));
    s.update(&plain(&wire[at..]));
    fin(s)
}
fn two_root(ids: &[u8]) -> [u8; 32] {
    let mut s = dom("agc_body.two_input");
    s.update(&((ids.len() / 32) as u32).to_le_bytes());
    s.update(ids);
    fin(s)
}
fn body_root(e: &Evidence) -> [u8; 32] {
    let mut s = dom("agc_body");
    s.update(&((e.payment_ids.len() / 32) as u32).to_le_bytes());
    if e.coinbase.is_empty() {
        s.update(&[0]);
    } else {
        s.update(&[1]);
        s.update(&e.coinbase);
    }
    s.update(&e.payment_ids);
    s.update(&e.list_roots);
    s.update(&two_root(&e.two_input_ids));
    fin(s)
}
/// A header with `pow` bytes of proof of work, the body root of `e`, and its block hash.
fn with_header(e: &mut Evidence, height: u64, pow: &[u8]) {
    let (prev, note) = ([1u8; 32], [3u8; 32]);
    let root = body_root(e);
    let mut h = Vec::new();
    h.extend_from_slice(&0u16.to_le_bytes());
    h.extend_from_slice(&height.to_le_bytes());
    h.extend_from_slice(&prev);
    h.extend_from_slice(&2u64.to_le_bytes());
    h.extend_from_slice(&note);
    h.extend_from_slice(&root);
    h.push(2);
    let mut encoded = (pow.len() as u32).to_le_bytes().to_vec();
    encoded.extend_from_slice(pow);
    h.extend_from_slice(&encoded);
    h.extend_from_slice(&11u64.to_le_bytes());
    let mut m = dom("agc_block_header.mining");
    m.update(&0u16.to_le_bytes());
    m.update(&height.to_le_bytes());
    m.update(&prev);
    m.update(&2u64.to_le_bytes());
    m.update(&note);
    m.update(&root);
    let mining = fin(m);
    let mut d = dom("agc_block_header.pow_data");
    d.update(&encoded);
    let mut s = dom("agc_block_header");
    s.update(&mining);
    s.update(&[2]);
    s.update(&fin(d));
    s.update(&11u64.to_le_bytes());
    e.block_hash = fin(s);
    e.header = h;
}
fn empty() -> Evidence {
    Evidence { block_hash: [0; 32], header: vec![], payment_ids: vec![], two_input_ids: vec![], coinbase: vec![], list_roots: vec![9; 160], position: 0, listed: Listed::NotInBlock }
}

/// Kills the mutants of `body_root_of` (the payment count, `/` -> `%` and `/` -> `*`), of `two_input_root` (the same) and of `two_input_transaction_id`
/// (`-> Default::default()`), which `forge_for_test` cannot, because it uses the same functions. A block with three one-input and two two-input payments, with
/// and without a coinbase: the evidence checks out, and places a payment in either list.
#[test]
fn story_21_17_evidence_hashes_the_way_the_documentation_says() {
    let one = vec![0x11u8; WIRE_LEN];
    let two = vec![0x22u8; WIRE_LEN_TWO];
    let mine1 = tx_id("agc_transaction", &one, STATEMENT_LEN);
    let mine2 = tx_id("agc_transaction.two_input", &two, STATEMENT_LEN_2);
    for coinbase in [vec![5u8; 64], vec![]] {
        let mut e = empty();
        e.coinbase = coinbase;
        e.payment_ids = [[0xA1u8; 32], mine1, [0xA3u8; 32]].concat();
        e.two_input_ids = [[0xB1u8; 32], mine2].concat();
        with_header(&mut e, 7, &[7, 8, 9]);
        e.listed = Listed::OneInput;
        e.position = 1;
        let c = check(&e, &one, NET).expect("a one-input payment at its place");
        assert!(c.payment_placed && c.body_root_matches_header && c.block_hash_matches_header);
        assert_eq!(c.height, 7);
        e.listed = Listed::TwoInput;
        e.position = 1;
        let c = check(&e, &two, NET).expect("a two-input payment at its place");
        assert!(c.payment_placed);
        // Control: the id one place along is not this payment's.
        e.position = 0;
        assert!(check(&e, &two, NET).unwrap_err().contains("not the id at position 0"));
    }
}

/// Kills `replace * with + in` the constant `MAX_HEADER_BYTES` (64 * 1024 would be 1,088) and `replace > with >= in shape` for the header: a header of 2,000 B is
/// not "over what this wallet believes"; one of exactly the maximum is not either; one byte more is.
#[test]
fn story_21_17_the_header_ceiling_is_sixty_four_kib_and_the_maximum_itself_is_believed() {
    assert_eq!(MAX_HEADER_BYTES, 65_536);
    let wire = vec![0x11u8; WIRE_LEN];
    for (len, over) in [(2_000, false), (MAX_HEADER_BYTES, false), (MAX_HEADER_BYTES + 1, true)] {
        let mut e = empty();
        e.header = vec![0; len];
        let why = check(&e, &wire, NET).unwrap_err();
        assert_eq!(why.contains("this wallet believes"), over, "{len}: {why}");
    }
}

/// Kills `replace % with / in shape` (the two-input ids) and the four boundary mutants of the id count (`>` to `>=` and `==`, `/` to `*` and `%`, in either
/// list): ids in whole 32-byte units, exactly `MAX_IDS` of them believed, one more refused, in each list.
#[test]
fn story_21_17_the_id_lists_are_whole_ids_and_at_most_max_ids() {
    let wire = vec![0x11u8; WIRE_LEN];
    let refused = |e: &Evidence| check(e, &wire, NET).unwrap_err();
    for lens in [(64, 0), (0, 64), (33, 0), (0, 33)] {
        let mut e = empty();
        e.payment_ids = vec![0; lens.0];
        e.two_input_ids = vec![0; lens.1];
        let why = refused(&e);
        assert_eq!(why.contains("whole 32-byte ids"), lens.0 % 32 != 0 || lens.1 % 32 != 0, "{lens:?}: {why}");
        assert!(!why.contains("more payments"), "{lens:?}: {why}");
    }
    assert_eq!(MAX_IDS, (1usize << 25) / WIRE_LEN);
    for two_input in [false, true] {
        for (count, over) in [(MAX_IDS, false), (MAX_IDS + 1, true)] {
            let mut e = empty();
            if two_input { e.two_input_ids = vec![0; count * 32] } else { e.payment_ids = vec![0; count * 32] }
            let why = refused(&e);
            assert_eq!(why.contains("more payments than a block can hold"), over, "two_input={two_input}, {count} ids: {why}");
        }
    }
}

/// Kills `delete ! in check` (the length gate): a wire that is neither payment size is refused by name, and the size of either payment is not.
#[test]
fn story_21_17_a_wire_that_is_no_payment_is_refused_by_its_size() {
    let e = empty();
    let sizes = [WIRE_LEN, WIRE_LEN_FIRST, WIRE_LEN_TWO, WIRE_LEN_TWO_FIRST];
    for len in [0].into_iter().chain(sizes.iter().flat_map(|n| [n - 1, n + 1])) {
        let why = check(&e, &vec![0; len], NET).unwrap_err();
        assert!(why.contains("a payment is") && why.contains(&format!("this is {len}")), "{len}: {why}");
    }
    for len in sizes {
        let why = check(&e, &vec![0; len], NET).unwrap_err();
        assert!(!why.contains("a payment is"), "{len}: {why}");
    }
}

/// Kills `replace < with <= in parse_header` and `replace + with - in parse_header` (the first length gate): the shortest header there is, with no proof of work, is
/// 127 B and is read; no length below it is read, and none panics (an index past the end would).
#[test]
fn story_21_17_the_shortest_header_is_read_and_a_shorter_one_is_refused_without_a_panic() {
    let wire = vec![0x11u8; WIRE_LEN];
    let mut e = empty();
    with_header(&mut e, 7, &[]);
    assert_eq!(e.header.len(), 127);
    assert!(check(&e, &wire, NET).is_ok_and(|c| c.height == 7), "a header with no pow_data");
    let whole = e.header.clone();
    for len in 0..127 {
        e.header = whole[..len].to_vec();
        let why = check(&e, &wire, NET).unwrap_err();
        assert!(why.contains("not the shape of an AGC header"), "{len}: {why}");
    }
}

/// Kills `replace match guard !d.as_os_str().is_empty() with true in outbox_dir` and, in `archive_dir`, the same guard with `true` and with `false`, `delete !`,
/// and `replace archive_dir -> PathBuf with Default::default()`: the outbox and the archive are beside the wallet file, and beside the working directory (`./`) for
/// a wallet file named with no directory.
#[test]
fn story_21_17_the_outbox_and_the_archive_are_beside_the_wallet_file() {
    use std::path::{Path, PathBuf};
    use wallet::route::{archive_dir, outbox_dir};
    assert_eq!(outbox_dir(Path::new("w.agcw")), PathBuf::from("./outbox"));
    assert_eq!(archive_dir(Path::new("w.agcw")), PathBuf::from("./archive"));
    assert_eq!(outbox_dir(Path::new("/a/b/w.agcw")), PathBuf::from("/a/b/outbox"));
    assert_eq!(archive_dir(Path::new("/a/b/w.agcw")), PathBuf::from("/a/b/archive"));
    assert_eq!(archive_dir(Path::new("sub/w.agcw")), PathBuf::from("sub/archive"));
}

/// Kills `replace + with * in forge_for_test` and `replace * with / in forge_for_test`: the helper that the other tests serve evidence from places the payment at
/// the position asked, among filler ids numbered from 1. (A helper that shipped wrong would make every test built on it say less than it seems to.)
#[test]
fn story_21_17_the_forged_evidence_places_the_payment_where_it_was_asked_to() {
    use wallet::evidence::forge_for_test;
    let wire = vec![0x11u8; WIRE_LEN];
    let mine = tx_id("agc_transaction", &wire, STATEMENT_LEN);
    let e = forge_for_test(NET, &wire, 2, 4);
    let ids: Vec<&[u8]> = e.payment_ids.chunks(32).collect();
    assert_eq!(ids, [&[1u8; 32][..], &[2u8; 32][..], &mine[..], &[3u8; 32][..], &[4u8; 32][..]]);
    assert_eq!(e.position, 2);
    let c = check(&e, &wire, NET).expect("the forged evidence holds together");
    assert!(c.payment_placed && c.height == 7);
}

// ------------------------------------------------------------------------------------------------------------------------------------------------------------
// `route.rs` (the files of the outbox and what the wallet's scan records of them).
mod route_files {
    use super::*;
    use std::path::{Path, PathBuf};
    use wallet::hash::Hasher;
    use wallet::inclusion::{Fact, PaymentWatch};
    use wallet::keys::Address;
    use wallet::store::{Kdf, Spend, Store, TreeBlock};

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("agc-s21-17-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }
    fn store(d: &Path) -> Store {
        let addr = Address { pk: [1u8; 32], pk_d: [2u8; 32] };
        Store::create(&d.join("w.agcw"), "pw", Kdf::TESTING, &[7u8; 16], agc_constants::Network::MainNet, &addr, true).unwrap()
    }
    /// A 778-byte payment laid out as `tests/submit.rs` does: a nullifier at 32..64 and two different output commitments at 64..128.
    fn payment() -> Vec<u8> {
        let mut wire = vec![0xAAu8; 32];
        wire.extend_from_slice(&[0x5Cu8; 32]);
        wire.resize(WIRE_LEN, 9);
        wire[96..128].copy_from_slice(&[0x0A; 32]);
        wire
    }
    fn scanned_into_block_one(s: &mut Store, wire: &[u8]) {
        let mut h = Hasher::new().unwrap();
        let mut watch = PaymentWatch::default();
        assert!(watch.add(wire, Path::new("pay.bin")));
        let leaves: [[u8; 32]; 2] = [wire[64..96].try_into().unwrap(), wire[96..128].try_into().unwrap()];
        let listed = [[0x5Cu8; 32]];
        let matches = watch.match_block(0, &leaves, &listed);
        let tree = TreeBlock { hasher: &mut h, first_index: 0, leaves: &leaves, genesis_leaf: None };
        let spends: Vec<Spend> = listed.iter().map(|nf| Spend { commitment: nf.map(|b| !b), nullifier: *nf }).collect();
        s.apply_scanned_block_matching(1, &[1; 32], &[], Some(tree), &spends, &matches, "").unwrap();
    }

    /// Kills `replace record_of_file -> Result<Option<PaymentRecord>, String> with Ok(None)`: a payment file the scan has a record of gives the record; a file that is
    /// no payment gives none.
    #[test]
    fn story_21_17_the_record_of_a_payment_file_is_read_from_the_scan() {
        let d = dir("record");
        let mut s = store(&d);
        let wire = payment();
        let file = d.join("a.agcpay");
        std::fs::write(&file, &wire).unwrap();
        assert_eq!(wallet::route::record_of_file(&s, &file), Ok(None), "the scan has seen nothing yet");
        scanned_into_block_one(&mut s, &wire);
        let rec = wallet::route::record_of_file(&s, &file).unwrap().expect("the scan recorded it");
        assert_eq!((rec.height, rec.fact), (1, Fact::Included { first_leaf: 0 }));
        let small = d.join("b.agcpay");
        std::fs::write(&small, [0u8; 100]).unwrap();
        assert_eq!(wallet::route::record_of_file(&s, &small), Ok(None), "not the size of a payment");
    }

    /// Kills `replace match guard e.kind() == NotFound with true in payment_files`: a missing outbox holds nothing, and an outbox that cannot be read is an error and
    /// not "nothing".
    #[test]
    fn story_21_17_a_missing_outbox_is_empty_and_an_unreadable_one_is_an_error() {
        let d = dir("outbox");
        let s = store(&d);
        assert_eq!(wallet::route::held(&s, &d.join("no-such-outbox")).unwrap().len(), 0);
        let not_a_dir = d.join("outbox-file");
        std::fs::write(&not_a_dir, b"x").unwrap();
        let why = wallet::route::held(&s, &not_a_dir).unwrap_err();
        assert!(why.contains("outbox-file"), "{why}");
    }

    /// Kills `replace || with && in read_payment` (route.rs): a file in `refused/` that is not the size of a payment is not one, and is not listed.
    #[test]
    fn story_21_17_a_file_that_is_not_the_size_of_a_payment_is_not_held() {
        let d = dir("held");
        let s = store(&d);
        let outbox = d.join("outbox");
        std::fs::create_dir_all(outbox.join("refused")).unwrap();
        std::fs::write(outbox.join("refused/junk.agcpay"), [0u8; 100]).unwrap();
        assert_eq!(wallet::route::held(&s, &outbox).unwrap().len(), 0, "a 100-byte file is no payment");
        std::fs::write(outbox.join("refused/real.agcpay"), payment()).unwrap();
        assert_eq!(wallet::route::held(&s, &outbox).unwrap().len(), 1, "control: a payment in refused/ is held");
    }
}

// ------------------------------------------------------------------------------------------------------------------------------------------------------------
// `words.rs`: the sentences the wallet prints. A mutant that replaces a sentence with `String::new()` or `"xyzzy"` survives any test that never reads it, so each sentence
// below is read here: it must say what it was GIVEN (the node, the number, the file) and carry a phrase of its own that the user relies on.
mod sentences {
    use std::path::Path;
    use std::time::Duration;
    use wallet::words::*;

    /// A sentence says every fragment, and is not one of the stand-ins a mutant puts in its place.
    fn says(what: &str, sentence: String, fragments: &[&str]) {
        assert!(!sentence.is_empty() && sentence != "xyzzy", "{what} is empty or a stand-in: {sentence:?}");
        for f in fragments {
            assert!(sentence.contains(f), "{what} does not say {f:?}: {sentence}");
        }
    }

    /// Kills `replace || with && in inert` and the sentence-by-sentence mutants of the plain `-> String` functions below.
    #[test]
    fn story_21_17_a_node_s_text_is_made_inert_for_a_terminal() {
        assert_eq!(inert("a\u{1b}[31mb\u{7f}c\u{9b}d\u{0}é"), "a\\x1b[31mb\\x7fc\\u{9b}d\\x00é");
        assert_eq!(inert("plain ~ text"), "plain ~ text");
        assert_eq!(inert("\u{1f}\u{20}"), "\\x1f ");
    }

    #[test]
    fn story_21_17_the_connection_and_decode_refusals_say_what_they_were_given() {
        says("scheme_refusal", scheme_refusal("ftp"), &["ftp://", "no TLS", "http://HOST:PORT"]);
        assert!(scheme_refusal("a\u{1b}b").contains("\\x1b"), "the user's own text is shown inert");
        says("call_deadline_passed", call_deadline_passed("h:1", Duration::from_secs(5)), &["h:1", "5s", "does not know whether the node received the request"]);
        says("answer_too_large", answer_too_large(4096, "size 9999"), &["4096", "size 9999", "refused"]);
        says("not_host_and_port", not_host_and_port("h:x"), &["h:x", "is not a node address", "65535"]);
        says("same_node_refusal", same_node_refusal("h:1"), &["h:1"]);
        says("node_unreachable", node_unreachable("h:1", "boom"), &["Your node (h:1)", "boom", "stays in the outbox"]);
        // Story 22.11: the sentence for a second node that did not answer about a payment is gone; none is asked (`story_22_11_the_second_node_is_never_asked_a_height_a_payment_chose`).
        says("scanned_from", scanned_from("h:1", 7, 9), &["Scanned 7 block(s)", "your node (h:1)", "block 9"]);
        says("scan_comparison, equal", scan_comparison("a:1", (2, 30), "b:2", (2, 30)), &["a:1", "b:2", "show the same", "2 note(s)", "30 base units"]);
        says("scan_comparison, different", scan_comparison("a:1", (2, 30), "b:2", (3, 40)), &["2 note(s), 30 base units", "3 note(s), 40 base units", "They differ", "keeps your own node's scan"]);
    }

    #[test]
    fn story_21_17_the_notes_held_without_a_path_and_the_rescan_say_what_to_do() {
        says("held_without_path", held_without_path("12 AGC", 3, 64), &["12 AGC in 3 note(s)", "at most 64 notes", "rescan --node HOST:PORT"]);
        says("scan_left_without_path", scan_left_without_path(3, 64), &["at most 64 notes", "3 note(s) are held without one"]);
        says("dust_now_worth_a_fee", dust_now_worth_a_fee(3, 64), &["3 of them", "worth at least a fee", "largest 64 notes"]);
        says("rescan_not_started", rescan_not_started("no disk"), &["Nothing was forgotten", "no disk"]);
        says("wallet_named_like_the_second_copy", wallet_named_like_the_second_copy("copy"), &["ends in .copy", "Rename the wallet file"]);
        says("second_copy_name_taken", second_copy_name_taken("/w/x.copy"), &["/w/x.copy", "would overwrite"]);
        says("spends_not_served", spends_not_served("h:1", 77), &["Your node (h:1)", "block 77", "older node"]);
        says("spends_unread", spends_unread(123), &["blocks up to 123", "rescan --node HOST:PORT"]);
    }

    #[test]
    fn story_21_17_the_record_of_what_was_built_says_where_the_payment_s_file_is() {
        says("sent_not_recorded", sent_not_recorded(&"disk full"), &["disk full", "not written to the outbox and not offered"]);
        says("sent_file, none", sent_file(None), &["found no payment file", "whether its bytes left this device"]);
        says("sent_file, outbox", sent_file(Some(Path::new("/w/outbox/a.agcpay"))), &["File: /w/outbox/a.agcpay, in the outbox", "does not say a node holds it"]);
        says("sent_file, refused", sent_file(Some(Path::new("/w/outbox/refused/a.agcpay"))), &["refused/a.agcpay", "A node refused it", "holds its coin"]);
        says("sent_file, abandoned", sent_file(Some(Path::new("/w/outbox/abandoned/a.agcpay"))), &["abandoned/a.agcpay", "It was let go"]);
        says("sent_file, archive", sent_file(Some(Path::new("/w/archive/a.agcpay"))), &["File: /w/archive/a.agcpay, in the archive."]);
        says("sent_files_unreadable", sent_files_unreadable("denied"), &["could not be read (denied)", "where this payment's file is is not said"]);
        says("sent_files_not_counted", sent_files_not_counted("denied"), &["could not be read (denied)", "has no record here is not said"]);
        says("sent_scan, none", sent_scan(None), &["This wallet's own scan has no record of it", "do not pay again"]);
        says("sent_files_without_record", sent_files_without_record(4), &["4 payment file(s)", "have no record here"]);
    }

    /// Kills `replace sent_entry -> String with String::new()` and `with "xyzzy".into()`: an entry of `sent` says whom, how much and the output's opening.
    #[test]
    fn story_21_17_an_entry_of_sent_says_whom_how_much_and_the_opening() {
        use agc_constants::Network;
        use wallet::keys::Address;
        use wallet::send::Paid;
        use wallet::store::SentRecord;
        let to = Address { pk: [1u8; 32], pk_d: [2u8; 32] };
        let r = SentRecord {
            paid: Paid { recipient: to, amount: 5, rseed: [0xAB; 32], stamp: 9 },
            commitment: [0xCD; 32],
            change_commitment: [0xEF; 32],
            payment: "0123456789abcdef".into(),
            network: Network::LocalNet,
            anchor_height: None,
            anchor_leaves: None,
        };
        let mine = sent_entry(&r, "5 AGC", true);
        says("sent_entry", mine.clone(), &["payment 0123456789abcdef", &"01".repeat(32), &"02".repeat(32), ": 5 AGC", "your own address", &"cd".repeat(32), &"ab".repeat(32), "stamp 9"]);
        assert!(!sent_entry(&r, "5 AGC", false).contains("your own address"));
    }

    #[test]
    fn story_21_17_the_chain_check_says_what_it_read_and_what_it_did_not() {
        says("wrong_genesis", wrong_genesis(agc_constants::Network::MainNet), &["genesis is not", "MainNet", "check --network"]);
        says("tip_from_the_future", tip_from_the_future(10, 99, 60), &["(10)", "99 seconds ahead", "more than the 60 seconds", "Check this device's clock"]);
        says("tip_age, future", tip_age(5, -30), &["block, 5,", "30 s ahead of this device's clock"]);
        says("tip_age, seconds", tip_age(5, 119), &["119 s old"]);
        says("tip_age, minutes", tip_age(5, 120), &["2 min old"]);
        says("tip_age, hours", tip_age(5, 7_200), &["2 h old"]);
        says("tip_age, days", tip_age(5, 172_800), &["2 days old"]);
        says("tip_age_unread", tip_age_unread("h:1", "no header"), &["your node (h:1)", "no header", "could not be read"]);
        says("tip_is_genesis", tip_is_genesis("h:1"), &["Your node (h:1)", "no block above the genesis"]);
        says("headers_pruned_below", headers_pruned_below(40), &["below block 40"]);
        says("chain_not_checked", chain_not_checked("pruned"), &["pruned", "not checked"]);
        says("chain_checked", chain_checked(12), &["12 block(s)", "checked against their headers", "No proof of work is checked"]);
    }

    #[test]
    fn story_21_17_an_offer_s_answer_is_worded_as_the_node_s_and_named() {
        says("offered_accepted", offered_accepted("h:1"), &["Your node (h:1)'s answer: accepted", "pending a block"]);
        says("offered_pending", offered_pending("h:1"), &["Your node (h:1)", "already holds this payment", "Nothing was offered again"]);
        says("offered_included", offered_included("h:1", 8), &["block 8", "already holds this payment"]);
        says("offered_pending_other", offered_pending_other("h:1"), &["a different payment of this coin", "This one was not submitted"]);
        says("offered_included_other", offered_included_other("h:1", 8), &["a different payment of this coin was mined, in block 8", "not submitted"]);
        says("offered_pending_unattributed", offered_pending_unattributed("h:1"), &["did not say whether it is this one", "Nothing was submitted"]);
        says("offered_included_unattributed", offered_included_unattributed("h:1", 8), &["spent in block 8", "did not say whether by this payment"]);
        says("offer_unsettled", offer_unsettled(Path::new("/w/outbox/a.agcpay")), &["does not settle this payment", "agc-wallet submit /w/outbox/a.agcpay --node HOST:PORT"]);
        says("built_not_submitted", built_not_submitted("0.001 AGC", "0.002 AGC", 778), &["fee of 0.001 AGC", "0.002 AGC for the city", "778 bytes", "not submitted"]);
        says("unresolved", unresolved(Path::new("/w/outbox/a.agcpay")), &["Nothing new was built", "/w/outbox/a.agcpay", "do not pay it again"]);
        says("node_reports", node_reports("h:1", "x"), &["Your node (h:1) reports x."]);
    }

    #[test]
    fn story_21_17_what_a_node_says_of_a_city_is_its_claim_and_names_the_way_out() {
        says("city_removed, in force", city_removed("h:1", 7, 30, true), &["Your node (h:1) reports", "removed city 7 at epoch 30", "refuses a payment that names a removed city"]);
        says("city_removed, ahead", city_removed("h:1", 7, 30, false), &["will remove city 7 from epoch 30", "will refuse a payment that names it from then"]);
        says("city_error_removed", city_error_removed(7, 30, true), &["city 7", "Nothing was spent", "Choose another city"]);
        says("city_announced", city_announced("h:1", 7, 40, 1, 3, "why", "WAY"), &["city 7 will be removed at epoch 40, 1 epoch from now", "reason 3", "why", "WAY"]);
        says("city_announced, plural", city_announced("h:1", 7, 40, 2, 3, "why", "WAY"), &["2 epochs from now"]);
        says("send_city_refused", send_city_refused("h:1", 7, 30, true), &["city 7", "Nothing was spent", "--despite-node-claim", "the chain may refuse it"]);
        says("sweep_city_refused", sweep_city_refused("h:1", 7, 30, true), &["Nothing was swept", "drawn at random", "--despite-node-claim"]);
        says("city_claim_set_aside", city_claim_set_aside("h:1", 7, 30, true, "sweep"), &["builds the sweep for city 7 anyway", "--despite-node-claim"]);
        says("default_city_removed", default_city_removed("h:1", 7, 30, true), &["your default city can no longer be used", "Choose another city", "send --despite-node-claim"]);
        says("default_city_not_checked", default_city_not_checked("no node"), &["Could not check this city with the node: no node"]);
        says("spend_city_not_checked", spend_city_not_checked("no node"), &["Could not check this city with the node (no node)"]);
    }

    /// Kills `replace offer_elsewhere -> String with String::new()` / `with "xyzzy".into()`: a refused payment, on `send` or on `submit`, is told it may be offered to
    /// another node, with the file's own path, and that this is safe; except a file that was let go, which is told it is not.
    #[test]
    fn story_21_17_a_refused_payment_is_told_how_to_offer_it_to_another_node() {
        use wallet::route::Place;
        let f = Path::new("/w/outbox/refused/a.agcpay");
        let safe = "agc-wallet submit /w/outbox/refused/a.agcpay --node HOST:PORT`: that is safe, because the nullifier is the same";
        let on_send = refused_on_send("h:1", "RootNotInWindow", f, None, None);
        says("refused_on_send", on_send, &["Your node (h:1) refused this payment: RootNotInWindow", "That is one node's word", safe]);
        for place in [Place::Outbox { unanswered: true }, Place::Outbox { unanswered: false }, Place::Refused, Place::Elsewhere] {
            says("refused_on_submit", refused_on_submit("h:1", "RootNotInWindow", f, place), &["refused this payment: RootNotInWindow", "/w/outbox/refused/a.agcpay", safe]);
        }
        let abandoned = refused_on_submit("h:1", "RootNotInWindow", f, Place::Abandoned);
        says("refused_on_submit, abandoned", abandoned.clone(), &["outbox/abandoned/", "offering these bytes again is not safe"]);
        assert!(!abandoned.contains("that is safe, because the nullifier is the same"), "{abandoned}");
    }

    #[test]
    fn story_21_17_the_files_of_a_payment_are_named_in_what_is_said_of_them() {
        let f = Path::new("/w/outbox/a.agcpay");
        says("no_answer", no_answer("silence", f), &["silence", "/w/outbox/a.agcpay"]);
        says("set_aside_mined", set_aside_mined(f, 55), &["/w/outbox/a.agcpay", "55"]);
        says("not_a_payment", not_a_payment(f, 99), &["/w/outbox/a.agcpay", "99"]);
        says("payment_files_unreadable", payment_files_unreadable("denied"), &["denied"]);
        says("abandon_warning", abandon_warning(f, None), &["/w/outbox/a.agcpay"]);
        says("let_go", let_go(f, None), &["/w/outbox/a.agcpay"]);
        says("receive_depth", receive_depth(100, 103), &["3"]);
        says("archived_state", archived_state("included", Some(9), None), &["9"]);
    }
}

// ------------------------------------------------------------------------------------------------------------------------------------------------------------
// `route.rs`: letting a payment go, the paths of spent notes, the award notes still to sweep.
mod route_state {
    use std::path::PathBuf;
    use wallet::hash::{from_u64, Hasher};
    use wallet::keys::Keys;
    use wallet::note::Note;
    use wallet::route;
    use wallet::store::{Kdf, Store};

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("agc-s21-17b-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// Kills `replace check_abandonable -> Result<(), String> with Ok(())` and `replace || with && in check_abandonable`: only a `.agcpay` REGULAR file directly in this
    /// wallet's outbox (or `refused/`) may be let go.
    #[test]
    fn story_21_17_only_a_payment_file_in_the_outbox_may_be_let_go() {
        let d = dir("abandonable");
        let outbox = d.join("outbox");
        std::fs::create_dir_all(outbox.join("refused")).unwrap();
        std::fs::create_dir_all(d.join("elsewhere")).unwrap();
        let file = |p: PathBuf| {
            std::fs::write(&p, b"x").unwrap();
            p
        };
        assert_eq!(route::check_abandonable(&file(outbox.join("a.agcpay")), &outbox), Ok(()));
        assert_eq!(route::check_abandonable(&file(outbox.join("refused/b.agcpay")), &outbox), Ok(()));
        let why = route::check_abandonable(&file(d.join("elsewhere/c.agcpay")), &outbox).unwrap_err();
        assert!(why.contains("not in an outbox/ directory beside this wallet"), "{why}");
        let why = route::check_abandonable(&file(outbox.join("d.txt")), &outbox).unwrap_err();
        assert!(why.contains("not a payment waiting in the outbox"), "a regular file with another extension: {why}");
        let target = file(outbox.join("e.agcpay"));
        std::os::unix::fs::symlink(&target, outbox.join("link.agcpay")).unwrap();
        let why = route::check_abandonable(&outbox.join("link.agcpay"), &outbox).unwrap_err();
        assert!(why.contains("not a payment waiting in the outbox"), "a symlink with the right extension: {why}");
        let sub = outbox.join("sub");
        std::fs::create_dir_all(&sub).unwrap();
        assert!(route::check_abandonable(&sub, &outbox).is_err());
    }

    /// Kills `replace += with -=` and `replace += with *=` in `move_aside`: a payment let go under a name already kept never overwrites it, and takes the next free
    /// number (`a.1.agcpay`, `a.2.agcpay`). A mutant that never advances would loop for ever, so the test gives it a deadline.
    #[test]
    fn story_21_17_a_payment_let_go_under_a_kept_name_takes_the_next_number() {
        let d = dir("moveaside");
        let outbox = d.join("outbox");
        std::fs::create_dir_all(&outbox).unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let ob = outbox.clone();
        std::thread::spawn(move || {
            let mut kept = Vec::new();
            for round in 0..3u8 {
                let f = ob.join("a.agcpay");
                std::fs::write(&f, [round; 4]).unwrap();
                kept.push(route::abandon(&f, &ob));
            }
            let _ = tx.send(kept);
        });
        let kept = rx.recv_timeout(std::time::Duration::from_secs(20)).expect("let go three times within 20 s");
        let names: Vec<String> = kept.into_iter().map(|r| r.unwrap().file_name().unwrap().to_string_lossy().into_owned()).collect();
        assert_eq!(names, ["a.agcpay", "a.1.agcpay", "a.2.agcpay"]);
        for (name, round) in [("a.agcpay", 0u8), ("a.1.agcpay", 1), ("a.2.agcpay", 2)] {
            assert_eq!(std::fs::read(outbox.join("abandoned").join(name)).unwrap(), [round; 4], "{name} is kept, never overwritten");
        }
    }

    fn world(name: &str) -> (PathBuf, Store, Hasher, Keys, [u8; 16]) {
        let d = dir(name);
        let mut h = Hasher::new().unwrap();
        let (entropy, keys) = Keys::generate(agc_constants::Network::MainNet, &mut h).unwrap();
        let store = Store::create(&d.join("w.agcw"), "pw", Kdf::TESTING, &entropy, agc_constants::Network::MainNet, keys.address(), true).unwrap();
        let mut e = [0u8; 16];
        e.copy_from_slice(&entropy[..16]);
        (d, store, h, keys, e)
    }

    /// Kills `replace drop_spent_paths -> Result<(), RouteError> with Ok(())`: a held note whose spend is recorded keeps no path; the other keeps its path.
    #[test]
    fn story_21_17_a_spent_note_keeps_no_path_and_an_unspent_one_does() {
        let (_d, mut store, mut h, keys, _) = world("paths");
        let pk = keys.address().pk;
        let notes: Vec<Note> = (0..2u64).map(|i| Note { leaf_index: Some(i), ..Note::new(&mut h, pk, 10_000_000_000 + i, from_u64(10 + i), 0).unwrap() }).collect();
        let leaves: Vec<[u8; 32]> = notes.iter().map(|n| n.commitment).collect();
        store.apply_scanned_block_with_tree(&mut h, 1, &[1; 32], &notes, 0, &leaves, None).unwrap();
        store.mark_tree_verified().unwrap();
        let (m0, m1) = (store.membership(&mut h, 0).map(|_| ()), store.membership(&mut h, 1).map(|_| ()));
        assert!(m0.is_ok() && m1.is_ok(), "control: both hold a path: {m0:?} {m1:?}; notes {:?}", store.notes().unwrap().iter().map(|n| n.leaf_index).collect::<Vec<_>>());
        let nf = notes[0].nullifier(&mut h, keys.spend_key()).unwrap();
        store.mark_spent(&nf).unwrap();
        route::drop_spent_paths(&mut store, &mut h, &keys).unwrap();
        assert!(matches!(store.membership(&mut h, 0), Err(wallet::store::StoreError::NoPathForNote(0))), "the spent note's path is dropped");
        assert!(store.membership(&mut h, 1).is_ok(), "the unspent note keeps its path");
    }

    /// Kills `replace hex -> String with String::new()` / `with "xyzzy".into()` in route.rs: an award note whose spend is recorded is no longer to be swept.
    #[test]
    fn story_21_17_a_spent_award_note_is_no_longer_to_be_swept() {
        let (d, mut store, mut h, _keys, _) = world("awards");
        let entropy = store.entropy().unwrap();
        let c = [3u8; 32];
        let network = agc_constants::Network::MainNet;
        let pk = Keys::award_pk(&entropy, network, &c, &mut h).unwrap();
        store.record_award(&c, &pk).unwrap();
        let note = Note { leaf_index: Some(0), ..Note::new(&mut h, pk, 10_000_000_000, from_u64(77), 0).unwrap() };
        store.apply_scanned_block(1, &[1; 32], std::slice::from_ref(&note)).unwrap();
        let outbox = d.join("outbox");
        assert_eq!(route::unspent_award_notes(&store, &mut h, &outbox).unwrap().len(), 1, "control: the award note is to be swept; the store holds {:?} and awards {:?}", store.notes().unwrap().len(), store.awards().unwrap().len());
        let sk = Keys::award_secret(&entropy, network, &c).unwrap();
        let nf = note.nullifier(&mut h, &sk).unwrap();
        store.mark_spent(&nf).unwrap();
        assert_eq!(route::unspent_award_notes(&store, &mut h, &outbox).unwrap().len(), 0, "its spend is recorded: nothing to sweep");
    }
}

// ------------------------------------------------------------------------------------------------------------------------------------------------------------
// `words.rs`: what a payment's line says beside the record, node by node (`settled`, which builds it from `nodes_beside`), and the sentences of a payment with no record.
mod beside_the_record {
    use wallet::evidence::{check, forge_for_test, Listed};
    use wallet::grpc::SpentBy;
    use wallet::inclusion::{Fact, PaymentRecord};
    use wallet::submit::{Confirmation, EvidenceState, Inclusion, NodeClaim, Scanned, Settled};
    use wallet::words::*;

    const H: u64 = 10;
    fn scanned(fact: Fact) -> Scanned {
        let record = PaymentRecord { fact, height: H, block_hash: [0xAB; 32], served_by: "r:1".into(), checked: true };
        Scanned { record, tip: H + 3, unchecked_to: None, needed_depth: 1_440 }
    }
    /// A node that says what the record says.
    fn agreeing(node: &str) -> NodeClaim {
        NodeClaim { node: node.into(), height: Some(H), tip_height: Some(H + 3), block_hash: Some([0xAB; 32]), ..NodeClaim::bare(Inclusion::Included) }
    }
    fn line(fact: Fact, confirmation: Confirmation, claims: Vec<NodeClaim>, silent: Option<&str>) -> String {
        settled(&Settled { confirmation, claims, archived_at: None, scan: Some(scanned(fact)), silent: silent.map(String::from), note: None, asked: true })
    }
    fn not_yet(claims: Vec<NodeClaim>) -> String {
        line(Fact::Included { first_leaf: 1 }, Confirmation::NotYet, claims, None)
    }
    fn evidence_at(height_of_forge: usize) -> EvidenceState {
        // `forge_for_test` makes a block at height 7 whose hash is not the record's.
        let wire = vec![0x11u8; wallet::pair_pay::WIRE_LEN];
        let mut e = forge_for_test(0x29, &wire, height_of_forge, 4);
        e.listed = Listed::OneInput;
        let c = check(&e, &wire, 0x29).unwrap();
        EvidenceState::Consistent(e, c)
    }

    /// Kills the mutants of `nodes_beside` that decide WHAT a node says that the record does not, and of whom: the first node is "Your node", the second "Your second
    /// node"; an included record against "a different payment was mined", a lost one against "a block holds this payment"; another block, no block, a pending one; each
    /// kind of evidence; a node that did not answer.
    #[test]
    fn story_21_17_each_node_is_named_for_what_it_says_that_the_record_does_not() {
        let alone = not_yet(vec![agreeing("a:1")]);
        assert!(!alone.contains("this wallet's own scan decides"), "control: a node that says what the record says has nothing beside it: {alone}");
        assert!(not_yet(vec![NodeClaim { spent_by: SpentBy::Other, ..agreeing("a:1") }]).contains("Your node (a:1) says a different payment of this coin was mined"));
        // Story 22.11 (D-836): a settle rests on ONE node's claim (a second node is never asked about a payment, `settle_asked` refuses two), so the node beside the
        // record is always "Your node", named by its own address, and no line speaks of a second node. (Re-based on the owed run of 2026-12-10: this test was ported
        // by Story 21.17 with a two-claim case that Story 22.11 removed.)
        let other = not_yet(vec![NodeClaim { spent_by: SpentBy::Other, ..agreeing("b:2") }]);
        assert!(other.contains("Your node (b:2) says a different payment of this coin was mined") && !other.contains("second node"), "{other}");
        // A lost record: "a block holds this payment" only for the node that names a block and says THIS payment.
        let lost = |c: NodeClaim| line(Fact::Superseded, Confirmation::NotYet, vec![c], None);
        assert!(lost(NodeClaim { spent_by: SpentBy::This, ..agreeing("a:1") }).contains("says a block holds this payment"));
        assert!(!lost(NodeClaim { spent_by: SpentBy::This, height: None, ..agreeing("a:1") }).contains("says a block holds this payment"), "no block named: not that claim");
        assert!(!lost(NodeClaim { spent_by: SpentBy::Other, ..agreeing("a:1") }).contains("says a block holds this payment"));
        assert!(!not_yet(vec![NodeClaim { spent_by: SpentBy::This, ..agreeing("a:1") }]).contains("says a block holds this payment"), "an included record is not at odds with that");
        // The block it names.
        assert!(not_yet(vec![NodeClaim { height: Some(H + 1), ..agreeing("a:1") }]).contains("names block 11"));
        assert!(!not_yet(vec![agreeing("a:1")]).contains("names block"));
        assert!(not_yet(vec![NodeClaim { height: None, pending: true, ..agreeing("a:1") }]).contains("names no block and reports it pending"));
        let no_block = not_yet(vec![NodeClaim { height: None, ..agreeing("a:1") }]);
        assert!(no_block.contains("names no block for it") && !no_block.contains("reports it pending"), "{no_block}");
        // Its evidence.
        let missing = not_yet(vec![NodeClaim { evidence: EvidenceState::Missing, ..agreeing("a:1") }]);
        assert!(missing.contains("gave no evidence"), "{missing}");
        let failed = not_yet(vec![NodeClaim { evidence: EvidenceState::Failed("bad hash".into()), ..agreeing("a:1") }]);
        assert!(failed.contains("sent evidence that does not check (bad hash)"), "{failed}");
        let wrong = not_yet(vec![NodeClaim { evidence: EvidenceState::Failed(format!("{}x", WRONG_GENESIS_LEAD)), ..agreeing("a:1") }]);
        assert!(wrong.contains("sent evidence of another network"), "{wrong}");
        let other_block = not_yet(vec![NodeClaim { evidence: evidence_at(2), ..agreeing("a:1") }]);
        assert!(other_block.contains("sent evidence for block 7") && other_block.contains("which is not the block this wallet scanned at height 10"), "{other_block}");
        let silent = line(Fact::Included { first_leaf: 1 }, Confirmation::NotYet, vec![agreeing("a:1")], Some("timed out"));
        assert!(silent.contains("Your node (a:1) did not answer (timed out); this wallet's own scan decides."), "{silent}");
    }

    /// Kills the guard mutants on the evidence arms of `nodes_beside` (the block and the hash, `||` and each `!=`): evidence for the record's own block and hash is
    /// "consistent with itself", evidence for another height or another hash is not the record's block.
    #[test]
    fn story_21_17_evidence_for_the_records_own_block_is_said_to_be_the_same_block() {
        // Build evidence whose block is the record's: the header's height is the forge's 7, so the record is placed at 7 with the forged block's hash.
        let EvidenceState::Consistent(e, checked) = evidence_at(2) else { unreachable!() };
        let record_of = |height: u64, hash: [u8; 32]| {
            let record = PaymentRecord { fact: Fact::Included { first_leaf: 1 }, height, block_hash: hash, served_by: "r:1".into(), checked: true };
            Scanned { record, tip: height + 3, unchecked_to: None, needed_depth: 1_440 }
        };
        let say = |scan: Scanned| {
            let c = NodeClaim { node: "a:1".into(), height: Some(scan.record.height), block_hash: Some(scan.record.block_hash), evidence: EvidenceState::Consistent(e.clone(), checked.clone()), ..NodeClaim::bare(Inclusion::Included) };
            settled(&Settled { confirmation: Confirmation::NotYet, claims: vec![c], archived_at: None, scan: Some(scan), silent: None, note: None, asked: true })
        };
        let same = say(record_of(checked.height, e.block_hash));
        assert!(same.contains("sent evidence that names the same block"), "{same}");
        let other_height = say(record_of(checked.height + 1, e.block_hash));
        assert!(other_height.contains("which is not the block this wallet scanned at height 8"), "{other_height}");
        let other_hash = say(record_of(checked.height, [0x42; 32]));
        assert!(other_hash.contains("which is not the block this wallet scanned at height 7"), "{other_hash}");
        let want = format!("({})", e.block_hash[..4].iter().map(|b| format!("{b:02x}")).collect::<String>());
        assert!(other_hash.contains(&want) && other_hash.contains("(42424242)"), "the two hashes are said by their first four bytes: {other_hash}");
    }

    /// Was: kills `replace > with ==, <, >= in settled_by_record` (`s.claims.len() > 1`), the arm that said, for TWO answers, what each node says beside the record.
    /// Story 22.11 (D-836) removed that arm with the second node's question: a held line rests on the wallet's own record and says no node's word beside it. This
    /// test now holds that (re-based on the owed run of 2026-12-10; the name is kept for the mutation runner's lists).
    #[test]
    fn story_21_17_a_held_line_says_what_each_of_two_nodes_says_beside_the_record() {
        let odd = NodeClaim { height: Some(H + 1), ..agreeing("a:1") };
        let held = |claims: Vec<NodeClaim>| line(Fact::Included { first_leaf: 1 }, Confirmation::Held("The nodes were held.".into()), claims, None);
        let one = held(vec![odd]);
        assert!(one.starts_with("The nodes were held.") && one.contains("This wallet's own scan records that"), "{one}");
        assert!(!one.contains("names block") && !one.contains("Your node (a:1)"), "a held line says no node's word beside the record: {one}");
    }

    /// Kills the mutants of `no_record_note` (the arm for a block above the scanned tip, its guard, and the guard on a payment with no block): what the wallet says it did
    /// not scan, what it scanned and found no record in, and what it says when the node named no block.
    #[test]
    fn story_21_17_the_no_record_note_says_whether_the_block_was_scanned() {
        let knows = |scanned: u64| ScanKnows { unchecked: None, spend_seen: None, scanned };
        let at = |h: Option<u64>, pending: bool| NodeClaim { height: h, pending, ..NodeClaim::bare(Inclusion::Included) };
        let scanned_note = no_record_note(&at(Some(10), false), &knows(10)).unwrap();
        assert!(scanned_note.contains("has scanned block 10") && scanned_note.contains("rescan --node HOST:PORT --from 10"), "{scanned_note}");
        let above = no_record_note(&at(Some(10), false), &knows(9)).unwrap();
        assert!(above.contains("has not scanned block 10") && !above.contains("--from"), "{above}");
        let none = no_record_note(&at(None, false), &knows(50)).unwrap();
        assert!(none.contains("either") && none.starts_with("This wallet's own scan has no record of"), "{none}");
        assert_eq!(no_record_note(&at(None, true), &knows(50)), None, "a pending payment with no block: nothing to add");
    }

    /// Kills `replace < with <= in tip_age`: a block 120 s old is "2 min old", and 119 s is "119 s old" (the edges of the ranges).
    #[test]
    fn story_21_17_the_age_of_the_newest_block_changes_unit_at_its_edges() {
        for (age, said) in [(-1, "1 s ahead"), (0, "0 s old"), (119, "119 s old"), (120, "2 min old"), (7_199, "119 min old"), (7_200, "2 h old"), (172_799, "47 h old"), (172_800, "2 days old")] {
            let s = tip_age(5, age);
            assert!(s.contains(said), "{age}: {s}");
        }
    }
}

// ------------------------------------------------------------------------------------------------------------------------------------------------------------
// `words.rs`: a refusal whose file could not move, the files that could not be gone through, and `abandon`'s warning by what the scan recorded.
mod stuck_and_warned {
    use std::path::{Path, PathBuf};
    use wallet::inclusion::{Fact, PaymentRecord};
    use wallet::route::NotMoved;
    use wallet::words::*;

    fn moved(unanswered: bool) -> NotMoved {
        NotMoved { file: PathBuf::from("/w/outbox/a.agcpay"), to: PathBuf::from("/w/outbox/abandoned"), why: "denied".into(), unanswered }
    }

    /// Kills `replace match guard n.unanswered with true / false in refused_on_send`: a file that stayed in the outbox with an unsettled offer is told how a scan lets it
    /// go; one that stayed for another reason is told what a refused payment holds.
    #[test]
    fn story_21_17_a_refused_file_that_did_not_move_is_told_why_it_holds() {
        let f = Path::new("/w/outbox/a.agcpay");
        let unanswered = refused_on_send("h:1", "no", f, None, Some(&moved(true)));
        assert!(unanswered.contains("could not move /w/outbox/a.agcpay to /w/outbox/abandoned (denied)") && unanswered.contains("nothing else is built until it is settled"), "{unanswered}");
        assert!(unanswered.contains("lets it go by itself only where"), "{unanswered}");
        assert!(!unanswered.contains("This wallet holds the coin it spends, and `send` builds nothing"), "{unanswered}");
        let refused = refused_on_send("h:1", "no", f, None, Some(&moved(false)));
        assert!(refused.contains("could not move /w/outbox/a.agcpay") && !refused.contains("nothing else is built until it is settled."), "{refused}");
        assert!(refused.contains("This wallet holds the coin it spends, and `send` builds nothing"), "{refused}");
    }

    /// Kills `replace not_released -> String with String::new()` / `"xyzzy".into()`.
    #[test]
    fn story_21_17_files_that_could_not_be_gone_through_are_said_so() {
        let s = not_released("permission denied");
        assert_eq!(s, "The payment files beside this wallet could not be gone through (permission denied), so whether any can be let go is not said. A payment not moved still holds its coin.");
    }

    /// Kills `replace match guard r.checked with false in abandon_warning`: a CHECKED record of a coin spent by another payment says so; an unchecked one is told to scan.
    #[test]
    fn story_21_17_the_abandon_warning_follows_what_the_scan_recorded() {
        let f = Path::new("/w/outbox/a.agcpay");
        let rec = |fact, checked| PaymentRecord { fact, height: 12, block_hash: [1; 32], served_by: "r:1".into(), checked };
        let beaten = abandon_warning(f, Some(&rec(Fact::Superseded, true)));
        assert!(beaten.contains("records that a different payment spent a coin of /w/outbox/a.agcpay, in block 12"), "{beaten}");
        let unchecked = abandon_warning(f, Some(&rec(Fact::Superseded, false)));
        assert!(unchecked.contains("record about this payment at block 12 that is not yet checked") && !unchecked.contains("a different payment spent a coin"), "{unchecked}");
        let mined = abandon_warning(f, Some(&rec(Fact::Included { first_leaf: 1 }, true)));
        assert!(mined.contains("records /w/outbox/a.agcpay as mined, in block 12"), "{mined}");
    }
}

// ------------------------------------------------------------------------------------------------------------------------------------------------------------
// `words.rs`: the depth of a received payment, whose tip a depth rests on, and what a second node said that the first did not.
mod two_nodes_and_depths {
    use wallet::grpc::SpentBy;
    use wallet::submit::{Inclusion, NodeClaim, PendingIs};
    use wallet::words::*;

    fn node(host: &str, f: impl FnOnce(&mut NodeClaim)) -> NodeClaim {
        let mut c = NodeClaim::bare(Inclusion::NotYet);
        c.node = host.into();
        f(&mut c);
        c
    }

    /// Kills `replace < with ==, >, <= in receive_depth`: shallower than the safe depth it says a reorganisation can still undo it; at the depth and beyond, it is "on your node's word".
    #[test]
    fn story_21_17_a_received_payment_is_deep_at_the_safe_depth_and_not_before() {
        let n = RECEIVE_DEPTH;
        for d in [0, 1, n - 1] {
            let s = receive_depth(100, 100 + d);
            assert!(s.contains("a reorganisation can still undo it") && !s.contains("on your node's word"), "{d}: {s}");
        }
        for d in [n, n + 1, n + 500] {
            let s = receive_depth(100, 100 + d);
            assert!(s.contains("on your node's word") && !s.contains("can still undo"), "{d}: {s}");
        }
        assert!(receive_depth(100, 50).contains("can still undo"), "a tip below the block: depth 0");
    }

    /// Kills `replace < with <= in rests_on` (`mine <= theirs`): where the wallet's tip is the node's, the depth rests on the wallet's own tip; only a node tip BELOW the wallet's is named.
    #[test]
    fn story_21_17_the_depth_rests_on_the_wallets_tip_unless_the_nodes_is_below_it() {
        let at = |mine: u64, theirs: u64| node("a:1", |c| {
            c.inclusion = Inclusion::Included;
            c.height = Some(10);
            c.tip_height = Some(theirs);
            c.scanned_tip = Some(mine);
            c.needed_depth = Some(1_440);
        });
        let equal = not_yet(&at(13, 13));
        assert!(equal.contains("rests on this wallet's scanned tip, block 13") && !equal.contains("which is below"), "{equal}");
        let below = not_yet(&at(15, 13));
        assert!(below.contains("rests on Your node's tip, block 13, alone") || below.contains("which is below this wallet's scanned tip, block 15"), "{below}");
        // A node whose tip IS the block it names (depth 0) is not below it.
        let level = not_yet(&at(10, 10));
        assert!(!level.contains("is below the block it names") && level.contains("has scanned only to block 10, not past block 10"), "{level}");
        let lower = not_yet(&at(10, 9));
        assert!(lower.contains("is below the block it names, so no depth can be counted"), "{lower}");
        let above = not_yet(&at(12, 13));
        assert!(above.contains("rests on this wallet's scanned tip, block 12"), "{above}");
    }

    /// Kills `replace && with || in not_yet_by`: a different payment is "pending a block" only where the node names NO block and says it is pending.
    #[test]
    fn story_21_17_a_different_payment_is_pending_only_where_no_block_is_named() {
        let other = |height, pending| node("a:1", |c| {
            c.spent_by = SpentBy::Other;
            c.height = height;
            c.pending = pending;
        });
        assert!(not_yet_by(&other(None, true), None).contains("holds a different payment of this coin, not this one, pending a block"));
        let mined_no_pending = not_yet_by(&other(None, false), None);
        assert!(!mined_no_pending.contains("pending a block") && mined_no_pending.contains("says a different payment of this coin was mined"), "{mined_no_pending}");
        let mined_pending = not_yet_by(&other(Some(10), true), None);
        assert!(!mined_pending.contains("pending a block") && mined_pending.contains("says a different payment of this coin was mined"), "{mined_pending}");
    }

    /// Kills the guard mutants of `second_view` (the second node's block). (Story 22.11 removed `second_waiting`, which this test also killed the mutants of:
    /// no second node is asked about a payment, so nothing says what it holds; the guard is `story_22_11_the_comparison_sentences_of_two_nodes_are_gone`.)
    #[test]
    fn story_21_17_what_the_second_node_said_is_said_by_what_it_holds() {
        let first = node("a:1", |c| {
            c.pending = true;
            c.pending_is = PendingIs::NotAsked;
        });
        let view = |f: fn(&mut NodeClaim)| not_yet_by(&first, Some(&node("b:2", f)));
        assert!(view(|c| c.height = Some(10)).contains("Your second node (b:2) says a block holds a payment of this coin."));
        assert!(view(|c| c.height = None).contains("Your second node (b:2) does not hold it."));
        assert!(view(|c| {
            c.pending = true;
            c.pending_is = PendingIs::This;
        })
        .contains("Your second node (b:2) also holds it."));
    }

    /// Story 22.11 (replaces `story_21_17_the_second_nodes_evidence_is_said_by_how_it_failed` and the `second_waiting` half of the test above, whose subjects
    /// are removed): the sentences that compared two nodes' answers about a payment are gone from `words.rs`, so nothing can say "confirmed by two nodes" or a
    /// second node's evidence failed over a payment it was never asked about.
    #[test]
    fn story_22_11_the_comparison_sentences_of_two_nodes_are_gone() {
        let words = include_str!("../src/words.rs");
        for gone in ["pub fn second_waiting", "pub fn second_evidence", "pub fn second_unreachable", "pub fn disagree", "pub fn two_nodes_not_both_decided", "pub fn two_nodes_not_the_record"] {
            assert!(!words.contains(gone), "{gone} is back");
        }
        assert!(!words.contains("\"confirmed by two nodes ("), "a Paid line or a settled line says two nodes confirmed a payment");
    }
}
