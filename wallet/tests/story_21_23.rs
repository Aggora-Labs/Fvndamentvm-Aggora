//! Story 21.23 (D-835, D-836; findings T3, T17): two nodes means two, as far as a wallet can tell. `[CANDIDATE]`; nothing clears I-9.
//! WRITTEN in the no-test window of 2026-12-09, never run (owed: an internal planning record (not published)).
//! Run: `cd wallet && cargo test --release --locked --features test-esk --test story_21_23`.
//!
//! The two named tests are red on the tree before this story BY READING: `the_same_node_under_two_spellings_is_not_two_nodes` because `grpc::same_address`
//! (the only sameness there was) trims, lowercases and strips `http://` and nothing else, so `localhost:P` against `127.0.0.1:P` was "two nodes";
//! `a_second_node_is_compared_when_the_first_says_unknown` because `status::check_outbox_with` used the second node's NAME only and `status_cmd` called nothing
//! that compared it, so a second node that served another chain was never heard whatever the first node said of a payment.
use agc_constants::Network;
use std::cell::RefCell;
use std::net::IpAddr;
use wallet::compare::HeaderSource;
use wallet::evidence;
use wallet::grpc::{HeaderPage, HeaderRefusal, HEADER_WINDOW};
use wallet::twonodes::{self, IdentityCheck, IdentitySource, Sameness, TipSource};

const NET: Network = Network::LocalNet;

/// A resolver with a table, and no system resolver (no test touches the network). DNS names are case-insensitive, so the table matches without regard to case, as a real resolver does.
fn table(rows: &'static [(&'static str, &'static [&'static str])]) -> impl Fn(&str, u16) -> std::io::Result<Vec<IpAddr>> {
    move |host, _| match rows.iter().find(|(h, _)| h.eq_ignore_ascii_case(host)) {
        Some((_, ips)) => Ok(ips.iter().map(|i| i.parse().unwrap()).collect()),
        None => Err(std::io::Error::new(std::io::ErrorKind::NotFound, "no such host")),
    }
}

/// Two addresses that are one node however they are spelled: said to be one endpoint, and refused.
#[test]
fn the_same_node_under_two_spellings_is_not_two_nodes() {
    let none = table(&[]);
    for (a, b) in [
        ("localhost:18142", "127.0.0.1:18142"),
        ("LOCALHOST:18142", "http://127.0.0.1:18142/"),
        ("127.0.0.1:18142", "http://127.0.0.1:18142"),
        ("127.0.0.1:18142", "127.1.2.3:18142"), // another loopback IP: one machine, not one endpoint (below)
    ] {
        let got = twonodes::classify_with(a, b, &none).unwrap();
        if b == "127.1.2.3:18142" {
            assert_eq!(got, Sameness::SameMachine, "{a} / {b}");
        } else {
            assert_eq!(got, Sameness::SameEndpoint, "{a} / {b}");
            assert!(twonodes::check_addresses_with(a, b, &none).is_err(), "{a} / {b} is refused");
        }
    }
    // A name and its address: the table says the name is that address.
    let t = table(&[("node.example", &["10.0.0.5"])]);
    assert_eq!(twonodes::classify_with("node.example:1", "10.0.0.5:1", &t).unwrap(), Sameness::SameEndpoint);
    assert_eq!(twonodes::classify_with("Node.Example:1", "http://10.0.0.5:1/", &t).unwrap(), Sameness::SameEndpoint);
    // The IPv4-mapped spelling of an address is that address.
    assert_eq!(twonodes::classify_with("[::ffff:10.0.0.5]:1", "10.0.0.5:1", &none).unwrap(), Sameness::SameEndpoint);
}

/// `localhost` against `127.0.0.1`, other ports: one machine and one operator, said and not refused; two loopback addresses whatever their port.
#[test]
fn story_21_23_two_loopback_addresses_are_one_machine() {
    let none = table(&[]);
    for (a, b) in [("localhost:18142", "127.0.0.1:18143"), ("127.0.0.1:1", "[::1]:2"), ("localhost:1", "localhost:2")] {
        assert_eq!(twonodes::classify_with(a, b, &none).unwrap(), Sameness::SameMachine, "{a} / {b}");
        let said = twonodes::check_addresses_with(a, b, &none).unwrap().expect("a line is said");
        assert!(said.contains("one machine") && said.contains("one operator") && said.contains("independence"), "{said}");
    }
    // Two addresses of one machine that is not loopback: an IP in common, another port.
    let t = table(&[("a.example", &["10.0.0.5", "10.0.0.6"]), ("b.example", &["10.0.0.6"])]);
    assert_eq!(twonodes::classify_with("a.example:1", "b.example:1", &t).unwrap(), Sameness::SameEndpoint, "any overlap is the same node");
    assert_eq!(twonodes::classify_with("a.example:1", "b.example:2", &t).unwrap(), Sameness::SameMachine);
    assert_eq!(twonodes::classify_with("10.0.0.5:1", "10.0.0.9:1", &t).unwrap(), Sameness::Different);
}

/// A name that does not resolve is refused by name, never read as "different"; the resolver is asked for the typed host and nothing else.
#[test]
fn story_21_23_a_name_that_does_not_resolve_is_said_by_name() {
    let asked = RefCell::new(Vec::<String>::new());
    let resolver = |host: &str, _port: u16| -> std::io::Result<Vec<IpAddr>> {
        asked.borrow_mut().push(host.to_string());
        Err(std::io::Error::new(std::io::ErrorKind::NotFound, "no such host"))
    };
    let e = twonodes::classify_with("typo.example:1", "10.0.0.5:1", &resolver).unwrap_err();
    assert!(e.contains("typo.example:1") && e.contains("not read as a different node"), "{e}");
    assert_eq!(*asked.borrow(), vec!["typo.example".to_string()], "only the host the user typed is resolved, `localhost` and literals never");
    twonodes::classify_with("localhost:1", "10.0.0.5:1", &resolver).unwrap();
    assert_eq!(asked.borrow().len(), 1);
}

struct Ident(Result<Vec<u8>, String>);
impl IdentitySource for Ident {
    fn identity(&self) -> Result<Vec<u8>, String> {
        self.0.clone()
    }
}

/// The identity key: the same key is one node (refused), two keys are said to show a misconfiguration only, a key not read is not "different".
#[test]
fn story_21_23_the_identity_key_catches_a_misconfiguration_only() {
    let none = table(&[]);
    let (a, b) = (Ident(Ok(vec![7; 32])), Ident(Ok(vec![7; 32])));
    assert_eq!(twonodes::compare_identity(("a:1", &a), ("b:1", &b)), IdentityCheck::Same);
    let err = twonodes::check_pair(("10.0.0.1:1", &a), ("10.0.0.2:1", &b), &none).unwrap_err();
    assert!(err.contains("same node identity key") && err.contains("a misconfiguration only") && err.contains("one operator can run two keys"), "{err}");
    let c = Ident(Ok(vec![8; 32]));
    let lines = twonodes::check_pair(("10.0.0.1:1", &a), ("10.0.0.2:1", &c), &none).unwrap();
    assert!(lines.iter().any(|l| l.contains("different node identity keys") && l.contains("misconfiguration only")), "{lines:?}");
    assert!(lines.last().unwrap().contains("one operator running two nodes") && lines.last().unwrap().contains("two plaintext links"), "what this cannot show is said");
    let down = Ident(Err("not offered".into()));
    assert!(matches!(twonodes::compare_identity(("a:1", &a), ("b:1", &down)), IdentityCheck::NotCompared(w) if w.contains("b:1")));
    assert!(twonodes::check_pair(("10.0.0.1:1", &a), ("10.0.0.2:1", &down), &none).unwrap().iter().any(|l| l.contains("not compared")));
}

/// The real `Identify` request is empty (it names nothing of this wallet), and the reply's key is read.
#[test]
fn story_21_23_identify_sends_an_empty_request_and_reads_the_key() {
    use std::sync::{Arc, Mutex};
    let seen = Arc::new(Mutex::new(Vec::<(String, Vec<u8>)>::new()));
    let log = seen.clone();
    let t = wallet::grpc::GrpcTransport::scripted(Box::new(move |path, body| {
        log.lock().unwrap().push((path.to_string(), body.to_vec()));
        // NodeIdentity { public_key = 1: 32 bytes of 0x42 }
        let mut reply = vec![0x0A, 32];
        reply.extend([0x42u8; 32]);
        Ok(reply)
    }));
    assert_eq!(t.identify().unwrap(), vec![0x42u8; 32]);
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].0, "/tari.rpc.BaseNode/Identify");
    assert!(seen[0].1.is_empty(), "an empty request");
}

// ---- the second node at a common tip ------------------------------------------------------------------------------------------------------------------

fn header(height: u64, prev: &[u8; 32], stamp: u64, note_root: u8) -> Vec<u8> {
    let mut h = vec![0u8; 2];
    h.extend(height.to_le_bytes());
    h.extend(prev);
    h.extend(stamp.to_le_bytes());
    h.extend([note_root; 32]);
    h.extend([0x33; 32]);
    h.push(2);
    h.extend([0x44; 32]);
    h.extend(0u64.to_le_bytes());
    assert_eq!(h.len(), evidence::STRIPPED_HEADER_BYTES);
    h
}

/// `n` blocks; from `fork` up the note root differs (`true`) or the time does (`false`).
fn chain(n: u64, fork: Option<(u64, bool)>) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    let mut prev = [0u8; 32];
    for height in 1..=n {
        let (root, stamp) = match fork {
            Some((at, true)) if height >= at => (0x99, 1_000 + height),
            Some((at, false)) if height >= at => (0x11, 7_000 + height),
            _ => (0x11, 1_000 + height),
        };
        let bytes = header(height, &prev, stamp, root);
        prev = evidence::read_stripped_header(evidence::network_byte(NET), &bytes).unwrap().hash;
        out.push(bytes);
    }
    out
}

/// A scripted node: serves a chain, says its tip, and records every request it gets.
struct Node {
    chain: Vec<Vec<u8>>,
    log: RefCell<Vec<(u64, u64)>>,
    tip_asked: RefCell<u32>,
}
impl Node {
    fn new(chain: Vec<Vec<u8>>) -> Node {
        Node { chain, log: RefCell::default(), tip_asked: RefCell::default() }
    }
}
impl HeaderSource for Node {
    fn header_range(&self, start: u64, end: u64) -> Result<HeaderPage, HeaderRefusal> {
        self.log.borrow_mut().push((start, end));
        Ok(HeaderPage { max_range: HEADER_WINDOW, headers: (start..end).filter_map(|h| self.chain.get(h as usize - 1).cloned()).collect() })
    }
}
impl TipSource for Node {
    fn tip_height(&self) -> Result<u64, String> {
        *self.tip_asked.borrow_mut() += 1;
        Ok(self.chain.len() as u64)
    }
}

/// **The second named test.** Whatever the first node says of a payment (here: it knows nothing of it, `unknown`), a second node that serves another chain
/// is heard: compared by block hash and note root over whole windows at the common tip, the first difference named with its height. The comparison takes no
/// verdict, so a negative one cannot skip it.
#[test]
fn a_second_node_is_compared_when_the_first_says_unknown() {
    let first = Node::new(chain(600, None));
    let second = Node::new(chain(600, Some((580, true))));
    let lines = twonodes::comparison_lines(("a:1", &first), ("b:2", &second), NET);
    let said = lines.join("\n");
    assert!(said.contains("DIFFER at block 580") && said.contains("note root"), "{said}");
    assert!(said.contains("your node (a:1)") && said.contains("your second node (b:2)"), "whose word each side is: {said}");
    // A node that serves nothing in common is not agreement.
    let empty = Node::new(Vec::new());
    let said = twonodes::comparison_lines(("a:1", &first), ("e:3", &empty), NET).join("\n");
    assert!(said.contains("not agreement") || said.contains("Nothing was compared"), "{said}");
    // The first difference is by hash too.
    let third = Node::new(chain(600, Some((590, false))));
    let said = twonodes::comparison_lines(("a:1", &first), ("c:4", &third), NET).join("\n");
    assert!(said.contains("DIFFER at block 590") && said.contains("block hash"), "{said}");
}

/// Two nodes that agree are said to agree at the COMMON height (the lower tip), and agreement is said not to be proof.
#[test]
fn story_21_23_agreement_is_at_the_common_height_and_is_not_proof() {
    let first = Node::new(chain(600, None));
    let second = Node::new(chain(560, None));
    let c = twonodes::compare_at_common_tip(("a:1", &first), ("b:2", &second), NET).unwrap();
    assert_eq!(c.tips, (600, 560));
    assert_eq!(c.common_height, 560);
    assert!(c.report.first_difference.is_none());
    let said = twonodes::comparison_lines(("a:1", &first), ("b:2", &second), NET).join("\n");
    assert!(said.contains("up to block 560") && said.contains("are not proof"), "{said}");
}

/// **A negative verdict is compared too, and the second node is never sent a payment, a height a payment chose or anything but ranges.** The recorded requests
/// of the scripted second node are two heights each, whole aligned windows inside the range the tips alone give; the bytes of a payment, its id, nullifier and
/// commitment are searched for in everything it received and are not there.
#[test]
fn story_21_23_the_second_node_is_sent_only_ranges_and_never_a_payment() {
    let wire = vec![0xAB; 751];
    let id = evidence::transaction_id(evidence::network_byte(NET), &wire);
    let (nullifier, commitment) = ([0x5Eu8; 32], [0xC0u8; 32]);
    let (first, second) = (Node::new(chain(900, None)), Node::new(chain(900, None)));
    twonodes::comparison_lines(("a:1", &first), ("b:2", &second), NET);
    let (start, end) = twonodes::tip_range(900);
    let log = second.log.borrow();
    assert!(!log.is_empty());
    for (s, e) in log.iter() {
        assert!(*s >= start && *e <= end && (s - 1) % HEADER_WINDOW == 0, "({s}, {e}) is outside the tip range [{start}, {end})");
    }
    let sent: Vec<u8> = log.iter().flat_map(|(s, e)| s.to_le_bytes().into_iter().chain(e.to_le_bytes())).collect();
    for (name, needle) in [("the payment", wire.as_slice()), ("its id", id.as_slice()), ("its nullifier", nullifier.as_slice()), ("its commitment", commitment.as_slice())] {
        assert!(!sent.windows(needle.len()).any(|w| w == needle), "{name} is in what the second node received");
    }
    // The range is a function of the tip: the same for any payment, in any block.
    assert_eq!(twonodes::tip_range(900), twonodes::tip_range(897));
    let (s, e) = twonodes::tip_range(900);
    assert_eq!((s - 1) % HEADER_WINDOW, 0);
    assert_eq!((e - 1) % HEADER_WINDOW, 0);
    assert!(e - s >= 2 * HEADER_WINDOW, "a whole range, not one block");
    // And no request is for one block.
    assert!(log.iter().all(|(s, e)| e - s > 1));
}

/// The scan's second-node line compares the tip, the block hash and the note root at a common height, not only a count and a sum: two nodes that show the
/// same notes but differ in a block are told apart, with the height.
#[test]
fn story_21_23_the_scan_difference_is_found_at_a_common_height() {
    let first = Node::new(chain(300, None));
    let second = Node::new(chain(300, Some((257, true))));
    let said = twonodes::comparison_lines(("a:1", &first), ("b:2", &second), NET).join("\n");
    assert!(said.contains("DIFFER at block 257"), "{said}");
    assert!(said.contains("note root"), "{said}");
    // The scan's own source calls it, after `scan_comparison`, in `scan_cmd`.
    let main = include_str!("../src/main.rs");
    assert!(main.contains("wallet::twonodes::comparison_lines((node, &a), (second, &b), network)"), "scan_cmd compares at a common height");
    assert!(main.contains("wallet::twonodes::comparison_lines((node, &first), (name, t), network)"), "status_cmd compares at every run with a second node");
}

/// What the checks cannot show is written in the docs and in the words.
#[test]
fn story_21_23_what_this_cannot_show_is_written() {
    for text in [wallet::words::TWO_NODES_CANNOT_SHOW, include_str!("../README.md"), include_str!("../../docs/wallet/wallet-ux.md")] {
        assert!(text.contains("one operator running two nodes") || text.contains("one operator with two nodes"), "one operator is named");
        assert!(text.contains("21.24b") && text.contains("21.32"), "the answers are named");
    }
}
