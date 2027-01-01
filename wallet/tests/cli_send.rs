//! Story 3.7 (T4, DW-233): the REAL `agc-wallet` binary against a stub node, pinning `send`'s exit status and messages end to end: sent, refused (verbatim),
//! unreachable (the file kept), no city (refused before anything), and the already-pending retry. Run: `cargo test --release --test cli_send` (from `wallet/`).
//!
//! The stub node is a gRPC server (tonic, on a loopback port) that serves a chain of public notes paid to the wallet with the correct note root, so the
//! binary's scan builds and checks its own tree, builds a REAL pair-key payment (1,551 B: the CLI always makes a first payment, which carries the 800 B handshake) from its own path with the pinned prover (the assets `tests/common` makes), writes it
//! to `outbox/` beside the wallet file and offers it. The stub records every method it was asked for. The node's real behaviour (acceptance, a block carrying the
//! payment) is `agc_node`'s `agc_payment_e2e`, which runs the same library against a live node.
mod common;
#[path = "common/stub.rs"]
mod stub;

use prost::Message;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use stub::*;
use agc_constants::Network;
use wallet::hash::{from_u64, Field, Hasher};
use wallet::inclusion::PaymentWatch;
use wallet::keys::{Address, Keys};
use wallet::note::Note;
use wallet::send::Paid;
use wallet::store::{Kdf, SentRecord, Spend, Store, StoreError, TreeBlock};
use wallet::submit::Confirmation;

const COIN: u64 = 1_000_000_000;

// ---- the chain: `HEIGHT` blocks, each one public note of 1,000 coins paid to the wallet (one leaf a block) -----------------------------

const HEIGHT: u64 = 12;

struct Chain {
    notes: Vec<Note>,
    hashes: Vec<Field>,
    root: Field,
}

fn chain_for(pk: &Field) -> Chain {
    chain_with(HEIGHT, |_| *pk)
}

/// `height` blocks, one public note each, the note of block `i + 1` paid to `pk_of(i)`.
fn chain_with(height: u64, pk_of: impl Fn(u64) -> Field) -> Chain {
    let mut h = Hasher::new().unwrap();
    let notes: Vec<Note> = (0..height)
        .map(|i| {
            let n = Note::new(&mut h, pk_of(i), 1_000 * COIN, from_u64(500 + i), 0).unwrap();
            Note { leaf_index: Some(i + 1), ..n }
        })
        .collect();
    let hashes: Vec<Field> = (1..=height).map(|k| h.sponge(&[from_u64(0xB10C), from_u64(k)]).unwrap()).collect();
    // Story 16.38: leaf 0 is LocalNet's first leaf (every call here sends with `--network local`), so block `k`'s note is leaf `k`.
    let leaves: Vec<Field> = std::iter::once(agc_constants::agc_network_leaf(agc_constants::Network::LocalNet)).chain(notes.iter().map(|n| n.commitment)).collect();
    let root = hand_root(&mut h, &leaves);
    Chain { notes, hashes, root }
}

#[derive(Clone, Copy)]
enum Submit {
    Accept,
    Refuse(&'static str),
    Down,
}

struct Node {
    log: Arc<Mutex<Vec<String>>>,
    /// The payment status the node reports: 0 unknown, 1 pending, 2 included.
    state: i32,
    submit: Submit,
}

/// An honest node: what it says is pending or in a block, it says is THIS payment (`spent_by` 1, `pending_is` 1).
fn node(chain: Chain, n: Node) -> (String, Arc<Mutex<Vec<String>>>) {
    node_saying(chain, n, 1, 1)
}

/// [`node`] that says `spent_by` of a payment in a block and `pending_is` of a pending one (0: it does not say; 2: a different payment).
fn node_saying(chain: Chain, n: Node, spent_by: i32, pending_is: i32) -> (String, Arc<Mutex<Vec<String>>>) {
    let log = n.log.clone();
    (serve(handler_saying(chain, n, spent_by, pending_is)), log)
}

/// The methods [`node_saying`] answers.
fn handler_saying(chain: Chain, n: Node, spent_by: i32, pending_is: i32) -> Handler {
    let handler: Handler = Arc::new(move |name: &str, bytes: &[u8]| {
        let height = chain.notes.len() as u64;
        n.log.lock().unwrap().push(name.to_string());
        let hash_at = |height: u64| if height == 0 { wallet::chain::genesis_id(agc_constants::Network::LocalNet).to_vec() } else { chain.hashes[height as usize - 1].to_vec() };
        let tip_hash = hash_at(height);
        match name {
            "GetAgcPublicNotes" => {
                let r = PubReq::decode(bytes).unwrap();
                let blocks = (r.start..r.end.min(height + 1))
                    .map(|k| {
                        let note = &chain.notes[(k - 1) as usize];
                        PubBlock {
                            height: k,
                            hash: hash_at(k),
                            prev_hash: hash_at(k - 1),
                            epoch: wallet::view::epoch_of_height(agc_constants::Network::LocalNet, k),
                            first_index: k,
                            output_count: 1,
                            notes: vec![PubNote {
                                leaf_index: k,
                                pk: note.pk.to_vec(),
                                amount: note.amount,
                                r: note.r.to_vec(),
                                stamp: note.stamp,
                                commitment: note.commitment.to_vec(),
                                tag_field: vec![0; 32],
                            }],
                        }
                    })
                    .collect();
                Ok(PubResp { tip_height: height, tip_hash, max_range: 128, blocks, tip_note_root: chain.root.to_vec() }.encode_to_vec())
            },
            "GetAgcEncryptedOutputs" => {
                let r = PubReq::decode(bytes).unwrap();
                let end = r.end.min(height + 1);
                let blocks: Vec<EncBlock> = (r.start..end).map(|k| EncBlock { height: k, hash: hash_at(k), first_index: k, output_count: 1, ..Default::default() }).collect();
                let next = r.start + blocks.len() as u64;
                Ok(EncResp { tip_height: height, tip_hash, max_range: 32, max_outputs: 1 << 20, blocks, next_height: next }.encode_to_vec())
            },
            "GetAgcPaymentStatus" => Ok(StatusResp {
                state: n.state,
                included_height: if n.state == 2 { 9 } else { 0 },
                tip_height: height,
                safe_depth: 1_440,
                spent_by: if n.state == 2 { spent_by } else { 0 },
                pending_is: if n.state == 1 { pending_is } else { 0 },
            }
            .encode_to_vec()),
            "SubmitAgcPayment" => match n.submit {
                Submit::Accept => Ok(Vec::new()),
                Submit::Refuse(why) => Err(tonic::Status::invalid_argument(why)),
                Submit::Down => Err(tonic::Status::unavailable("the node is shutting down")),
            },
            // `GetAgcTerm` and anything else: an older node's answer, which the CLI reports as "could not check" and goes on.
            other => Err(tonic::Status::unimplemented(format!("{other} is not served by this stub"))),
        }
    });
    handler
}

// ---- the binary -----------------------------------------------------------------------------------------------------------------

struct Wallet {
    path: PathBuf,
    addr: wallet::keys::Address,
    /// The address a payer types (the pair address, about 1,160 characters: D-848).
    pair: wallet::pair::PairAddress,
}

fn wallet(name: &str, default_city: Option<u32>) -> Wallet {
    wallet_on(agc_constants::Network::LocalNet, name, default_city)
}

/// D-902: a wallet file is for one network.
fn wallet_on(network: agc_constants::Network, name: &str, default_city: Option<u32>) -> Wallet {
    let mut h = Hasher::new().unwrap();
    let (entropy, keys) = Keys::generate(network, &mut h).unwrap();
    let d = std::env::temp_dir().join(format!("agc-cli-send-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let path = d.join("w.agcw");
    let mut s = Store::create(&path, "pw", Kdf::TESTING, &entropy, network, keys.address(), true).unwrap();
    if let Some(c) = default_city {
        s.set_default_city(c).unwrap();
    }
    Wallet { path, addr: *keys.address(), pair: keys.pair_address().clone() }
}

fn cli(w: &Wallet, args: &[&str]) -> (bool, String, String) {
    cli_input(w, args, "pw\n")
}

/// [`cli`] with the lines the command reads from standard input.
fn cli_input(w: &Wallet, args: &[&str], input: &str) -> (bool, String, String) {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let mut c = Command::new(env!("CARGO_BIN_EXE_agc-wallet"))
        .args(["--wallet", w.path.to_str().unwrap(), "--passphrase-stdin"])
        .args(args)
        .env("AGC_PLONK_DIR", common::assets())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let _ = c.stdin.take().unwrap().write_all(input.as_bytes());
    let o = c.wait_with_output().unwrap();
    (o.status.success(), String::from_utf8_lossy(&o.stdout).into(), String::from_utf8_lossy(&o.stderr).into())
}

fn outbox(w: &Wallet) -> Vec<PathBuf> {
    let dir = w.path.parent().unwrap().join("outbox");
    let mut v: Vec<PathBuf> = std::fs::read_dir(&dir)
        .map(|r| r.map(|e| e.unwrap().path()).filter(|p| p.is_file() && p.extension().is_some_and(|x| x == "agcpay")).collect())
        .unwrap_or_default();
    v.sort();
    v
}

fn send_args<'a>(to: &'a str, node: &'a str) -> Vec<&'a str> {
    vec!["send", "--to", to, "--amount", "100000000000", "--node", node, "--network", "local"]
}

fn count(log: &Arc<Mutex<Vec<String>>>, name: &str) -> usize {
    log.lock().unwrap().iter().filter(|n| *n == name).count()
}

/// ⭐ **Sent (exit status 0).** The binary scans, keeps its own tree (and says it matches the node's), builds a 1,551 B first payment (751 B plus the 800 B handshake) from its own path, writes it to `outbox/`,
/// asks the node where it is, offers it and prints the node's answer and the file's place.
#[test]
fn send_scans_builds_from_its_own_tree_writes_the_outbox_and_reports_the_nodes_answer() {
    let w = wallet("sent", Some(6));
    let (addr, log) = node(chain_for(&w.addr.pk), Node { log: Default::default(), state: 0, submit: Submit::Accept });
    let to = w.pair.to_text(agc_constants::Network::LocalNet);
    let (ok, out, err) = cli(&w, &send_args(&to, &addr));
    assert!(ok, "exit status 0 expected\nstdout: {out}\nstderr: {err}");
    assert!(out.contains(&format!("Your node ({addr})'s answer: accepted")), "{out}");
    let files = outbox(&w);
    assert_eq!(files.len(), 1, "one payment in the outbox: {files:?}");
    assert_eq!(common::plain_payment(&files[0]).len(), 1_551, "the 1,551 B first payment (the wire inside the sealed file, Story 22.14): the CLI always starts with a fresh pair state (Story 24.7b persists it)");
    assert!(out.contains(&format!("kept at {}", files[0].display())), "it says where the file is: {out}");
    assert!(out.contains("You own") && out.contains("this routes"), "the preview: {out}");
    assert!(out.contains("1551 bytes"), "{out}");
    let seen = log.lock().unwrap().clone();
    assert_eq!(seen.iter().filter(|n| *n == "SubmitAgcPayment").count(), 1);
    let (st, su) = (seen.iter().position(|n| n == "GetAgcPaymentStatus").unwrap(), seen.iter().position(|n| n == "SubmitAgcPayment").unwrap());
    assert!(st < su, "the node is asked where the payment is BEFORE it is offered: {seen:?}");
    assert!(!seen.iter().any(|n| n.contains("Counter")), "no request names a city or a note: {seen:?}");
    // The wallet's own tree was kept, saved and agrees with the node's.
    let s = Store::open(&w.path, "pw").unwrap();
    assert_eq!((s.last_scanned_height(), s.tree_verified_height()), (HEIGHT, Some(HEIGHT)));
    assert_eq!(s.notes().unwrap().len(), HEIGHT as usize);
    drop(s); // Story 18.5: one process holds a store at a time
    // The wallet's `scan` command on its own: nothing new, still agrees, and the words say so.
    let (ok, out, err) = cli(&w, &["scan", "--node", &addr, "--network", "local"]);
    assert!(ok && out.contains("note tree matches that node's"), "{out} {err}");
}

/// ⭐ **Refused: the node's reason, verbatim, a failing exit, the file kept.**
#[test]
fn a_refusal_is_the_nodes_reason_verbatim_and_the_payment_stays_in_the_outbox() {
    let w = wallet("refused", Some(6));
    let (addr, log) = node(chain_for(&w.addr.pk), Node { log: Default::default(), state: 0, submit: Submit::Refuse("NullifierAlreadySpent") });
    let (ok, out, err) = cli(&w, &send_args(&w.pair.to_text(agc_constants::Network::LocalNet), &addr));
    assert!(!ok, "{out} {err}");
    assert!(err.contains(&format!("Your node ({addr}) refused this payment: NullifierAlreadySpent.")), "verbatim: {err}");
    assert!(!err.contains("Nothing was spent"), "one node's word does not show that (Story 21.10): {err}");
    // The payment is KEPT, in `outbox/refused/`, where it still holds its note (Story 21.10).
    assert!(outbox(&w).is_empty());
    let files: Vec<PathBuf> = std::fs::read_dir(refused_dir(&w)).unwrap().map(|e| e.unwrap().path()).collect();
    assert_eq!(files.len(), 1);
    assert!(err.contains(&format!("kept at {}", files[0].display())), "{err}");
    assert_eq!(count(&log, "SubmitAgcPayment"), 1);
}

/// ⭐ **Unreachable: a node that cannot take the payment leaves it on disk, says so, and says how to offer it again.**
#[test]
fn an_unreachable_node_leaves_the_payment_on_disk_and_says_how_to_offer_it_again() {
    let w = wallet("down", Some(6));
    let (addr, _) = node(chain_for(&w.addr.pk), Node { log: Default::default(), state: 0, submit: Submit::Down });
    let (ok, out, err) = cli(&w, &send_args(&w.pair.to_text(agc_constants::Network::LocalNet), &addr));
    assert!(!ok, "{out} {err}");
    assert!(err.contains("The AGC node did not answer") && err.contains("may already be in the network") && !err.contains("Nothing was spent"), "{err}");
    let files = outbox(&w);
    assert_eq!(files.len(), 1, "the file is kept");
    assert!(err.contains(&format!("agc-wallet submit {}", files[0].display())), "{err}");
    // A node that is not there at all fails the scan, before anything is built: no outbox.
    let w2 = wallet("dead", Some(6));
    let dead = {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap().to_string()
    };
    let (ok, _, err) = cli(&w2, &send_args(&w2.pair.to_text(agc_constants::Network::LocalNet), &dead));
    assert!(!ok && err.contains("Nothing was sent") && err.contains("could not be scanned"), "{err}");
    assert!(outbox(&w2).is_empty());
}

/// ⭐ **No city: refused before anything** (D-49, DW-222): no request reaches the node and no file is written.
#[test]
fn no_city_is_refused_before_the_node_is_asked_anything() {
    let w = wallet("nocity", None);
    let (addr, log) = node(chain_for(&w.addr.pk), Node { log: Default::default(), state: 0, submit: Submit::Accept });
    let (ok, out, err) = cli(&w, &send_args(&w.pair.to_text(agc_constants::Network::LocalNet), &addr));
    assert!(!ok && !err.is_empty(), "{out} {err}");
    assert!(err.to_lowercase().contains("city"), "{err}");
    assert!(log.lock().unwrap().is_empty(), "nothing was asked of the node: {:?}", log.lock().unwrap());
    assert!(outbox(&w).is_empty());
    // And `send` without a node says what it needs, after the city is settled, having sent nothing.
    let w = wallet("nonode", Some(6));
    let (ok, _, err) = cli(&w, &["send", "--to", &w.pair.to_text(agc_constants::Network::LocalNet), "--amount", "5", "--network", "local"]);
    assert!(!ok && err.contains("Nothing was sent") && err.contains("--node"), "{err}");
}

/// ⭐ **The already-pending retry (DW-268):** a payment file in the outbox that the node already holds is reported as held and is NOT offered again.
#[test]
fn a_retry_of_a_payment_the_node_already_holds_is_reported_pending_and_not_offered_again() {
    let w = wallet("retry", Some(6));
    let (addr, log) = node(chain_for(&w.addr.pk), Node { log: Default::default(), state: 0, submit: Submit::Down });
    let (ok, _, _) = cli(&w, &send_args(&w.pair.to_text(agc_constants::Network::LocalNet), &addr));
    assert!(!ok, "the first offer never got an answer");
    let files = outbox(&w);
    assert_eq!(files.len(), 1);
    // The node, meanwhile, pooled it: another stub that reports it pending and would answer a second submit with the conflict.
    let (addr2, log2) = node(chain_for(&w.addr.pk), Node { log: Default::default(), state: 1, submit: Submit::Refuse("NullifierConflict") });
    let (ok, out, err) = cli(&w, &["submit", files[0].to_str().unwrap(), "--node", &addr2]);
    assert!(ok, "{out} {err}");
    assert!(out.contains("already holds this payment, pending a block") && out.contains("Nothing was offered again"), "{out}");
    assert!(!err.contains("NullifierConflict") && !out.contains("NullifierConflict"));
    assert_eq!(count(&log2, "SubmitAgcPayment"), 0, "never offered again: {:?}", log2.lock().unwrap());
    assert_eq!(count(&log, "SubmitAgcPayment"), 1);
    assert!(files[0].exists(), "and the file is untouched");
    // A node whose chain already holds it says so too.
    let (addr3, _) = node(chain_for(&w.addr.pk), Node { log: Default::default(), state: 2, submit: Submit::Down });
    let (ok, out, _) = cli(&w, &["submit", files[0].to_str().unwrap(), "--node", &addr3]);
    assert!(ok && out.contains("already holds this payment, in block 9"), "{out}");
    // Story 21.3: a node that says the coin was spent and does not say by which payment is never said to hold this one.
    let (silent, silent_log) = node_saying(chain_for(&w.addr.pk), Node { log: Default::default(), state: 2, submit: Submit::Down }, 0, 0);
    let (ok, out, err) = cli(&w, &["submit", files[0].to_str().unwrap(), "--node", &silent]);
    assert!(ok, "{out} {err}");
    assert!(out.contains("says this coin was spent in block 9, and did not say whether by this payment. Nothing was submitted.") && !out.contains("holds this payment"), "{out}");
    assert_eq!(count(&silent_log, "SubmitAgcPayment"), 0);
    assert!(!wallet::route::is_unanswered(&files[0]) && !out.contains("does not settle this payment"), "an unmarked file is not said to block anything: {out}");
    // A second `send` of the same wallet does not pick the note whose payment is in the outbox: it takes another of the twelve.
    let (addr4, _) = node(chain_for(&w.addr.pk), Node { log: Default::default(), state: 0, submit: Submit::Accept });
    let (ok, out, err) = cli(&w, &send_args(&w.pair.to_text(agc_constants::Network::LocalNet), &addr4));
    assert!(ok, "{out} {err}");
    assert!(out.contains("owed to the city, in a payment of") && !out.contains("it was not submitted") && !out.contains("Nothing was submitted"), "{out}");
    let after = outbox(&w);
    assert_eq!(after.len(), 2, "two different payments, so two different notes");
    let nf = |p: &Path| common::plain_payment(p)[32..64].to_vec();
    assert_ne!(nf(&after[0]), nf(&after[1]));
}

fn refused_dir(w: &Wallet) -> PathBuf {
    w.path.parent().unwrap().join("outbox").join("refused")
}

/// ⭐ **A refused payment keeps its note held, as an unreachable node's does (Story 21.10, D-835: a refusal is one node's word).** The node refuses: the file
/// moves to `outbox/refused/` (kept, and the message says where), `pending_nullifiers` still holds its note, and the next `send` builds nothing, with a node or
/// without one, until the payment is let go (decision d); then it builds. After an unreachable node the file stays in `outbox/` and nothing else is built until
/// it is settled. (Until Story 21.10 this test held the opposite for a refusal: the note was freed and chosen again.)
#[test]
fn a_refused_payment_is_moved_aside_and_keeps_its_note_held_as_an_unreachable_one_does() {
    let w = wallet("refused-holds", Some(6));
    let (refuse, _) = node(chain_for(&w.addr.pk), Node { log: Default::default(), state: 0, submit: Submit::Refuse("RootNotInWindow") });
    let (ok, _, err) = cli(&w, &send_args(&w.pair.to_text(agc_constants::Network::LocalNet), &refuse));
    assert!(!ok);
    assert!(outbox(&w).is_empty(), "nothing waits in the outbox itself");
    let moved: Vec<_> = std::fs::read_dir(refused_dir(&w)).unwrap().map(|e| e.unwrap().path()).collect();
    assert_eq!(moved.len(), 1, "the refused payment is kept");
    assert!(err.contains(&format!("kept at {}", moved[0].display())) && err.contains("RootNotInWindow"), "{err}");
    let nf = |p: &Path| common::plain_payment(p)[32..64].to_vec();
    let refused_nf = nf(&moved[0]);
    let held: Vec<Vec<u8>> = wallet::route::pending_nullifiers(&w.path.parent().unwrap().join("outbox"), Some(&wallet_key(&w.path))).unwrap().iter().map(|n| n.to_vec()).collect();
    assert_eq!(held, vec![refused_nf.clone()], "its note is still held");
    let to = w.pair.to_text(agc_constants::Network::LocalNet);
    let (accept, accept_log) = node(chain_for(&w.addr.pk), Node { log: Default::default(), state: 0, submit: Submit::Accept });
    let records = records_of(&w.path);
    // With a node, and without one: nothing is built, written, recorded or offered, and the file is named with the ways on.
    for args in [send_args(&to, &accept), vec!["send", "--to", &to, "--amount", "100000000000", "--network", "local"]] {
        let (ok, out, err) = cli(&w, &args);
        assert!(!ok, "{args:?}: {out} {err}");
        assert!(err.contains("Nothing new was built: a payment a node refused is still held") && err.contains(&moved[0].display().to_string()), "{err}");
        assert!(err.contains("agc-wallet submit") && err.contains("agc-wallet abandon") && err.contains("could pay twice"), "{err}");
        assert!(outbox(&w).is_empty() && records_of(&w.path) == records, "{args:?}");
    }
    assert_eq!(count(&accept_log, "SubmitAgcPayment") + count(&accept_log, "GetAgcPaymentStatus"), 0, "no payment byte reached the node");
    // Let go on the user's word: `send` builds.
    wallet::route::abandon(&moved[0], &wallet::route::outbox_dir(&w.path)).unwrap();
    let (ok, out, err) = cli(&w, &send_args(&to, &accept));
    assert!(ok, "{out} {err}");
    assert_eq!(outbox(&w).len(), 1);
    // Unreachable: the file stays and pins its note.
    let w = wallet("down-pins", Some(6));
    let (down, _) = node(chain_for(&w.addr.pk), Node { log: Default::default(), state: 0, submit: Submit::Down });
    let (ok, _, _) = cli(&w, &send_args(&w.pair.to_text(agc_constants::Network::LocalNet), &down));
    assert!(!ok && outbox(&w).len() == 1 && !refused_dir(&w).exists());
    let first_file = outbox(&w)[0].clone();
    let first = nf(&first_file);
    // Story 18.3: a second send is REFUSED, builds nothing, and names the file and the way to offer the same bytes again.
    let (ok, out, err) = cli(&w, &send_args(&w.pair.to_text(agc_constants::Network::LocalNet), &accept));
    assert!(!ok, "{out} {err}");
    assert!(err.contains(&first_file.display().to_string()) && err.contains("agc-wallet submit") && !err.contains("Nothing was spent"), "{err}");
    let all: Vec<Vec<u8>> = outbox(&w).iter().map(|p| nf(p)).collect();
    assert_eq!(all, vec![first.clone()], "no second payment was built");
    // A retry against a node that already holds it reports it held (status first, no second submit) and settles it.
    let (holds, log) = node(chain_for(&w.addr.pk), Node { log: Default::default(), state: 1, submit: Submit::Refuse("NullifierConflict") });
    let (ok, out, err) = cli(&w, &["submit", first_file.to_str().unwrap(), "--node", &holds]);
    assert!(ok && out.contains("already holds this payment"), "{out} {err}");
    assert_eq!(count(&log, "SubmitAgcPayment"), 0);
    // Settled: the next send builds a payment of another note.
    let (ok, out, err) = cli(&w, &send_args(&w.pair.to_text(agc_constants::Network::LocalNet), &accept));
    assert!(ok, "{out} {err}");
    // An accepted send leaves no unanswered marker (else every later send would be refused).
    let leftover = std::fs::read_dir(w.path.parent().unwrap().join("outbox")).unwrap().filter(|e| e.as_ref().unwrap().path().extension().is_some_and(|x| x == "unanswered")).count();
    assert_eq!(leftover, 0, "an accepted send clears its marker");
    let (ok, out, err) = cli(&w, &send_args(&w.pair.to_text(agc_constants::Network::LocalNet), &accept));
    assert!(ok, "a third send after accepted ones is not blocked: {out} {err}");
    let all: Vec<Vec<u8>> = outbox(&w).iter().map(|p| nf(p)).collect();
    assert_eq!(all.len(), 3);
    assert!(all.iter().any(|n| *n == first) && all[0] != all[1]);
}

/// ⭐ **Story 21.3 on the `send` path, with Story 18.3's guard:** a fresh payment whose coin the node says another payment holds (or holds without saying
/// which) is not submitted, nothing is said to be routed, and it stays unresolved: the next `send` builds nothing. Control: the same bytes offered to a
/// node that says it holds THESE bytes settle it.
#[test]
fn a_send_the_node_does_not_tie_to_these_bytes_submits_nothing_and_stays_unresolved() {
    for (name, state, spent_by, pending_is, said) in [
        ("pend-other", 1, 0, 2, "holds a different payment of this coin, not this one, pending a block"),
        ("pend-silent", 1, 0, 0, "reports a payment of this coin pending a block, and did not say whether it is this one"),
        ("mined-other", 2, 2, 0, "says a different payment of this coin was mined, in block 9, not this one"),
        ("mined-unknown", 2, 3, 0, "says this coin was spent in block 9, and did not say whether by this payment"),
    ] {
        let w = wallet(name, Some(6));
        let to = w.pair.to_text(agc_constants::Network::LocalNet);
        let (addr, log) = node_saying(chain_for(&w.addr.pk), Node { log: Default::default(), state, submit: Submit::Accept }, spent_by, pending_is);
        let (ok, out, err) = cli(&w, &send_args(&to, &addr));
        assert!(ok, "{name}: {out} {err}");
        assert!(out.contains(said) && !out.contains("holds this payment"), "{name}: {out}");
        assert!(out.contains("it was not submitted") && !out.contains("routed to the city") && out.contains("does not settle this payment"), "{name}: {out}");
        let lead = out.find(wallet::words::NOT_SUBMITTED_LEAD).unwrap_or_else(|| panic!("{name}: no lead line: {out}"));
        assert!(out.find("this routes").is_none_or(|at| lead < at), "{name}: the lead comes before the preview: {out}");
        assert_eq!(count(&log, "SubmitAgcPayment"), 0, "{name}: nothing is submitted");
        let files = outbox(&w);
        assert_eq!(files.len(), 1, "{name}: the payment is kept in the outbox");
        assert!(wallet::route::is_unanswered(&files[0]), "{name}: the marker stays");
        let (accept, accept_log) = node(chain_for(&w.addr.pk), Node { log: Default::default(), state: 0, submit: Submit::Accept });
        let (ok, out, err) = cli(&w, &send_args(&to, &accept));
        assert!(!ok && err.contains("Nothing new was built") && err.contains(&files[0].display().to_string()), "{name}: {out} {err}");
        assert_eq!((outbox(&w).len(), count(&accept_log, "SubmitAgcPayment")), (1, 0), "{name}: no second payment");
        let (holds, _) = node(chain_for(&w.addr.pk), Node { log: Default::default(), state: 1, submit: Submit::Down });
        let (ok, out, err) = cli(&w, &["submit", files[0].to_str().unwrap(), "--node", &holds]);
        assert!(ok && out.contains("already holds this payment, pending a block"), "{name}: {out} {err}");
        assert!(!wallet::route::is_unanswered(&files[0]), "{name}: an answer about these bytes settles it");
    }
}

/// ⭐ **`route::landing_epoch` (pinned): the payment's epoch is the epoch of the block AFTER the scan's tip.** On LocalNet's 10-block epoch a scan that ends on
/// block 9 (the last block of epoch 0) builds a payment for epoch 1; ending on block 8 it is epoch 0. Fails if the `+ 1` becomes `+ 0`.
#[test]
fn the_payment_epoch_is_the_epoch_of_the_block_after_the_scans_tip() {
    for (tip, want) in [(9u64, 1u32), (8, 0)] {
        let w = wallet(&format!("epoch{tip}"), Some(6));
        let (addr, _) = node(chain_with(tip, |_| w.addr.pk), Node { log: Default::default(), state: 0, submit: Submit::Accept });
        let (ok, out, err) = cli(&w, &send_args(&w.pair.to_text(agc_constants::Network::LocalNet), &addr));
        assert!(ok, "{out} {err}");
        let wire = common::plain_payment(&outbox(&w)[0]);
        assert_eq!(wallet::pair_pay::statement_of_wire(&wire).unwrap().epoch, want, "tip {tip}");
    }
    let s = Store::open(&wallet("unused", None).path, "pw").unwrap();
    assert_eq!(wallet::route::landing_epoch(&s, agc_constants::Network::LocalNet, None), 0);
    assert_eq!(wallet::route::landing_epoch(&s, agc_constants::Network::LocalNet, Some(5)), 5, "the override wins");
}

/// ⭐ **`sweep_through_node`:** two award notes are bound; a sweep takes one, writes the outbox file, asks the node before it submits, and a second run takes the OTHER;
/// a third finds nothing left to sweep.
#[test]
fn a_sweep_takes_a_bound_award_note_asks_first_and_never_picks_the_same_note_twice() {
    use wallet::route::{self, Offered};
    let mut h = Hasher::new().unwrap();
    let (entropy, keys) = Keys::generate(agc_constants::Network::LocalNet, &mut h).unwrap();
    let d = std::env::temp_dir().join(format!("agc-cli-send-{}-sweep", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let path = d.join("w.agcw");
    let mut store = Store::create(&path, "pw", Kdf::TESTING, &entropy, agc_constants::Network::LocalNet, keys.address(), true).unwrap();
    let (c1, c2) = (from_u64(11), from_u64(12));
    let (pk1, pk2) = (Keys::award_pk(&entropy, agc_constants::Network::LocalNet, &c1, &mut h).unwrap(), Keys::award_pk(&entropy, agc_constants::Network::LocalNet, &c2, &mut h).unwrap());
    store.record_award(&c1, &pk1).unwrap();
    store.record_award(&c2, &pk2).unwrap();
    let me = keys.address().pk;
    let chain = chain_with(12, |i| match i {
        0 => pk1,
        1 => pk2,
        _ => me,
    });
    let (addr, log) = node(chain, Node { log: Default::default(), state: 0, submit: Submit::Accept });
    let transport = wallet::grpc::GrpcTransport::new(&addr).unwrap();
    let outbox_dir = route::outbox_dir(&path);
    let prover = common::prover();
    let sweep_at = |store: &mut Store, h: &mut Hasher, addr: &str, transport: &wallet::grpc::GrpcTransport| route::sweep_through_node(store, h, &keys, addr, transport, agc_constants::Network::LocalNet, None, &outbox_dir, &prover);
    let first = sweep_at(&mut store, &mut h, &addr, &transport).expect("the first sweep");
    assert_eq!(first.offered, Offered::Accepted);
    // Story 22.14: the files are sealed under the wallet's key; this test holds the store (Story 18.5's lock), so it opens them with the store's own key.
    let key = store.local_key().unwrap();
    let plain = |p: &Path| {
        let b = std::fs::read(p).unwrap();
        if wallet::seal::is_sealed(&b) { key.open(&b).expect("the sealed file opens under the wallet's own key") } else { b }
    };
    assert_eq!(plain(&first.path).len(), 751, "a sweep makes no pair, so it carries no handshake: 751 B (the wire inside the sealed file, Story 22.14)");
    let seen = log.lock().unwrap().clone();
    let (st, su) = (seen.iter().position(|n| n == "GetAgcPaymentStatus").unwrap(), seen.iter().position(|n| n == "SubmitAgcPayment").unwrap());
    assert!(st < su, "the node is asked before the sweep is offered: {seen:?}");
    // ⭐ Story 22.12 (DW-2184): ONE sweep per anchor root. The first sweep still waits in the outbox and the node's chain has not moved, so a second sweep is refused.
    match sweep_at(&mut store, &mut h, &addr, &transport) {
        Err(route::SendStop::Before(m)) => assert!(m.contains("same root"), "{m}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(std::fs::read_dir(&outbox_dir).unwrap().count(), 1, "nothing was built");
    // A newer block that holds a note (a second node's chain, one block longer: the same twelve blocks first) gives the tree a new root, and the sweep takes the OTHER note.
    let (addr2, _log2) = node(chain_with(13, |i| match i { 0 => pk1, 1 => pk2, _ => me }), Node { log: Default::default(), state: 0, submit: Submit::Accept });
    let transport2 = wallet::grpc::GrpcTransport::new(&addr2).unwrap();
    let second = sweep_at(&mut store, &mut h, &addr2, &transport2).expect("the second sweep");
    assert_ne!(second.path, first.path);
    let nf = |p: &Path| plain(p)[32..64].to_vec();
    assert_ne!(nf(&first.path), nf(&second.path), "the other award note");
    let (addr3, _log3) = node(chain_with(14, |i| match i { 0 => pk1, 1 => pk2, _ => me }), Node { log: Default::default(), state: 0, submit: Submit::Accept });
    let transport3 = wallet::grpc::GrpcTransport::new(&addr3).unwrap();
    match sweep_at(&mut store, &mut h, &addr3, &transport3) {
        Err(route::SendStop::Before(m)) => assert!(m.contains("award"), "{m}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(std::fs::read_dir(&outbox_dir).unwrap().count(), 2);
}

/// ⭐ **Story 21.5: a sweep the city check stops keeps what its scan found** (the scan has already changed the wallet file), builds nothing and offers
/// nothing. The check is handed the city the sweep drew.
#[test]
fn story_21_5_a_sweep_the_city_check_stops_keeps_its_scan_report() {
    use wallet::route::{self, SendStop};
    let (w, chain) = wallet_with_award("stopreport");
    let (addr, log) = node(chain(), Node { log: Default::default(), state: 0, submit: Submit::Accept });
    let mut store = Store::open(&w.path, "pw").unwrap();
    let mut h = Hasher::new().unwrap();
    let keys = Keys::from_entropy(&store.entropy().unwrap(), agc_constants::Network::LocalNet, &mut h).unwrap();
    let transport = wallet::grpc::GrpcTransport::new(&addr).unwrap();
    let outbox_dir = route::outbox_dir(&w.path);
    let prover = common::prover();
    let mut asked = Vec::new();
    let mut check = |city: u32| {
        asked.push(city);
        Err("stopped by the check".to_string())
    };
    let stop = route::sweep_through_node_checked(&mut store, &mut h, &keys, &addr, &transport, agc_constants::Network::LocalNet, None, &outbox_dir, &prover, &mut check)
        .expect_err("the check stops it");
    assert_eq!(stop.to_string(), "stopped by the check");
    let SendStop::City { scan, .. } = stop else { panic!("{stop:?}") };
    assert!(scan.blocks_scanned > 0 && !scan.found.is_empty(), "{scan:?}");
    assert_eq!(asked.len(), 1);
    assert!(outbox(&w).is_empty());
    assert_eq!(count(&log, "SubmitAgcPayment"), 0);
}

/// ⭐ **Story 18.3: a sweep whose offer got no answer pins its payment too.** The next sweep and the next `send` build nothing and name the file.
/// Story 21.10: a node that REFUSES the same bytes settles nothing (a refusal is one node's word), so the marker stays.
#[test]
fn an_unanswered_sweep_blocks_the_next_sweep_and_send_and_a_refusal_does_not_settle_it() {
    use wallet::route::{self, SendStop};
    let mut h = Hasher::new().unwrap();
    let (entropy, keys) = Keys::generate(agc_constants::Network::LocalNet, &mut h).unwrap();
    let d = std::env::temp_dir().join(format!("agc-cli-send-{}-sweepdown", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let path = d.join("w.agcw");
    let mut store = Store::create(&path, "pw", Kdf::TESTING, &entropy, agc_constants::Network::LocalNet, keys.address(), true).unwrap();
    let (c1, c2) = (from_u64(11), from_u64(12));
    let (pk1, pk2) = (Keys::award_pk(&entropy, agc_constants::Network::LocalNet, &c1, &mut h).unwrap(), Keys::award_pk(&entropy, agc_constants::Network::LocalNet, &c2, &mut h).unwrap());
    store.record_award(&c1, &pk1).unwrap();
    store.record_award(&c2, &pk2).unwrap();
    let me = keys.address().pk;
    let mk = || chain_with(12, |i| match i { 0 => pk1, 1 => pk2, _ => me });
    let (down, _) = node(mk(), Node { log: Default::default(), state: 0, submit: Submit::Down });
    let transport = wallet::grpc::GrpcTransport::new(&down).unwrap();
    let outbox_dir = route::outbox_dir(&path);
    let prover = common::prover();
    let first = route::sweep_through_node(&mut store, &mut h, &keys, &down, &transport, agc_constants::Network::LocalNet, None, &outbox_dir, &prover);
    let kept = match first {
        Err(SendStop::Unreachable { kept, .. }) => kept,
        other => panic!("{other:?}"),
    };
    let count_files = || std::fs::read_dir(&outbox_dir).unwrap().filter(|e| e.as_ref().unwrap().path().extension().is_some_and(|x| x == route::OUTBOX_EXTENSION)).count();
    let before_files = count_files();
    match route::sweep_through_node(&mut store, &mut h, &keys, &down, &transport, agc_constants::Network::LocalNet, None, &outbox_dir, &prover) {
        Err(SendStop::Unresolved { kept: k }) => assert_eq!(k, kept),
        other => panic!("{other:?}"),
    }
    assert_eq!(count_files(), before_files, "no second payment was built");
    // A `submit` of the same bytes to a node that REFUSES them does not settle the marker (until Story 21.10 it did).
    let w = Wallet { path: path.clone(), addr: *keys.address(), pair: keys.pair_address().clone() };
    drop(store); // Story 18.5's lock: since Story 22.14 `submit` opens the wallet to read its sealed file, so this test's own handle lets go first
    let (refuse, _) = node(mk(), Node { log: Default::default(), state: 0, submit: Submit::Refuse("RootNotInWindow") });
    let (ok, _, err) = cli(&w, &["submit", kept.to_str().unwrap(), "--node", &refuse]);
    assert!(!ok && err.contains("RootNotInWindow"), "{err}");
    assert_eq!(route::unresolved_payment(&outbox_dir), Some(kept), "the guard stays after a refusal");
}

/// ⭐ **Story 21.3 on the `sweep` path:** an answer that does not name the sweep's bytes submits nothing and leaves it unresolved: the next sweep builds nothing.
#[test]
fn a_sweep_the_node_does_not_tie_to_its_bytes_stays_unresolved() {
    use wallet::route::{self, Offered, SendStop};
    let mut h = Hasher::new().unwrap();
    let (entropy, keys) = Keys::generate(agc_constants::Network::LocalNet, &mut h).unwrap();
    let d = std::env::temp_dir().join(format!("agc-cli-send-{}-sweepother", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let path = d.join("w.agcw");
    let mut store = Store::create(&path, "pw", Kdf::TESTING, &entropy, agc_constants::Network::LocalNet, keys.address(), true).unwrap();
    let (c1, c2) = (from_u64(11), from_u64(12));
    let (pk1, pk2) = (Keys::award_pk(&entropy, agc_constants::Network::LocalNet, &c1, &mut h).unwrap(), Keys::award_pk(&entropy, agc_constants::Network::LocalNet, &c2, &mut h).unwrap());
    store.record_award(&c1, &pk1).unwrap();
    store.record_award(&c2, &pk2).unwrap();
    let me = keys.address().pk;
    let chain = chain_with(12, |i| match i { 0 => pk1, 1 => pk2, _ => me });
    let (addr, log) = node_saying(chain, Node { log: Default::default(), state: 1, submit: Submit::Accept }, 0, 0);
    let transport = wallet::grpc::GrpcTransport::new(&addr).unwrap();
    let outbox_dir = route::outbox_dir(&path);
    let prover = common::prover();
    let first = route::sweep_through_node(&mut store, &mut h, &keys, &addr, &transport, agc_constants::Network::LocalNet, None, &outbox_dir, &prover).expect("the sweep is built");
    assert_eq!(first.offered, Offered::PendingUnattributed);
    assert_eq!(count(&log, "SubmitAgcPayment"), 0, "nothing is submitted");
    assert!(route::is_unanswered(&first.path), "the marker stays");
    match route::sweep_through_node(&mut store, &mut h, &keys, &addr, &transport, agc_constants::Network::LocalNet, None, &outbox_dir, &prover) {
        Err(SendStop::Unresolved { kept }) => assert_eq!(kept, first.path),
        other => panic!("{other:?}"),
    }
    // The library calls above never reach `main.rs`: the real binary says BEFORE the plan that nothing was submitted. The first sweep is let go so a new
    // one can be built, and the store's lock is released for the binary.
    route::abandon(&first.path, &outbox_dir).expect("the first sweep is let go");
    let w = Wallet { addr: *keys.address(), pair: keys.pair_address().clone(), path: path.clone() };
    drop(store);
    let (ok, out, err) = cli(&w, &["sweep", "--node", &addr, "--network", "local"]);
    assert!(ok, "{out} {err}");
    let lead = out.find(wallet::words::NOT_SUBMITTED_LEAD).unwrap_or_else(|| panic!("no lead line: {out}"));
    let plan = out.find("City published:").unwrap_or_else(|| panic!("no plan: {out}"));
    assert!(lead < plan, "the lead comes before the plan: {out}");
    assert!(out.contains("reports a payment of this coin pending a block") && out.contains("does not settle this payment"), "{out}");
    assert_eq!(count(&log, "SubmitAgcPayment"), 0, "nothing is submitted");
}

/// Story 17.22 (A6, A7): an address that names TestNet, with no `--network`, is refused before the city, the node or the prover: nothing asked, nothing written.
#[test]
fn wrong_network_send_to_a_testnet_address_without_network_is_refused_before_anything_starts() {
    let w = wallet("wrongnet", Some(6));
    let (addr, log) = node(chain_for(&w.addr.pk), Node { log: Default::default(), state: 0, submit: Submit::Accept });
    let to = w.pair.to_text(agc_constants::Network::TestNet);
    let (ok, out, err) = cli(&w, &["send", "--to", &to, "--amount", "100000000000", "--node", &addr]);
    assert!(!ok, "{out}");
    assert!(err.contains("TestNet address") && err.contains("MainNet") && err.contains("--network test") && err.contains("Nothing was spent"), "{err}");
    assert!(log.lock().unwrap().is_empty(), "the node was asked: {:?}", log.lock().unwrap());
    assert!(outbox(&w).is_empty());
    assert!(!out.contains("This payment publishes"), "{out}");
}

/// A7: the same address with `--network test` is not refused for its network (it goes on to the node, which here serves LocalNet's epochs and tree and so is refused later, at block 10, by its epoch: Story 21.1).
#[test]
fn wrong_network_send_with_the_matching_network_gets_past_the_address_check() {
    let w = wallet_on(agc_constants::Network::TestNet, "rightnet", Some(6));
    let (addr, log) = node(chain_for(&w.addr.pk), Node { log: Default::default(), state: 0, submit: Submit::Accept });
    let to = w.pair.to_text(agc_constants::Network::TestNet);
    let (_, _, err) = cli(&w, &["send", "--to", &to, "--amount", "100000000000", "--node", &addr, "--network", "test"]);
    assert!(!err.contains("address; this wallet is acting on"), "{err}");
    assert!(!log.lock().unwrap().is_empty(), "the wallet should have reached the node");
}

// ---- Story 21.5 (D-835, finding T16; the AGC-17 report's L13): what a node says of a city is its claim, and the question names no city -------------

#[derive(Clone, PartialEq, prost::Message)]
struct TermReq {
    #[prost(bool, tag = "1")]
    with_city: bool,
    #[prost(uint32, tag = "2")]
    city: u32,
}
#[derive(Clone, PartialEq, prost::Message)]
struct TermResp {
    #[prost(uint64, tag = "1")]
    tip_height: u64,
    #[prost(uint32, tag = "2")]
    tip_epoch: u32,
    #[prost(uint32, tag = "3")]
    term: u32,
    #[prost(uint64, tag = "4")]
    next_boundary: u64,
    #[prost(uint64, tag = "5")]
    epochs_to_boundary: u64,
    #[prost(message, repeated, tag = "9")]
    removed: Vec<TermRemoved>,
    #[prost(bool, tag = "10")]
    has_city: bool,
    #[prost(message, optional, tag = "11")]
    city: Option<TermCity>,
}
#[derive(Clone, PartialEq, prost::Message)]
struct TermRemoved {
    #[prost(uint32, tag = "1")]
    city: u32,
    #[prost(uint32, tag = "2")]
    removed_epoch: u32,
}
#[derive(Clone, PartialEq, prost::Message)]
struct TermCity {
    #[prost(uint32, tag = "1")]
    city: u32,
    #[prost(string, tag = "2")]
    annual_rate: String,
    #[prost(bool, tag = "4")]
    removed: bool,
    #[prost(uint32, tag = "5")]
    removed_epoch: u32,
}

/// The bytes of every term question a node was asked.
type Questions = Arc<Mutex<Vec<Vec<u8>>>>;

/// An honest node ([`node`], accepting) in all but one thing: it also serves `GetAgcTerm`, claiming each city of `claimed` removed at epoch 300. It
/// answers as a node does: the whole answer lists them, and a question that names a city (which this wallet must not ask) gets that city's standing
/// too, so the same stub judges the code from before this story. It keeps the bytes of every term question.
fn claiming_node(chain: Chain, claimed: Vec<u32>) -> (String, Arc<Mutex<Vec<String>>>, Questions) {
    let log: Arc<Mutex<Vec<String>>> = Default::default();
    let inner = handler_saying(chain, Node { log: log.clone(), state: 0, submit: Submit::Accept }, 1, 1);
    let questions: Questions = Default::default();
    let (asked, seen) = (questions.clone(), log.clone());
    let handler: Handler = Arc::new(move |name: &str, bytes: &[u8]| {
        if name != "GetAgcTerm" {
            return inner(name, bytes);
        }
        seen.lock().unwrap().push(name.to_string());
        asked.lock().unwrap().push(bytes.to_vec());
        let q = TermReq::decode(bytes).unwrap();
        let gone = claimed.contains(&q.city);
        Ok(TermResp {
            tip_height: 3_000,
            tip_epoch: 300,
            term: 1,
            next_boundary: 600,
            epochs_to_boundary: 300,
            removed: claimed.iter().map(|c| TermRemoved { city: *c, removed_epoch: 300 }).collect(),
            has_city: q.with_city,
            city: q.with_city.then(|| TermCity { city: q.city, annual_rate: "1".into(), removed: gone, removed_epoch: if gone { 300 } else { 0 } }),
        }
        .encode_to_vec())
    });
    (serve(handler), log, questions)
}

/// The city a payment file publishes.
fn city_of(payment: &Path) -> u32 {
    wallet::pair_pay::statement_of_wire(&common::plain_payment(payment)).expect("a one-input payment").city.into()
}

fn default_city_of(w: &Wallet) -> Option<u32> {
    Store::open(&w.path, "pw").unwrap().default_city()
}

/// A wallet with one bound award note to sweep, and the chain that paid it (block 1); the other blocks pay the wallet's own address.
fn wallet_with_award(name: &str) -> (Wallet, impl Fn() -> Chain) {
    let mut h = Hasher::new().unwrap();
    let (entropy, keys) = Keys::generate(agc_constants::Network::LocalNet, &mut h).unwrap();
    let d = std::env::temp_dir().join(format!("agc-cli-send-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let path = d.join("w.agcw");
    let mut store = Store::create(&path, "pw", Kdf::TESTING, &entropy, agc_constants::Network::LocalNet, keys.address(), true).unwrap();
    store.set_default_city(6).unwrap();
    let c = from_u64(11);
    let award = Keys::award_pk(&entropy, agc_constants::Network::LocalNet, &c, &mut h).unwrap();
    store.record_award(&c, &award).unwrap();
    let me = keys.address().pk;
    (Wallet { path, addr: *keys.address(), pair: keys.pair_address().clone() }, move || chain_with(HEIGHT, |i| if i == 0 { award } else { me }))
}

/// ⭐ **A node's "this city was removed" stops `send`, as that node's claim, and the user may set it aside (cases C1, C2, C7).** Without the flag nothing
/// is built and the refusal begins with the node and names the flag. With it the payment is built for the SAME city and offered, after one sentence that
/// says whose claim was set aside and that the chain may refuse. HONEST CONTROL: a node that claims another city removed stops nothing and nothing is
/// said of a claim, with the flag or without it.
#[test]
fn a_removed_claim_can_be_overridden_by_the_user() {
    let w = wallet("claim", Some(6));
    let (addr, log, _) = claiming_node(chain_for(&w.addr.pk), vec![6]);
    let to = w.pair.to_text(agc_constants::Network::LocalNet);
    let claim = format!("Your node ({addr}) reports that the Foundation removed city 6 at epoch 300");

    let (ok, out, err) = cli(&w, &send_args(&to, &addr));
    assert!(!ok, "{out} {err}");
    assert!(err.starts_with(&claim), "whose word comes first: {err}");
    assert!(err.contains("Nothing was spent") && err.contains("--despite-node-claim") && err.contains("may refuse"), "{err}");
    assert!(outbox(&w).is_empty());
    assert_eq!(count(&log, "SubmitAgcPayment"), 0);

    let mut args = send_args(&to, &addr);
    args.push("--despite-node-claim");
    let (ok, out, err) = cli(&w, &args);
    assert!(ok, "{out} {err}");
    let said: Vec<&str> = out.lines().filter(|l| l.contains("--despite-node-claim")).collect();
    assert_eq!(said.len(), 1, "{out}");
    assert!(said[0].starts_with(&claim), "{}", said[0]);
    assert!(said[0].contains("sets that claim of your node aside") && said[0].contains("city 6 anyway") && said[0].contains("the chain may refuse") && said[0].contains("refuses a payment that names a removed city"), "{}", said[0]);
    assert!(said[0].ends_with('.') && !said[0].contains(". "), "one sentence: {}", said[0]);
    assert!(out.contains("This payment publishes the city: ") && out.contains("index 6"), "{out}");
    assert_eq!(count(&log, "SubmitAgcPayment"), 1, "built and offered");
    let kept = outbox(&w);
    assert_eq!((kept.len(), city_of(&kept[0])), (1, 6), "the city is never changed");
    assert_eq!(default_city_of(&w), Some(6));

    // `city set` with `--node`: the same words, the node first, and the user's choice stands.
    let (ok, out, err) = cli(&w, &["city", "set", "6", "--node", &addr]);
    assert!(ok, "{out} {err}");
    assert!(out.lines().any(|l| l.starts_with(&claim) && l.contains("can no longer be used") && l.contains("--despite-node-claim")), "{out}");
    let (_, shown, _) = cli(&w, &["city", "show", "--node", &addr]);
    assert!(shown.lines().any(|l| l.starts_with(&claim)), "{shown}");
    assert_eq!(default_city_of(&w), Some(6));

    // The flag is for `send` and `sweep` only.
    let (ok, _, err) = cli(&w, &["city", "show", "--node", &addr, "--despite-node-claim"]);
    assert!(!ok && err.contains("--despite-node-claim applies only to send and sweep"), "{err}");

    // Honest control: the node claims another city.
    for flag in [None, Some("--despite-node-claim")] {
        let w = wallet(if flag.is_some() { "otherflag" } else { "other" }, Some(6));
        let (addr, log, _) = claiming_node(chain_for(&w.addr.pk), vec![7]);
        let to = w.pair.to_text(agc_constants::Network::LocalNet);
        let mut args = send_args(&to, &addr);
        args.extend(flag);
        let (ok, out, err) = cli(&w, &args);
        assert!(ok, "{out} {err}");
        assert!(!out.contains("Foundation") && !out.contains("claim") && !out.contains("Could not check"), "{out}");
        assert_eq!((count(&log, "SubmitAgcPayment"), city_of(&outbox(&w)[0])), (1, 6));
    }
}

/// ⭐ **The term question names no city (L13; case C5).** `send`, `sweep`, `city show` and `city set`, in wallets holding different cities: every term
/// question that reaches the node is the same EMPTY message (`with_city` false, city 0), so no request says which city is the user's.
#[test]
fn story_21_5_the_term_check_never_names_the_users_city_to_the_node() {
    let mut all: Vec<Vec<u8>> = Vec::new();
    for city in [6u32, 11] {
        let w = wallet(&format!("noname{city}"), Some(city));
        let (addr, _, questions) = claiming_node(chain_for(&w.addr.pk), vec![]);
        let to = w.pair.to_text(agc_constants::Network::LocalNet);
        let (ok, out, err) = cli(&w, &send_args(&to, &addr));
        assert!(ok, "{out} {err}");
        let (ok, out, err) = cli(&w, &["city", "show", "--node", &addr]);
        assert!(ok && out.contains(&format!("Your node ({addr}) reports no removal announced")), "{out} {err}");
        let so_far = questions.lock().unwrap().clone();
        assert!(so_far.len() == 2 && so_far.iter().all(Vec::is_empty), "`send` and `city show` name no city in the question: {so_far:?}");
        let (ok, out, err) = cli(&w, &["city", "set", "9", "--node", &addr]);
        assert!(ok && out.contains("Default city set to") && out.contains(&format!("Your node ({addr}) reports no removal announced")), "{out} {err}");
        let q = questions.lock().unwrap().clone();
        assert_eq!(q.len(), 3, "one question for each of the three commands");
        all.extend(q);
    }
    let (w, chain) = wallet_with_award("nonamesweep");
    let (addr, _, questions) = claiming_node(chain(), vec![]);
    let (ok, out, err) = cli(&w, &["sweep", "--node", &addr, "--network", "local"]);
    assert!(ok, "{out} {err}");
    let q = questions.lock().unwrap().clone();
    assert_eq!(q.len(), 1, "sweep asks too");
    all.extend(q);
    for bytes in &all {
        assert_eq!(TermReq::decode(bytes.as_slice()).unwrap(), TermReq { with_city: false, city: 0 });
        assert!(bytes.is_empty(), "nothing at all is in the question: {bytes:?}");
    }
}

/// ⭐ **`sweep` runs the same term check as `send` (DW-953; cases C3, C6), and, since Story 22.8, never draws a city the node lists as removed.** The sweep's city is
/// drawn at random inside the wallet and the node is not told it; the node here claims the most cities one answer may list (8,192 of 28,414). Before Story 22.8 the sweep
/// drew from the whole roster and was stopped, as the node's claim, by the one draw in four that fell in the list; now the SAME answer gives the cities the draw never takes
/// (the node is asked once, before the scan), so no sweep is stopped and none publishes a claimed city, with the flag or without it (the chance that 25 draws from the whole
/// roster all missed the list is below one in 10^4). A node that cannot answer is said so, never read as "fine"; the sweep goes on, as `send` does. The stop itself (a claim of
/// the very city drawn, which a node answering twice differently could make) is `story_21_5_a_sweep_the_city_check_stops_keeps_its_scan_report` and the route's own tests.
#[test]
fn story_21_5_sweep_runs_the_same_term_check_as_send() {
    const CLAIMED: u32 = 8_192;
    let (w, chain) = wallet_with_award("sweepcheck");
    let outbox_dir = w.path.parent().unwrap().join("outbox");

    // A node that cannot answer the question is said so, never read as "fine"; the sweep goes on, as `send` does.
    let (older, _) = node(chain(), Node { log: Default::default(), state: 0, submit: Submit::Accept });
    let (ok, out, err) = cli(&w, &["sweep", "--node", &older, "--network", "local"]);
    assert!(ok && out.contains("Could not check this city with the node"), "{out} {err}");
    std::fs::remove_dir_all(&outbox_dir).unwrap();

    let (addr, log, questions) = claiming_node(chain(), (0..CLAIMED).collect());
    let claim = format!("Your node ({addr}) reports that the Foundation removed city ");
    for flag in [None, Some("--despite-node-claim")] {
        for _ in 0..25 {
            let (asked, offered) = (questions.lock().unwrap().len(), count(&log, "SubmitAgcPayment"));
            let mut args = vec!["sweep", "--node", &addr, "--network", "local"];
            args.extend(flag);
            let (ok, out, err) = cli(&w, &args);
            assert!(ok, "a sweep is never stopped by a claim about a city it did not draw: {out} {err}");
            assert_eq!(questions.lock().unwrap().len(), asked + 1, "every sweep asks the node once: {out} {err}");
            assert_eq!(count(&log, "SubmitAgcPayment"), offered + 1, "built and offered");
            assert!(!out.contains(&claim), "no claim is said of a city the sweep did not draw: {out}");
            assert!(city_of(&outbox(&w)[0]) >= CLAIMED, "a city the node listed as removed was drawn ({flag:?})");
            std::fs::remove_dir_all(&outbox_dir).unwrap();
        }
    }
}

/// Story 21.5, re-based by Story 22.8: the BINARY's `sweep` says what its scan found (the scan has already changed the wallet file) when the node lists cities as removed.
/// Before Story 22.8 the city check stopped such a sweep one time in four and this test looked for the stop; the sweep now draws around the claim and goes through, saying what
/// its scan found as it does. The stopped case (the scan report kept when the city check stops a sweep) is `story_21_5_a_sweep_the_city_check_stops_keeps_its_scan_report`.
#[test]
fn story_21_5_the_sweep_command_says_what_its_scan_found_when_the_city_check_stops_it() {
    let (w, chain) = wallet_with_award("stopwords");
    let (addr, log, _) = claiming_node(chain(), (0..8_192).collect());
    let (ok, out, err) = cli(&w, &["sweep", "--node", &addr, "--network", "local"]);
    assert!(ok, "{out} {err}");
    assert!(out.contains("Found a payment of "), "the scan's finding is said: {out} {err}");
    assert_eq!(count(&log, "SubmitAgcPayment"), 1);
    assert!(city_of(&outbox(&w)[0]) >= 8_192, "the sweep drew around the claimed cities");
}

// ---- Story 21.26a (D-835, finding T21; DW-863): the record of what the wallet built, and what a restore does not bring back ---------------------

fn hex_of(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn records_of(path: &Path) -> Vec<SentRecord> {
    Store::open(path, "pw").unwrap().sent_records().unwrap()
}

/// [`handler_saying`] for a node that accepts, which also keeps the wallet file as it is on disk each time it is asked where a payment is. That question is
/// the first one that carries a payment's bytes, so each copy is what a kill from that moment on would leave.
fn node_keeping_the_wallet_file(chain: Chain, wallet_file: PathBuf) -> (String, Arc<Mutex<Vec<Vec<u8>>>>) {
    let inner = handler_saying(chain, Node { log: Default::default(), state: 0, submit: Submit::Accept }, 1, 1);
    let kept: Arc<Mutex<Vec<Vec<u8>>>> = Default::default();
    let k = kept.clone();
    let handler: Handler = Arc::new(move |name: &str, bytes: &[u8]| {
        if name == "GetAgcPaymentStatus" {
            k.lock().unwrap().push(std::fs::read(&wallet_file).unwrap());
        }
        inner(name, bytes)
    });
    (serve(handler), kept)
}

/// The records in a copy of a wallet file, opened apart from the wallet.
fn records_in_copy(dir: &Path, bytes: &[u8]) -> Vec<SentRecord> {
    let copy = dir.join("as-it-was-at-the-offer.agcw");
    std::fs::write(&copy, bytes).unwrap();
    records_of(&copy)
}

/// What a record must hold of the payment in `file`: the recipient, the amount, and an opening that recomputes the recipient's output as the payment's
/// own bytes carry it (`at`: where the payment's FIRST output slot starts, `OFF_OUT0` or `OFF2_OUT0`; the other slot follows it). ⭐ Story 22.3 (D-837 item 2): the wallet
/// chooses which slot holds the recipient's output at random and the wire names neither, so the record's two commitments are matched to the two slots IN EITHER ORDER, by role.
fn assert_record_of(r: &SentRecord, to: &Address, amount: u64, file: &Path, at: usize) {
    let wire = common::plain_payment(file);
    assert_eq!(r.paid.recipient, *to, "the recipient");
    assert_eq!(r.paid.amount, amount, "the amount");
    let mut h = Hasher::new().unwrap();
    let opened = Note::new(&mut h, r.paid.recipient.pk, r.paid.amount, wallet::enc::note_r(&r.paid.rseed), r.paid.stamp).unwrap().commitment;
    assert_eq!(opened, r.commitment, "the opening recomputes the recorded commitment");
    let slots: [[u8; 32]; 2] = [wire[at..at + 32].try_into().unwrap(), wire[at + 32..at + 64].try_into().unwrap()];
    assert_ne!(r.commitment, r.change_commitment, "two different outputs");
    assert!(slots == [r.commitment, r.change_commitment] || slots == [r.change_commitment, r.commitment], "the record's recipient output and change are the payment's two slots, in either order");
    // Story 22.14: the record keeps the payment's id (`payment_name` of the wire) in the encrypted store; the file is named by a hash keyed by the wallet's key.
    assert_eq!(r.payment, wallet::route::payment_name(&wire), "the record names the payment by its wire");
    assert_eq!(file.file_stem().unwrap().to_str().unwrap(), wallet::seal::keyed_name(&wallet_key(file), &wire), "the file is named by the keyed hash of the same wire");
    assert_eq!(r.network, Network::LocalNet);
}

/// A node that calls no payment included: what moves a payment to the archive is the wallet's own record.
struct SaysNotIncluded;

impl wallet::submit::Transport for SaysNotIncluded {
    fn submit(&self, _: &[u8]) -> Result<(), wallet::submit::TransportError> {
        Ok(())
    }
    fn is_included(&self, _: &[u8]) -> Result<bool, wallet::submit::TransportError> {
        Ok(false)
    }
}

/// The wallet's own scan sees `file`'s two outputs in the block after the chain's tip and checks `past` blocks above it.
fn scan_records_it(wallet_file: &Path, file: &Path, past: u64) -> Store {
    // The wire first: `plain_payment` opens the wallet for its key (Story 22.14), which Story 18.5's lock refuses while this function holds the store.
    let wire = common::plain_payment(file);
    let mut store = Store::open(wallet_file, "pw").unwrap();
    let mut h = Hasher::new().unwrap();
    use wallet::pair_pay::{OFF_NULLIFIER, OFF_OUT0, OFF_OUT1};
    let leaves: [Field; 2] = [wire[OFF_OUT0..OFF_OUT0 + 32].try_into().unwrap(), wire[OFF_OUT1..OFF_OUT1 + 32].try_into().unwrap()];
    let nullifier: Field = wire[OFF_NULLIFIER..OFF_NULLIFIER + 32].try_into().unwrap();
    let mut watch = PaymentWatch::default();
    assert!(watch.add(&wire, file));
    // Leaf 0 is the network's first leaf, then one leaf a block.
    let first_index = HEIGHT + 1;
    let matches = watch.match_block(first_index, &leaves, &[nullifier]);
    let tree = TreeBlock { hasher: &mut h, first_index, leaves: &leaves, genesis_leaf: None };
    let spends = [Spend { commitment: nullifier.map(|b| !b), nullifier }];
    store.apply_scanned_block_matching(HEIGHT + 1, &[0x13; 32], &[], Some(tree), &spends, &matches, "").unwrap();
    store.set_last_scanned_height(HEIGHT + 1 + past).unwrap();
    store.mark_tree_verified().unwrap();
    store
}

/// [`scan_records_it`] 1,440 blocks deep; `confirm` then archives the payment.
fn scan_includes_and_archive(wallet_file: &Path, file: &Path) {
    let mut store = scan_records_it(wallet_file, file, 1_440);
    assert_eq!(wallet::submit::confirm(file, &SaysNotIncluded, &mut store).unwrap(), Confirmation::Included);
    assert!(!file.exists(), "the payment left the outbox");
}

/// ⭐ **Every payment the wallet builds leaves a record: the 1,551 B and the 1,593 B `send` of the real binary, and a sweep (I/O rows R1, R2, R3, R5).** Each record
/// holds the recipient, the amount and an opening that recomputes the recipient's output in the payment's own bytes; it is in the wallet file on disk
/// BEFORE any node is sent a byte of the payment; and it outlives the payment's archiving, a rescan, a refusal and the loss of the payment's file.
#[test]
fn story_21_26a_every_built_payment_leaves_a_record_with_recipient_amount_and_opening() {
    let w = wallet("record", Some(6));
    let dir = w.path.parent().unwrap().to_path_buf();
    let (_, bob) = Keys::generate(agc_constants::Network::LocalNet, &mut Hasher::new().unwrap()).unwrap();
    let to = bob.pair_address().to_text(Network::LocalNet);
    let bob = *bob.address();
    assert!(records_of(&w.path).is_empty(), "control: nothing is recorded before a payment is built");
    let (addr, at_offer) = node_keeping_the_wallet_file(chain_for(&w.addr.pk), w.path.clone());

    // One input, 1,551 B (a first payment: the binary starts every send with a fresh pair state).
    let (ok, out, err) = cli(&w, &send_args(&to, &addr));
    assert!(ok, "{out} {err}");
    let one = outbox(&w);
    assert_eq!(one.len(), 1);
    let one = one[0].clone();
    let after_one = records_of(&w.path);
    assert_eq!(after_one.len(), 1);
    assert_record_of(&after_one[0], &bob, 100 * COIN, &one, wallet::pair_pay::OFF_OUT0);
    assert_eq!(records_in_copy(&dir, &at_offer.lock().unwrap()[0]), after_one, "on disk before the node was sent the payment");

    // Two inputs, 1,593 B: more than one note of 1,000 coins covers.
    let (ok, out, err) = cli(&w, &["send", "--to", &to, "--amount", "1500000000000", "--node", &addr, "--network", "local"]);
    assert!(ok, "{out} {err}");
    let two = outbox(&w).into_iter().find(|p| *p != one).expect("a second payment");
    assert_eq!(common::plain_payment(&two).len(), 1_593);
    let after_two = records_of(&w.path);
    assert_eq!(after_two.len(), 2);
    assert_eq!(after_two[0], after_one[0]);
    assert_record_of(&after_two[1], &bob, 1_500 * COIN, &two, wallet::pair_pay::OFF2_OUT0);
    assert_eq!(records_in_copy(&dir, at_offer.lock().unwrap().last().unwrap()), after_two, "the 1,593 B payment too");

    // Archived: the record is still there, and `sent` reads it back with where the file is and what the scan records.
    scan_includes_and_archive(&w.path, &one);
    assert_eq!(records_of(&w.path), after_two, "archiving takes nothing from the record");
    let (ok, out, err) = cli(&w, &["sent"]);
    assert!(ok, "{out} {err}");
    for r in &after_two {
        assert!(out.contains(&hex_of(&r.paid.rseed)) && out.contains(&hex_of(&r.commitment)) && out.contains(&r.payment), "{out}");
    }
    // `sent` names the recipient by its two public keys (the record keeps no ML-KEM key, so it has no address text to print).
    let keys_of_bob = format!("to the keys {} and {}", hex_of(&bob.pk), hex_of(&bob.pk_d));
    assert!(out.contains(&format!("{keys_of_bob} (LocalNet): 100.000000000 AGC")) && out.contains(&format!("{keys_of_bob} (LocalNet): 1500.000000000 AGC")), "{out}");
    assert!(out.contains("in the archive.") && out.contains(&format!("included, in block {} of the chain this wallet scanned", HEIGHT + 1)), "{out}");
    assert!(out.contains("in the outbox.") && out.contains("has no record of it") && out.contains("it never says that the payment arrived"), "{out}");
    assert!(out.contains(wallet::words::NO_WORK_CHECKED), "beside the scan's record, what it does not show: {out}");
    assert!(!out.contains("have no record here:"), "every payment file beside this wallet has a record, so none is counted as without one: {out}");
    Store::open(&w.path, "pw").unwrap().rescan(0).unwrap();
    assert_eq!(records_of(&w.path), after_two, "a rescan takes nothing from the record");

    // Let go with `abandon`: the entry stays, and `sent` finds the file where `abandon` really puts it.
    wallet::route::abandon(&two, &wallet::route::outbox_dir(&w.path)).expect("the second payment is let go");
    let (ok, out, err) = cli(&w, &["sent"]);
    assert!(ok && out.contains("It was let go: either you let it go with `abandon`"), "{out} {err}");
    assert_eq!(records_of(&w.path), after_two, "abandoning takes nothing from the record");

    // A refused payment keeps its record, which says only what the wallet knows.
    let refused = wallet("record-refused", Some(6));
    let (no, _) = node(chain_for(&refused.addr.pk), Node { log: Default::default(), state: 0, submit: Submit::Refuse("RootNotInWindow") });
    let (ok, _, _) = cli(&refused, &send_args(&to, &no));
    assert!(!ok);
    let moved: Vec<PathBuf> = std::fs::read_dir(refused_dir(&refused)).unwrap().map(|e| e.unwrap().path()).collect();
    let kept = records_of(&refused.path);
    assert_eq!(kept.len(), 1);
    assert_record_of(&kept[0], &bob, 100 * COIN, &moved[0], wallet::pair_pay::OFF_OUT0);
    let (ok, out, err) = cli(&refused, &["sent"]);
    assert!(ok && out.contains("A node refused it when it was offered. That is that node's word") && out.contains("do not pay again on it"), "{out} {err}");
    std::fs::remove_file(&moved[0]).unwrap();
    let (ok, out, err) = cli(&refused, &["sent"]);
    assert!(ok && out.contains("cannot say whether its bytes left this device") && out.contains(&hex_of(&bob.pk)), "{out} {err}");
    assert_eq!(records_of(&refused.path), kept);

    // A payment directory that cannot be listed (a plain file under its name): the record is still read, and nothing is said of where a file is.
    std::fs::write(wallet::route::archive_dir(&refused.path), b"not a directory").unwrap();
    let (ok, out, err) = cli(&refused, &["sent"]);
    assert!(ok, "{out} {err}");
    assert!(out.contains(&hex_of(&bob.pk)) && out.contains(&hex_of(&kept[0].paid.rseed)), "the entry is still read: {out}");
    assert!(out.contains("so where this payment's file is is not said") && out.contains("so whether any of them has no record here is not said"), "{out}");
    assert!(!out.contains("found no payment file"), "files that could not be read are not files that are not there: {out}");

    // A sweep is a payment to the wallet's own address.
    let (sweeper, chain) = wallet_with_award("record-sweep");
    let (addr, at_offer) = node_keeping_the_wallet_file(chain(), sweeper.path.clone());
    let swept = {
        let mut store = Store::open(&sweeper.path, "pw").unwrap();
        let mut h = Hasher::new().unwrap();
        let keys = Keys::from_entropy(&store.entropy().unwrap(), agc_constants::Network::LocalNet, &mut h).unwrap();
        let transport = wallet::grpc::GrpcTransport::new(&addr).unwrap();
        let outbox_dir = wallet::route::outbox_dir(&sweeper.path);
        wallet::route::sweep_through_node(&mut store, &mut h, &keys, &addr, &transport, Network::LocalNet, None, &outbox_dir, &common::prover()).expect("a sweep")
    };
    let records = records_of(&sweeper.path);
    assert_eq!(records.len(), 1);
    assert_record_of(&records[0], &sweeper.addr, swept.plan.receives, &swept.path, wallet::pair_pay::OFF_OUT0);
    assert_eq!(records_in_copy(sweeper.path.parent().unwrap(), &at_offer.lock().unwrap()[0]), records, "on disk before the node was sent the sweep");
    let (ok, out, err) = cli(&sweeper, &["sent"]);
    assert!(ok && out.contains("(LocalNet, your own address)"), "{out} {err}");
}

/// Where [`block_saves`] keeps the wallet file while a directory stands in its place.
fn held_aside(wallet_file: &Path) -> PathBuf {
    wallet_file.with_extension("held-aside")
}

/// Puts a directory where the wallet file is. A save renames its new file over that name, and no user, root included, can rename a file over a directory.
/// Everything beside it stays writable.
fn block_saves(wallet_file: &Path) {
    std::fs::rename(wallet_file, held_aside(wallet_file)).unwrap();
    std::fs::create_dir(wallet_file).unwrap();
}

/// Puts the wallet file, as it was last saved, back.
fn unblock_saves(wallet_file: &Path) {
    std::fs::remove_dir(wallet_file).unwrap();
    std::fs::rename(held_aside(wallet_file), wallet_file).unwrap();
}

/// The real prover, which then blocks the wallet file: after the proof no save of it succeeds.
struct ProvesThenBlocks {
    real: wallet::plonk::prover::PinnedProver,
    wallet_file: PathBuf,
}

impl wallet::plonk::prover::PlonkProve for ProvesThenBlocks {
    fn prove(&self, w: &wallet::plonk::prover::Witness) -> Result<wallet::plonk::prover::PlonkProof, wallet::send::SendError> {
        let proof = self.real.prove(w);
        block_saves(&self.wallet_file);
        proof
    }
}

/// What must be true after a `send` or a `sweep` whose record could not be saved: it says so, and nothing was written or offered.
fn assert_nothing_left(stop: wallet::route::SendStop, store: Store, w: &Wallet, log: &Arc<Mutex<Vec<String>>>) {
    let wallet::route::SendStop::Before(said) = stop else { panic!("{stop:?}") };
    assert!(said.contains("the record of this payment could not be written to the wallet file"), "{said}");
    let outbox_dir = wallet::route::outbox_dir(&w.path);
    assert_eq!(std::fs::read_dir(&outbox_dir).unwrap().count(), 0, "no payment file and no marker, though outbox/ could be written");
    assert_eq!((count(log, "GetAgcPaymentStatus"), count(log, "SubmitAgcPayment")), (0, 0), "no node was sent a byte of it");
    assert!(store.sent_records().unwrap().is_empty(), "memory says what the disk does");
    drop(store);
    assert!(records_of(&w.path).is_empty());
}

/// ⭐ **A payment whose record cannot be saved goes nowhere, for `send` and for a sweep.** The wallet file's name is blocked after the scan while
/// `outbox/`, made beforehand, stays writable: so a route that wrote the payment file before saving the record, or went on past a failed save, is seen.
#[test]
fn story_21_26a_a_payment_whose_record_cannot_be_saved_is_neither_written_nor_offered() {
    use wallet::route::{self, SendRequest};
    let w = wallet("unsaved-send", Some(6));
    std::fs::create_dir_all(route::outbox_dir(&w.path)).unwrap();
    let (_, bob) = Keys::generate(agc_constants::Network::LocalNet, &mut Hasher::new().unwrap()).unwrap();
    let (addr, log) = node(chain_for(&w.addr.pk), Node { log: Default::default(), state: 0, submit: Submit::Accept });
    let mut store = Store::open(&w.path, "pw").unwrap();
    let mut h = Hasher::new().unwrap();
    let keys = Keys::from_entropy(&store.entropy().unwrap(), agc_constants::Network::LocalNet, &mut h).unwrap();
    let transport = wallet::grpc::GrpcTransport::new(&addr).unwrap();
    let request = SendRequest { recipient: bob.pair_address().clone(), amount: 100 * COIN, city: 6, network: Network::LocalNet, epoch: None, settings: Default::default() };
    let blocking = ProvesThenBlocks { real: common::prover(), wallet_file: w.path.clone() };
    let result = route::send_through_node(&mut store, &mut h, &keys, &addr, &transport, &request, &route::outbox_dir(&w.path), &blocking, &common::prover2());
    unblock_saves(&w.path);
    let Err(stop) = result else { panic!("the send went on past a record it could not save") };
    assert_nothing_left(stop, store, &w, &log);

    let (w, chain) = wallet_with_award("unsaved-sweep");
    std::fs::create_dir_all(route::outbox_dir(&w.path)).unwrap();
    let (addr, log) = node(chain(), Node { log: Default::default(), state: 0, submit: Submit::Accept });
    let mut store = Store::open(&w.path, "pw").unwrap();
    let keys = Keys::from_entropy(&store.entropy().unwrap(), agc_constants::Network::LocalNet, &mut h).unwrap();
    let transport = wallet::grpc::GrpcTransport::new(&addr).unwrap();
    let mut block = |_: u32| {
        block_saves(&w.path);
        Ok(())
    };
    let result = route::sweep_through_node_checked(&mut store, &mut h, &keys, &addr, &transport, Network::LocalNet, None, &route::outbox_dir(&w.path), &common::prover(), &mut block);
    unblock_saves(&w.path);
    let Err(stop) = result else { panic!("the sweep went on past a record it could not save") };
    assert_nothing_left(stop, store, &w, &log);
}

/// Every file under `dir`, with its bytes.
fn files_under(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            out.extend(files_under(&p));
        } else {
            out.push((p.clone(), std::fs::read(&p).unwrap()));
        }
    }
    out
}

fn holds(bytes: &[u8], needle: &[u8]) -> bool {
    bytes.windows(needle.len()).any(|w| w == needle)
}

/// ⭐ **I/O row R4: without the passphrase, no recipient, amount or opening is readable.** After a real `send`, no file in the wallet's directory holds the
/// recipient's address or keys, the amount or the `rseed`, raw or as text, and the wallet file holds neither the output's commitment nor a field's name. The
/// controls: the record, read with the passphrase, holds them, and the same search finds the commitment, which is public, in the payment's file.
#[test]
fn story_21_26a_the_record_is_not_in_the_clear_on_disk() {
    const AMOUNT: u64 = 123_456_789_012;
    let w = wallet("sealed", Some(6));
    let (_, bob) = Keys::generate(agc_constants::Network::LocalNet, &mut Hasher::new().unwrap()).unwrap();
    let (bob_text, bob_ek) = (bob.pair_address().to_text(Network::LocalNet), bob.pair_address().ek);
    let bob = *bob.address();
    let (addr, _) = node(chain_for(&w.addr.pk), Node { log: Default::default(), state: 0, submit: Submit::Accept });
    let (ok, out, err) = cli(&w, &["send", "--to", &bob_text, "--amount", &AMOUNT.to_string(), "--node", &addr, "--network", "local"]);
    assert!(ok, "{out} {err}");
    let records = records_of(&w.path);
    assert_eq!(records.len(), 1, "control: there is a record to look for");
    let r = &records[0];
    assert_eq!((r.paid.recipient, r.paid.amount), (bob, AMOUNT));
    assert!(matches!(Store::open(&w.path, "not the passphrase"), Err(StoreError::WrongPassphrase)));

    let mut needles: Vec<(&str, Vec<u8>)> = Vec::new();
    for (what, raw) in [("the recipient's pk", &r.paid.recipient.pk), ("the recipient's pk_d", &r.paid.recipient.pk_d), ("the rseed", &r.paid.rseed)] {
        needles.push((what, raw.to_vec()));
        needles.push((what, hex_of(raw).into_bytes()));
    }
    needles.push(("the address", bob_text.into_bytes()));
    needles.push(("the recipient's encapsulation key", bob_ek.to_vec()));
    needles.push(("the amount, little-endian", AMOUNT.to_le_bytes().to_vec()));
    needles.push(("the amount, big-endian", AMOUNT.to_be_bytes().to_vec()));
    needles.push(("the amount in base units", AMOUNT.to_string().into_bytes()));
    needles.push(("the amount in AGC", b"123.456789012".to_vec()));

    let files = files_under(w.path.parent().unwrap());
    assert!(files.len() >= 2, "the wallet file and the payment at least: {:?}", files.iter().map(|f| &f.0).collect::<Vec<_>>());
    for (path, bytes) in &files {
        for (what, needle) in &needles {
            assert!(!holds(bytes, needle), "{what} is in the clear in {}", path.display());
        }
    }
    let sealed = std::fs::read(&w.path).unwrap();
    for needle in [r.commitment.to_vec(), hex_of(&r.commitment).into_bytes(), b"rseed".to_vec(), b"to_pk".to_vec()] {
        assert!(!holds(&sealed, &needle), "the wallet file shows {needle:?}");
    }
    let payment = common::plain_payment(&outbox(&w)[0]);
    assert!(holds(&payment, &r.commitment), "control: the search finds what is there");
}

/// ⭐ **I/O row R6: a restore from the seed brings back no record of payments, and says so.** The real binary restores over the directory the old wallet file was
/// in, with a payment file of it still beside: the message says what comes back and what does not, the restored wallet records nothing, and `sent` says the
/// file beside it has no record.
#[test]
fn story_21_26a_a_restore_says_what_it_does_not_bring_back() {
    let w = wallet("restore-says", Some(6));
    let dir = w.path.parent().unwrap().to_path_buf();
    let (_, bob) = Keys::generate(agc_constants::Network::LocalNet, &mut Hasher::new().unwrap()).unwrap();
    let phrase = {
        let mut s = Store::open(&w.path, "pw").unwrap();
        let paid = Paid { recipient: *bob.address(), amount: COIN, rseed: [3; 32], stamp: 1 };
        s.record_sent(&[SentRecord { paid, commitment: [1; 32], change_commitment: [2; 32], payment: "0011223344556677".into(), network: Network::LocalNet, anchor_height: None, anchor_leaves: None }]).unwrap();
        assert_eq!(s.sent_records().unwrap().len(), 1, "control: the old wallet has a record");
        Keys::phrase(&s.entropy().unwrap()).unwrap()
    };
    // A payment file of the old wallet stays beside it; the wallet file is lost.
    let mut wire = vec![0u8; wallet::send::wire_size()];
    wire[64..96].copy_from_slice(&[1; 32]);
    wire[96..128].copy_from_slice(&[2; 32]);
    std::fs::create_dir_all(dir.join("outbox")).unwrap();
    std::fs::write(dir.join("outbox").join("0011223344556677.agcpay"), &wire).unwrap();
    std::fs::remove_file(&w.path).unwrap();

    let new = "a new passphrase";
    let (ok, out, err) = cli_input(&w, &["restore", "--network", "local"], &format!("{}\n{new}\n{new}\n", &*phrase));
    assert!(ok, "{out} {err}");
    assert!(out.contains(wallet::words::WHAT_A_RESTORE_BRINGS_BACK), "{out}");
    for said in [
        "A restore brings back your keys and, once you scan, the coins paid to your address, less the ones the scanned blocks show spent",
        "from the seed does not bring back the record of payments (to whom you paid and how much",
        "it is kept only inside the wallet file that built them, so it does not come back even in the same directory",
        "the outbox or the archive",
        "your awards (the keys you bound for them)",
        "an award's coins come back only when you give its code again (`agc-wallet award-pk --c HEX`)",
    ] {
        assert!(out.contains(said), "restore does not say {said:?}: {out}");
    }
    assert!(Store::open(&w.path, new).unwrap().sent_records().unwrap().is_empty(), "and it is so: no record came back");
    let sent = || cli_input(&w, &["sent"], &format!("{new}\n"));
    let (ok, out, err) = sent();
    assert!(ok, "{out} {err}");
    assert!(out.contains(wallet::words::SENT_NONE) && out.contains("1 payment file(s) beside this wallet have no record here") && out.contains("No record is made up for it"), "{out}");
    assert!(!out.contains(&bob.pair_address().to_text(Network::LocalNet)) && !out.contains(&hex_of(&bob.address().pk)), "{out}");

    // With no entry and a payment directory that cannot be listed, `sent` says the count was not made, and speaks of no one payment.
    std::fs::write(wallet::route::archive_dir(&w.path), b"not a directory").unwrap();
    let (ok, out, err) = sent();
    assert!(ok, "{out} {err}");
    assert!(out.contains(wallet::words::SENT_NONE) && out.contains("so whether any of them has no record here is not said"), "{out}");
    assert!(!out.contains("this payment's file") && !out.contains("payment file(s) beside this wallet have no record"), "{out}");
}

// ---- Story 21.10 (D-835): a refusal is one node's word ------------------------------------------------------------------------------------

fn nullifier_of(payment: &Path) -> Vec<u8> {
    common::plain_payment(payment)[32..64].to_vec()
}

/// ⭐ Story 22.14: the local key of the test wallet that holds `file` (the wallet file itself or a file below its directory), opened with `pw`.
fn wallet_key(file: &Path) -> wallet::seal::LocalKey {
    let mut dir = if file.extension().is_some_and(|x| x == "agcw") { file.parent() } else { Some(file) };
    while let Some(d) = dir {
        if d.join("w.agcw").is_file() {
            return common::wallet_key(&d.join("w.agcw"));
        }
        dir = d.parent();
    }
    panic!("no w.agcw above {}", file.display());
}

fn held_nullifiers(w: &Wallet) -> Vec<Vec<u8>> {
    wallet::route::pending_nullifiers(&wallet::route::outbox_dir(&w.path), Some(&wallet_key(&w.path))).unwrap().iter().map(|n| n.to_vec()).collect()
}

fn only_file_in(dir: &Path) -> PathBuf {
    let files: Vec<PathBuf> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()).collect();
    assert_eq!(files.len(), 1, "{files:?}");
    files[0].clone()
}

/// What every sentence about a refusal must say, and must not (criterion 5, row R16).
fn assert_refusal_sentence(err: &str, node: &str, reason: &str, file: &Path) {
    assert!(err.contains(&format!("Your node ({node}) refused this payment: {reason}.")), "it names the node: {err}");
    assert!(err.contains("one node's word") && err.contains("may still put them in a block"), "{err}");
    assert!(err.contains(&format!("agc-wallet submit {} --node HOST:PORT", file.display())), "the same bytes, elsewhere: {err}");
    assert!(err.contains("safe, because the nullifier is the same") && err.contains("paid twice"), "{err}");
    assert!(!err.contains("The network did not accept") && !err.contains("Nothing was spent"), "{err}");
}

#[test]
fn story_21_10_the_refusal_names_its_node_and_offers_the_same_bytes_elsewhere() {
    let w = wallet("words-refused", Some(6));
    let to = w.pair.to_text(agc_constants::Network::LocalNet);
    let (first, _) = node(chain_for(&w.addr.pk), Node { log: Default::default(), state: 0, submit: Submit::Refuse("RootNotInWindow") });
    let (ok, out, err) = cli(&w, &send_args(&to, &first));
    assert!(!ok, "{out} {err}");
    let file = only_file_in(&refused_dir(&w));
    assert_refusal_sentence(&err, &first, "RootNotInWindow", &file);

    // The offer it suggests, to a second node that refuses too: worded the same way, naming that node.
    let (second, log) = node(chain_for(&w.addr.pk), Node { log: Default::default(), state: 0, submit: Submit::Refuse("FeeBelowFloor") });
    let (ok, out, err) = cli(&w, &["submit", file.to_str().unwrap(), "--node", &second]);
    assert!(!ok, "{out} {err}");
    assert_refusal_sentence(&err, &second, "FeeBelowFloor", &file);
    assert_eq!(count(&log, "SubmitAgcPayment"), 1);
    assert_eq!(held_nullifiers(&w), vec![nullifier_of(&file)], "and its note is still held");

    // `list` and `scan` say that the coin is held, and why.
    let held = format!("A refused payment, {}: its coin is held.", file.display());
    let (ok, out, err) = cli(&w, &["list", "--network", "local"]);
    assert!(ok && out.contains(&held) && out.contains("root is still current"), "{out} {err}");
    assert!(out.contains("in 1 note(s) that a payment in your outbox spends"), "it is not in the balance: {out}");
    let (accept, _) = node(chain_for(&w.addr.pk), Node { log: Default::default(), state: 0, submit: Submit::Accept });
    let (ok, out, err) = cli(&w, &["scan", "--node", &accept, "--network", "local"]);
    assert!(ok && out.contains(&held), "{out} {err}");
}

/// Criterion 6, row R13: the file keeps its unanswered guard through a refusal, so no other payment is built.
#[test]
fn story_21_10_a_refusal_on_submit_keeps_the_unanswered_guard() {
    let w = wallet("submit-guard", Some(6));
    let to = w.pair.to_text(agc_constants::Network::LocalNet);
    let (down, _) = node(chain_for(&w.addr.pk), Node { log: Default::default(), state: 0, submit: Submit::Down });
    let (ok, _, _) = cli(&w, &send_args(&to, &down));
    assert!(!ok);
    let file = outbox(&w)[0].clone();
    assert!(wallet::route::is_unanswered(&file), "control: the offer is unanswered");
    let (refuse, _) = node(chain_for(&w.addr.pk), Node { log: Default::default(), state: 0, submit: Submit::Refuse("RootNotInWindow") });
    let (ok, out, err) = cli(&w, &["submit", file.to_str().unwrap(), "--node", &refuse]);
    assert!(!ok, "{out} {err}");
    assert_refusal_sentence(&err, &refuse, "RootNotInWindow", &file);
    assert!(err.contains("The refusal does not settle it"), "{err}");
    assert!(file.is_file() && wallet::route::is_unanswered(&file), "the guard stays");
    let (accept, log) = node(chain_for(&w.addr.pk), Node { log: Default::default(), state: 0, submit: Submit::Accept });
    let (ok, out, err) = cli(&w, &send_args(&to, &accept));
    assert!(!ok && err.contains("Nothing new was built") && err.contains(&file.display().to_string()), "{out} {err}");
    assert_eq!((outbox(&w).len(), count(&log, "SubmitAgcPayment")), (1, 0), "no other payment is built");
    // W2: the guard's sentences give the scan's condition.
    assert!(err.contains("only where this wallet has a record of the block it was built at"), "{err}");

    // Row R23. A refused file with no anchor record (built by an older version, say): it is held, and no scan is promised without the condition.
    let outbox_dir = wallet::route::outbox_dir(&w.path);
    let mut unknown = common::plain_payment(&file);
    unknown[32..64].copy_from_slice(&[0x07; 32]);
    std::fs::create_dir_all(refused_dir(&w)).unwrap();
    let old = wallet::route::outbox_file(&refused_dir(&w), &unknown);
    std::fs::write(&old, &unknown).unwrap();
    let (ok, out, err) = cli(&w, &["submit", old.to_str().unwrap(), "--node", &refuse]);
    assert!(!ok && err.contains("This wallet holds the coin it spends"), "{out} {err}");
    assert!(err.contains("only where this wallet has a record of the block it was built at") && err.contains(&format!("otherwise only `agc-wallet abandon {}`", old.display())), "{err}");
    // Row R23, W1. A file in `abandoned/` holds no coin, and `abandon` does not take it, so neither is said of it.
    let gone = wallet::route::abandon(&old, &outbox_dir).unwrap();
    let (ok, out, err) = cli(&w, &["submit", gone.to_str().unwrap(), "--node", &refuse]);
    assert!(!ok && err.contains("refused this payment") && err.contains("no coin of this wallet is held for this file"), "{out} {err}");
    assert!(!err.contains("This wallet holds the coin") && !err.contains("agc-wallet abandon") && !err.contains("lets it go"), "{err}");
    // A directory named `refused` that is not this wallet's: nothing is said of what is held.
    let elsewhere = w.path.parent().unwrap().join("copy").join("refused");
    std::fs::create_dir_all(&elsewhere).unwrap();
    let copy = elsewhere.join(gone.file_name().unwrap());
    std::fs::copy(&gone, &copy).unwrap();
    let (ok, out, err) = cli(&w, &["submit", copy.to_str().unwrap(), "--node", &refuse]);
    assert!(!ok && err.contains("nothing is said here of whether this wallet holds the coin"), "{out} {err}");
}

/// Criterion 7, row R14: for a refused payment and an unanswered one alike, with the typed confirmation as before.
#[test]
fn story_21_10_abandon_warns_of_a_second_payment_and_a_counted_coin() {
    for (name, submit, sub) in [("abandon-refused", Submit::Refuse("RootNotInWindow"), "refused"), ("abandon-unanswered", Submit::Down, "")] {
        let w = wallet(name, Some(6));
        let (addr, _) = node(chain_for(&w.addr.pk), Node { log: Default::default(), state: 0, submit });
        let (ok, _, _) = cli(&w, &send_args(&w.pair.to_text(agc_constants::Network::LocalNet), &addr));
        assert!(!ok);
        let file = if sub.is_empty() { outbox(&w)[0].clone() } else { only_file_in(&refused_dir(&w)) };
        let nf = nullifier_of(&file);
        let warns = |out: &str| {
            assert!(out.contains("may still be mined"), "{out}");
            assert!(out.contains("a new payment made from another coin may pay twice"), "{out}");
            assert!(out.contains("balance may also count a coin that is already spent"), "{out}");
        };
        let (ok, out, err) = cli_input(&w, &["abandon", file.to_str().unwrap()], "pw\nno\n");
        assert!(!ok && err.contains("Nothing was changed"), "{out} {err}");
        warns(&out);
        assert!(file.is_file(), "{name}: unconfirmed, nothing moves");
        assert_eq!(held_nullifiers(&w), vec![nf.clone()]);
        let (ok, out, err) = cli_input(&w, &["abandon", file.to_str().unwrap()], "pw\nabandon\n");
        assert!(ok && out.contains("Let go"), "{out} {err}");
        warns(&out);
        let kept = only_file_in(&w.path.parent().unwrap().join("outbox").join("abandoned"));
        assert_eq!(nullifier_of(&kept), nf, "kept, never deleted");
        assert!(!file.exists() && held_nullifiers(&w).is_empty() && !wallet::route::is_unanswered(&file));
    }
    // W7: an unanswered payment the wallet's own scan records as mined. `list` names the way out that settles it, and `abandon` does not say it may still be
    // mined or that its coin can be spent again.
    let w = wallet("abandon-mined", Some(6));
    let (down, _) = node(chain_for(&w.addr.pk), Node { log: Default::default(), state: 0, submit: Submit::Down });
    let (ok, _, _) = cli(&w, &send_args(&w.pair.to_text(agc_constants::Network::LocalNet), &down));
    assert!(!ok);
    let file = outbox(&w)[0].clone();
    scan_records_it(&w.path, &file, 0);
    let (ok, out, err) = cli(&w, &["list", "--network", "local"]);
    assert!(ok && out.contains(&format!("records it as mined, in block {}", HEIGHT + 1)), "{out} {err}");
    assert!(out.contains(&format!("agc-wallet submit {}", file.display())) && out.contains("agc-wallet status") && out.contains("at least 1440 blocks below"), "{out}");
    let (ok, out, err) = cli_input(&w, &["abandon", file.to_str().unwrap()], "pw\nabandon\n");
    assert!(ok && out.contains("Let go") && out.contains("do not pay that again"), "{out} {err}");
    for never in ["may still be mined", "can be spent again", "can be used again", "only frees the coin"] {
        assert!(!out.contains(never), "{never:?}: {out}");
    }
}

/// A chain long enough that a payment built at its block `HEIGHT` is due: block `HEIGHT + 1` is the first to add a leaf after it.
fn due_height() -> u64 {
    HEIGHT + 1 + wallet::route::RELEASE_WAIT
}

fn chain_to(height: u64, pk: Field) -> Chain {
    chain_with(height, move |_| pk)
}

fn abandoned_dir(w: &Wallet) -> PathBuf {
    w.path.parent().unwrap().join("outbox").join("abandoned")
}

/// A wallet whose `send` at block `HEIGHT` the node answered with `submit`.
fn sent_at_the_tip(name: &str, submit: Submit) -> (Wallet, PathBuf) {
    let w = wallet(name, Some(6));
    let (addr, _) = node(chain_for(&w.addr.pk), Node { log: Default::default(), state: 0, submit });
    let (ok, out, err) = cli(&w, &send_args(&w.pair.to_text(Network::LocalNet), &addr));
    assert!(!ok, "{out} {err}");
    let file = match submit {
        Submit::Refuse(_) => only_file_in(&refused_dir(&w)),
        _ => outbox(&w)[0].clone(),
    };
    (w, file)
}

fn accepting(chain: Chain) -> String {
    node(chain, Node { log: Default::default(), state: 0, submit: Submit::Accept }).0
}

/// ⭐ **Row R21.** The real `scan` command lets a due payment go, refused or unanswered, and says so; so does a `send` whose own scan makes it due. The scan of
/// a second node into a copy of the wallet file never moves a file.
#[test]
fn story_21_10_the_scan_command_lets_a_due_payment_go() {
    let (w, file) = sent_at_the_tip("scan-releases", Submit::Refuse("RootNotInWindow"));
    let pk = w.addr.pk;
    let short = accepting(chain_to(due_height() - 1, pk));
    let (ok, out, err) = cli(&w, &["scan", "--node", &short, "--network", "local"]);
    assert!(ok && out.contains("1 more block(s)") && !out.contains("let go of"), "{out} {err}");
    assert!(file.is_file() && !abandoned_dir(&w).exists());
    // The second node is far enough ahead; the wallet's own node is not.
    let long = accepting(chain_to(due_height(), pk));
    let (ok, out, err) = cli(&w, &["scan", "--node", &short, "--second-node", &long, "--network", "local"]);
    assert!(ok && !out.contains("let go of"), "{out} {err}");
    assert!(file.is_file() && !abandoned_dir(&w).exists(), "a second node's copy moves nothing");
    let (ok, out, err) = cli(&w, &["scan", "--node", &long, "--network", "local"]);
    assert!(ok && out.contains(&format!("This wallet let go of a refused payment, kept before at {}", file.display())), "{out} {err}");
    let kept = only_file_in(&abandoned_dir(&w));
    assert!(!file.exists() && held_nullifiers(&w).is_empty() && out.contains(&kept.display().to_string()), "{out}");

    // Unanswered: the marker goes with it.
    let (w, file) = sent_at_the_tip("scan-releases-unanswered", Submit::Down);
    assert!(wallet::route::is_unanswered(&file), "control");
    let long = accepting(chain_to(due_height(), w.addr.pk));
    let (ok, out, err) = cli(&w, &["scan", "--node", &long, "--network", "local"]);
    assert!(ok && out.contains("let go of a payment no node's answer had settled"), "{out} {err}");
    only_file_in(&abandoned_dir(&w));
    assert!(!file.exists() && !file.with_extension("unanswered").exists() && outbox(&w).is_empty());

    // A `send` whose own scan makes it due lets it go, says so, and builds.
    let (w, file) = sent_at_the_tip("send-releases", Submit::Refuse("RootNotInWindow"));
    let long = accepting(chain_to(due_height(), w.addr.pk));
    let (ok, out, err) = cli(&w, &send_args(&w.pair.to_text(Network::LocalNet), &long));
    assert!(ok && out.contains(&format!("This wallet let go of a refused payment, kept before at {}", file.display())), "{out} {err}");
    assert!(!file.exists() && outbox(&w).len() == 1);
    only_file_in(&abandoned_dir(&w));
}

/// Makes `dir` (creating it) refuse any new entry, and puts it back when dropped.
struct ReadOnly(PathBuf);

impl ReadOnly {
    fn new(dir: PathBuf) -> ReadOnly {
        use std::os::unix::fs::PermissionsExt;
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o500)).unwrap();
        assert!(std::fs::write(dir.join("probe"), b"x").is_err(), "control: nothing can be put in {dir:?} (this test cannot run as root)");
        ReadOnly(dir)
    }
}

impl Drop for ReadOnly {
    fn drop(&mut self) {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&self.0, std::fs::Permissions::from_mode(0o700));
    }
}

/// ⭐ **Row R22, W8.** A file that cannot be moved stays where it is and holds: after a refusal it stays in the outbox with its marker, and at a release it
/// stays where it was. Each failure is said with the file and the reason.
#[test]
fn story_21_10_a_payment_that_cannot_be_moved_is_said_and_stays_guarded() {
    // The move to `refused/` fails.
    let w = wallet("stuck-refused", Some(6));
    let to = w.pair.to_text(Network::LocalNet);
    let stuck = ReadOnly::new(refused_dir(&w));
    let (no, _) = node(chain_for(&w.addr.pk), Node { log: Default::default(), state: 0, submit: Submit::Refuse("RootNotInWindow") });
    let (ok, out, err) = cli(&w, &send_args(&to, &no));
    assert!(!ok, "{out} {err}");
    let file = outbox(&w)[0].clone();
    assert!(wallet::route::is_unanswered(&file), "the marker is kept");
    assert!(err.contains(&format!("could not move {} to {}", file.display(), refused_dir(&w).display())) && err.contains("Permission denied"), "{err}");
    assert!(err.contains("nothing else is built until it is settled") && err.contains("refused this payment"), "{err}");
    let (accept, log) = node(chain_for(&w.addr.pk), Node { log: Default::default(), state: 0, submit: Submit::Accept });
    let (ok, out, err) = cli(&w, &send_args(&to, &accept));
    assert!(!ok && err.contains("Nothing new was built") && err.contains(&file.display().to_string()), "{out} {err}");
    assert_eq!((outbox(&w).len(), count(&log, "SubmitAgcPayment")), (1, 0));
    drop(stuck);

    // The move to `abandoned/` fails at a release, for a refused payment and an unanswered one.
    for (name, submit) in [("stuck-release", Submit::Refuse("RootNotInWindow")), ("stuck-release-unanswered", Submit::Down)] {
        let unanswered = matches!(submit, Submit::Down);
        let (w, file) = sent_at_the_tip(name, submit);
        let nf = nullifier_of(&file);
        let stuck = ReadOnly::new(abandoned_dir(&w));
        let long = accepting(chain_to(due_height(), w.addr.pk));
        let (ok, out, err) = cli(&w, &["scan", "--node", &long, "--network", "local"]);
        assert!(ok, "the scan itself is done: {out} {err}");
        assert!(out.contains(&format!("could not move {} to {}", file.display(), abandoned_dir(&w).display())) && out.contains("Permission denied"), "{name}: {out}");
        assert!(out.contains("tries the move again") && !out.contains("This wallet let go of"), "{name}: {out}");
        assert_eq!(out.contains("nothing else is built until it is settled") || out.contains("Nothing else is built until it is settled"), unanswered, "{name}: {out}");
        assert!(file.is_file() && held_nullifiers(&w) == vec![nf.clone()], "{name}: it stays and holds");
        assert_eq!(wallet::route::is_unanswered(&file), unanswered, "{name}: the marker is kept");
        // `list` does not promise that a scan will let it go.
        let (ok, out, err) = cli(&w, &["list", "--network", "local"]);
        assert!(ok && out.contains("the file is still here") && out.contains("says why where it cannot"), "{name}: {out} {err}");
        assert!(!out.contains("held until `agc-wallet scan"), "{name}: {out}");
        // `send` builds nothing; for a refused one its own scan's failed move is said with the stop.
        let (ok, out, err) = cli(&w, &send_args(&w.pair.to_text(Network::LocalNet), &long));
        assert!(!ok && err.contains("Nothing new was built"), "{name}: {out} {err}");
        assert_eq!(err.contains("could not move"), !unanswered, "{name}: {err}");
        drop(stuck);
        let (ok, out, err) = cli(&w, &["scan", "--node", &long, "--network", "local"]);
        assert!(ok && out.contains("This wallet let go of"), "{name}, the control: {out} {err}");
        assert!(!file.exists() && held_nullifiers(&w).is_empty());
    }
}

// ---- Story 22.8 (D-836): the city of a payment that owes nothing, said and printed --------------------------------------------------------------------

/// ⭐ **The CLI says the city is drawn when the note owes nothing, and lists what it built.** A send at an epoch where every note is received this epoch (`--epoch 0`, the notes
/// are stamped 0) owes nothing: the preamble says the chosen city is published only for what the payment owes, the public-fields line is printed ONCE, the preview says it routes
/// nothing to any city, and the totals name the `(city, owed)` built, which is the city the file carries. With `--publish-my-city` the preamble says so and the file carries the chosen
/// city; one epoch on, a note that owes publishes the chosen city and the figure it owes. Fails if the city is not said to be drawn, if the line is printed twice or not at all, or
/// if the line names a city other than the file's.
#[test]
fn story_22_8_the_cli_says_the_city_is_drawn_when_the_note_owes_nothing() {
    let built_line = |out: &str| -> (u32, u64) {
        let line = out.lines().find(|l| l.starts_with("Built into this payment: city ")).unwrap_or_else(|| panic!("the totals name what was built: {out}"));
        let rest = line.trim_start_matches("Built into this payment: city ").trim_end_matches('.');
        let (city, owed) = rest.split_once(" with owed ").expect("city and owed");
        (city.parse().unwrap(), owed.parse().unwrap())
    };

    // The note owes nothing: a drawn city.
    let w = wallet("w22_8_zero", Some(6));
    let (addr, _, _) = claiming_node(chain_for(&w.addr.pk), vec![]);
    let to = w.pair.to_text(agc_constants::Network::LocalNet);
    let mut args = send_args(&to, &addr);
    args.extend(["--epoch", "0"]);
    let (ok, out, err) = cli(&w, &args);
    assert!(ok, "{out} {err}");
    assert!(out.contains("This payment publishes the city: ") && out.contains("index 6"), "{out}");
    assert_eq!(out.matches(wallet::city::DRAWN_UNLESS_OWED_NOTE).count(), 1, "the preamble says a city is drawn when the note owes nothing: {out}");
    assert!(!out.contains(wallet::city::PUBLISHED_ANYWAY_NOTE), "{out}");
    assert_eq!(out.matches(wallet::city::PUBLIC_FIELDS_LINE).count(), 1, "the public-fields line is printed once: {out}");
    assert!(out.contains("routes nothing to any city") && out.contains("drawn at random"), "the preview: {out}");
    let (city, owed) = built_line(&out);
    assert_eq!(owed, 0);
    assert_eq!(city, city_of(&outbox(&w)[0]), "the totals name the city the file carries");

    // `--publish-my-city`: the chosen city, said so, and the file carries it.
    let w = wallet("w22_8_own", Some(6));
    let (addr, _, _) = claiming_node(chain_for(&w.addr.pk), vec![]);
    let to = w.pair.to_text(agc_constants::Network::LocalNet);
    let mut args = send_args(&to, &addr);
    args.extend(["--epoch", "0", "--publish-my-city"]);
    let (ok, out, err) = cli(&w, &args);
    assert!(ok, "{out} {err}");
    assert_eq!(out.matches(wallet::city::PUBLISHED_ANYWAY_NOTE).count(), 1, "{out}");
    assert!(!out.contains(wallet::city::DRAWN_UNLESS_OWED_NOTE) && !out.contains("routes nothing to any city, and a city drawn"), "{out}");
    assert_eq!(built_line(&out), (6, 0));
    assert_eq!(city_of(&outbox(&w)[0]), 6);

    // The note owes (the next epoch): the chosen city and the figure it owes.
    let w = wallet("w22_8_owes", Some(6));
    let (addr, _, _) = claiming_node(chain_for(&w.addr.pk), vec![]);
    let to = w.pair.to_text(agc_constants::Network::LocalNet);
    let (ok, out, err) = cli(&w, &send_args(&to, &addr));
    assert!(ok, "{out} {err}");
    let (city, owed) = built_line(&out);
    assert_eq!((city, city_of(&outbox(&w)[0])), (6, 6));
    assert!(owed > 0 && out.contains("this routes"), "{out}");
}

// ---- Story 22.14 (D-836, L16): the files beside the wallet are sealed ---------------------------------------------------------------------

/// After `send`, the outbox file is sealed and named by the keyed hash, and every command that looks at the outbox still finds it and acts on it. A command that
/// read plain files only would show an empty outbox, lose the coin's hold, and never archive or let go of the payment.
#[test]
fn story_22_14_send_writes_a_sealed_file_and_every_command_still_finds_it() {
    let w = wallet("s22-14-send", Some(6));
    let (addr, _) = node(chain_for(&w.addr.pk), Node { log: Default::default(), state: 0, submit: Submit::Accept });
    let (ok, out, err) = cli(&w, &send_args(&w.pair.to_text(agc_constants::Network::LocalNet), &addr));
    assert!(ok, "{out} {err}");
    let files = outbox(&w);
    assert_eq!(files.len(), 1);
    let raw = std::fs::read(&files[0]).unwrap();
    assert_eq!(&raw[..4], b"AGCL", "the file is sealed, never plain");
    let wire = common::plain_payment(&files[0]);
    assert!(!raw.windows(8).any(|win| wire.windows(8).any(|v| v == win)), "no 8-byte window of the payment is in the file");
    let key = Store::open(&w.path, "pw").unwrap().local_key().unwrap();
    let name = files[0].file_name().unwrap().to_string_lossy().into_owned();
    assert_eq!(name, format!("{}.agcpay", wallet::seal::keyed_name(&key, &wire)));
    assert_ne!(name, format!("{}.agcpay", wallet::route::payment_name(&wire)), "not the name the bytes alone give");
    let at = files[0].display().to_string();
    let (ok, out, err) = cli(&w, &["list", "--network", "local"]);
    assert!(ok && out.contains("Payments waiting in the outbox: 1"), "{out} {err}");
    let (ok, out, err) = cli(&w, &["sent"]);
    assert!(ok && out.contains(&at), "`sent` finds the sealed file: {out} {err}");
    let (addr2, _) = node(chain_for(&w.addr.pk), Node { log: Default::default(), state: 0, submit: Submit::Accept });
    let (ok, out, err) = cli(&w, &["scan", "--node", &addr2, "--network", "local"]);
    assert!(ok, "{out} {err}");
    let (ok, out, err) = cli(&w, &["status", "--node", &addr2, "--network", "local"]);
    assert!(ok && out.contains(&at), "{out} {err}");
    let (ok, out, err) = cli(&w, &["rescan", "--node", &addr2, "--network", "local"]);
    assert!(ok, "{out} {err}");
    let (ok, out, err) = cli_input(&w, &["abandon", &at], "pw\nabandon\n");
    assert!(ok, "{out} {err}");
    let moved = w.path.parent().unwrap().join("outbox").join("abandoned").join(&name);
    assert_eq!(common::plain_payment(&moved), wire, "let go, kept, still readable");
}

/// `submit FILE` on a sealed file asks the passphrase and offers exactly the wire bytes; with no passphrase it offers nothing; a plain file works as it did.
#[test]
fn story_22_14_submit_asks_the_passphrase_and_offers_the_unsealed_bytes() {
    let w = wallet("s22-14-submit", Some(6));
    let (down, _) = node(chain_for(&w.addr.pk), Node { log: Default::default(), state: 0, submit: Submit::Down });
    let (ok, _, _) = cli(&w, &send_args(&w.pair.to_text(agc_constants::Network::LocalNet), &down));
    assert!(!ok, "the first offer got no answer");
    let file = outbox(&w).remove(0);
    let wire = common::plain_payment(&file);
    let inner = handler_saying(chain_for(&w.addr.pk), Node { log: Default::default(), state: 0, submit: Submit::Accept }, 1, 1);
    let seen: Arc<Mutex<Vec<Vec<u8>>>> = Default::default();
    let s = seen.clone();
    let handler: Handler = Arc::new(move |name: &str, bytes: &[u8]| {
        if name == "SubmitAgcPayment" {
            s.lock().unwrap().push(bytes.to_vec());
        }
        inner(name, bytes)
    });
    let addr = serve(handler);
    let (ok, out, err) = cli_input(&w, &["submit", file.to_str().unwrap(), "--node", &addr], "");
    assert!(!ok, "no passphrase: {out} {err}");
    assert!(seen.lock().unwrap().is_empty(), "nothing was offered");
    let (ok, out, err) = cli(&w, &["submit", file.to_str().unwrap(), "--node", &addr]);
    assert!(ok, "{out} {err}");
    {
        let got = seen.lock().unwrap();
        assert_eq!(got.len(), 1);
        assert!(got[0].windows(wire.len()).any(|win| win == wire.as_slice()), "the request carries the unsealed wire bytes");
        assert!(!got[0].windows(4).any(|win| win == b"AGCL"), "and none of the seal");
    }
    let plain = w.path.parent().unwrap().join("outbox").join("plain.agcpay");
    wallet::send::write_wire(&wire, &plain).unwrap();
    let (ok, out, err) = cli(&w, &["submit", plain.to_str().unwrap(), "--node", &addr]);
    assert!(ok && seen.lock().unwrap().len() == 2, "a plain file from before still works: {out} {err}");
    assert_eq!(std::fs::read(&plain).unwrap(), wire, "and is never rewritten");
}

/// `--details-stdin` takes `to`, `amount` and `city` after the passphrase and builds the payment the arguments would; the process's own arguments hold none of them.
#[test]
fn story_22_14_details_stdin_reads_the_lines_after_the_passphrase() {
    let w = wallet("s22-14-stdin", Some(6));
    let (addr, _) = node(chain_for(&w.addr.pk), Node { log: Default::default(), state: 0, submit: Submit::Accept });
    let to = w.pair.to_text(agc_constants::Network::LocalNet);
    let args = ["send", "--details-stdin", "--node", addr.as_str(), "--network", "local"];
    assert!(args.iter().all(|a| !a.contains(&to) && !a.contains("100000000000")), "the arguments hold no address and no amount");
    let (ok, out, err) = cli_input(&w, &args, &format!("pw\nto {to}\namount 100000000000\ncity 3\n"));
    assert!(ok, "{out} {err}");
    assert_eq!(outbox(&w).len(), 1, "the payment was built and written");
    let chosen = wallet::city::Roster::embedded().unwrap().get(3).unwrap().describe();
    assert!(out.contains(&format!("This payment publishes the city: {chosen}")), "the city line came from standard input: {out}");
    assert!(out.contains("owed to the city, in a payment of"), "{out}");
}

/// The store's own id of a payment (what `sent` prints and `receipt` takes) stays the sha-based name, and is not the file's name: the id is in the encrypted store only.
#[test]
fn story_22_14_the_stores_payment_id_is_not_the_file_name() {
    use sha2::{Digest, Sha256};
    let w = wallet("s22-14-id", Some(6));
    let (addr, _) = node(chain_for(&w.addr.pk), Node { log: Default::default(), state: 0, submit: Submit::Accept });
    let (ok, out, err) = cli(&w, &send_args(&w.pair.to_text(agc_constants::Network::LocalNet), &addr));
    assert!(ok, "{out} {err}");
    let file = outbox(&w).remove(0);
    let wire = common::plain_payment(&file);
    let sha: String = Sha256::digest(&wire)[..8].iter().map(|b| format!("{b:02x}")).collect();
    let id = records_of(&w.path).remove(0).payment;
    assert_eq!(id, sha, "the id is the first 8 bytes of sha256(wire)");
    assert_ne!(format!("{id}.agcpay"), file.file_name().unwrap().to_string_lossy(), "and it is not the file's name");
    let (ok, out, err) = cli(&w, &["sent"]);
    assert!(ok && out.contains(&id), "`sent` prints the id: {out} {err}");
}

/// **Story 28.9:** a wallet file from before a test network reset (its note tree starts from another first leaf) shows none of what it recorded, names the one
/// command, and that command keeps the seed, the keys and the address. The command is run as printed.
#[test]
fn story_28_9_a_wallet_of_another_genesis_shows_nothing_old_and_names_the_command_that_keeps_the_keys() {
    let w = wallet("reset", Some(6));
    let old_note = {
        let mut s = Store::open(&w.path, "pw").unwrap();
        let mut h = Hasher::new().unwrap();
        let note = Note { leaf_index: Some(1), ..Note::new(&mut h, w.addr.pk, 7_777 * COIN, from_u64(77), 0).unwrap() };
        s.apply_scanned_block_with_tree(&mut h, 1, &[0x11; 32], std::slice::from_ref(&note), 1, &[note.commitment], Some(&from_u64(0x01D1))).unwrap();
        s.mark_tree_verified().unwrap();
        s.flush().unwrap();
        assert_eq!(s.notes().unwrap().len(), 1, "control: the old file holds a coin");
        note.commitment
    };
    let before = std::fs::read(&w.path).unwrap();
    let (ok, address_before, err) = cli(&w, &["address", "--network", "local"]);
    assert!(ok, "{err}");

    let (addr, log) = node(chain_for(&w.addr.pk), Node { log: Default::default(), state: 0, submit: Submit::Accept });
    let with_node = |cmd: &'static str| vec![cmd, "--node", addr.as_str(), "--network", "local"];
    let path = w.path.to_str().unwrap();
    for (args, names) in [
        (vec!["list", "--network", "local"], "HOST:PORT"),
        (vec!["sweep", "--network", "local"], "HOST:PORT"),
        (vec!["sent"], "HOST:PORT"),
        (vec!["receipt", "0123456789abcdef"], "HOST:PORT"),
        (with_node("scan"), addr.as_str()),
        (with_node("status"), addr.as_str()),
        (send_args(&w.pair.to_text(Network::LocalNet), &addr), addr.as_str()),
    ] {
        let (ok, out, err) = cli(&w, &args);
        let command = format!("agc-wallet --wallet {path} rescan --network local --node {names}");
        assert!(!ok && err.contains("another genesis") && err.contains("test network reset") && err.contains(&command), "{args:?}: {out}{err}");
        assert!(!out.contains("7,777") && !out.contains("7777"), "{args:?}: no old coin is shown: {out}");
    }
    assert!(log.lock().unwrap().is_empty(), "no node was asked anything");
    assert!(std::fs::read(&w.path).unwrap() == before, "and the file was not written");

    // The command, as printed.
    let (_, _, err) = cli(&w, &with_node("scan"));
    let printed = err.lines().find_map(|l| l.trim().strip_prefix("agc-wallet ")).expect("a command line");
    let args: Vec<&str> = printed.split(' ').collect();
    assert_eq!(args[..2], ["--wallet", path], "{printed}");
    let (ok, out, err) = cli(&w, &args[2..]);
    assert!(ok, "{out} {err}");

    let (ok, address_after, err) = cli(&w, &["address", "--network", "local"]);
    assert!(ok, "{err}");
    assert_eq!(address_after, address_before, "the same keys");
    let (ok, out, err) = cli(&w, &["list", "--network", "local"]);
    assert!(ok, "{out} {err}");
    let s = Store::open(&w.path, "pw").unwrap();
    let notes = s.notes().unwrap();
    assert_eq!(notes.len(), HEIGHT as usize, "this chain's coins");
    assert!(notes.iter().all(|n| n.commitment != old_note), "and none of the old chain's");
}


// ---- the preview and the typed yes (wallet-ux 6.2) ------------------------------------------------------------------------------------------------

/// Runs the binary with a pseudo-terminal as its standard input, as a person at a shell has it, and types `typed` there. `assets` is where it looks for the
/// prover. The passphrase goes the same way (`--passphrase-stdin`).
fn at_a_terminal(w: &Wallet, args: &[&str], typed: &str, assets: &Path) -> (bool, String, String) {
    use std::io::Write;
    use std::os::fd::FromRawFd;
    use std::process::{Command, Stdio};
    let (mut master, mut slave) = (0, 0);
    // SAFETY: openpty writes two file descriptors into the two integers, and each is owned by exactly one `File` below.
    let rc = unsafe { libc::openpty(&mut master, &mut slave, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut()) };
    assert_eq!(rc, 0, "openpty");
    let (mut master, slave) = unsafe { (std::fs::File::from_raw_fd(master), std::fs::File::from_raw_fd(slave)) };
    let c = Command::new(env!("CARGO_BIN_EXE_agc-wallet"))
        .args(["--wallet", w.path.to_str().unwrap(), "--passphrase-stdin"])
        .args(args)
        .env("AGC_PLONK_DIR", assets)
        .stdin(Stdio::from(slave))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // The end-of-input key last, so a command that asks for more than was typed ends instead of waiting for ever.
    master.write_all(format!("{typed}\x04").as_bytes()).unwrap();
    let o = c.wait_with_output().unwrap();
    drop(master);
    (o.status.success(), String::from_utf8_lossy(&o.stdout).into(), String::from_utf8_lossy(&o.stderr).into())
}

/// No payment was offered, written or recorded as sent, so every note is as spendable as it was.
fn assert_nothing_was_sent(w: &Wallet, log: &Arc<Mutex<Vec<String>>>) {
    assert_eq!(count(log, "SubmitAgcPayment"), 0);
    assert!(outbox(w).is_empty(), "{:?}", outbox(w));
    assert!(Store::open(&w.path, "pw").unwrap().sent_records().unwrap().is_empty());
}

const QUESTION: &str = "Type `yes` to go on";

/// The preview is on the screen BEFORE the proof is made: with no prover to be found the command fails at proving, and has said everything by then. With no
/// terminal on standard input it asks nothing.
#[test]
fn a_send_says_what_it_will_pay_before_it_proves_it() {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let w = wallet("preview", Some(6));
    let (addr, log) = node(chain_for(&w.addr.pk), Node { log: Default::default(), state: 0, submit: Submit::Accept });
    let to = w.pair.to_text(agc_constants::Network::LocalNet);
    let no_prover = w.path.parent().unwrap().join("no-prover-here");
    let mut c = Command::new(env!("CARGO_BIN_EXE_agc-wallet"))
        .args(["--wallet", w.path.to_str().unwrap(), "--passphrase-stdin"])
        .args(send_args(&to, &addr))
        .env("AGC_PLONK_DIR", &no_prover)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    c.stdin.take().unwrap().write_all(b"pw\n").unwrap();
    let o = c.wait_with_output().unwrap();
    let (out, err) = (String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    assert!(!o.status.success() && err.contains("agc_prover"), "it stops at the missing prover: {out} {err}");
    let city = wallet::city::Roster::embedded().unwrap().get(6).unwrap().describe();
    assert!(out.contains("Before anything is proved:"), "{out}");
    assert!(out.contains(&format!("Recipient: {}...{} ({} characters)", &to[..16], &to[to.len() - 16..], to.len())), "the recipient, short: {out}");
    assert!(out.contains("Amount:    100.000000000 AGC"), "{out}");
    assert!(out.contains(&format!("City:      {city}")), "{out}");
    for line in ["Fee:       ", "Owed:      ", "Change:    "] {
        assert!(out.contains(line), "{line}: {out}");
    }
    assert!(!out.contains(QUESTION), "no question without a terminal: {out}");
    assert_nothing_was_sent(&w, &log);
    // The fingerprint of the whole address, the one the receiver's `address` shows.
    let (ok, shown, err) = cli(&w, &["address", "--network", "local"]);
    assert!(ok, "{err}");
    let print = shown.lines().find_map(|l| l.strip_prefix("Fingerprint: ")).expect("`address` shows a fingerprint");
    assert_eq!(print, wallet::words::address_fingerprint(&to));
    assert!(out.contains(&format!("\n  Fingerprint: {print}\n")) && out.contains(wallet::words::FINGERPRINT_USE), "{out}");
    assert!(shown.contains(wallet::words::FINGERPRINT_USE), "{shown}");
}

/// Two addresses that show the same two ends and length do not share a fingerprint: it is made from every character.
#[test]
fn addresses_with_equal_ends_have_different_fingerprints() {
    let w = wallet("fingerprint-ends", None);
    let one = w.pair.to_text(agc_constants::Network::LocalNet);
    let mut other = one.clone().into_bytes();
    let middle = other.len() / 2;
    other[middle] = if other[middle] == b'2' { b'3' } else { b'2' };
    let other = String::from_utf8(other).unwrap();
    assert_eq!(wallet::words::short_address(&one), wallet::words::short_address(&other), "the ends cannot tell them apart");
    let (a, b) = (wallet::words::address_fingerprint(&one), wallet::words::address_fingerprint(&other));
    assert_ne!(a, b);
    for print in [&a, &b] {
        let groups: Vec<&str> = print.split(' ').collect();
        assert_eq!((groups.len(), groups.iter().all(|g| g.len() == 4)), (5, true), "{print}");
        assert!(print.chars().all(|c| c == ' ' || "23456789ABCDEFGHJKLMNPQRSTUVWXYZ".contains(c)), "{print}");
    }
}

/// At a terminal the payment waits for the word `yes`. Anything else, or the end of input, leaves nothing behind; the same wallet then pays on `yes`, and the
/// figures it was asked about are the ones the payment carries.
#[test]
fn at_a_terminal_anything_but_yes_proves_and_sends_nothing() {
    let w = wallet("asked", Some(6));
    let (addr, log) = node(chain_for(&w.addr.pk), Node { log: Default::default(), state: 0, submit: Submit::Accept });
    let to = w.pair.to_text(agc_constants::Network::LocalNet);
    for answer in ["no\n", "y\n", "YES please\n", "\n", ""] {
        let (ok, out, err) = at_a_terminal(&w, &send_args(&to, &addr), &format!("pw\n{answer}"), common::assets());
        assert!(!ok, "{answer:?}: {out} {err}");
        assert!(out.contains("Before anything is proved:") && out.contains(QUESTION), "{answer:?}: {out}");
        assert!(err.starts_with("Nothing was sent: you did not type `yes`"), "{answer:?}: {err}");
        assert_nothing_was_sent(&w, &log);
    }
    let (ok, out, err) = at_a_terminal(&w, &send_args(&to, &addr), "pw\nyes\n", common::assets());
    assert!(ok, "{out} {err}");
    assert_eq!((count(&log, "SubmitAgcPayment"), outbox(&w).len()), (1, 1));
    let shown = |name: &str| out.lines().find_map(|l| l.trim_start().strip_prefix(name)).unwrap_or_else(|| panic!("no {name}: {out}")).trim().to_string();
    let (fee, owed) = (shown("Fee:"), shown("Owed:").replace(" to the city", ""));
    assert!(out.contains(&format!("Fee {fee} and {owed} owed to the city")), "what was asked about is what was paid: {out}");
}

/// `--yes` answers for a person who is there; `sweep` asks the same question as `send`.
#[test]
fn yes_may_be_given_as_a_flag_and_a_sweep_asks_too() {
    let w = wallet("flag", Some(6));
    let (addr, log) = node(chain_for(&w.addr.pk), Node { log: Default::default(), state: 0, submit: Submit::Accept });
    let to = w.pair.to_text(agc_constants::Network::LocalNet);
    let mut args = send_args(&to, &addr);
    args.push("--yes");
    let (ok, out, err) = at_a_terminal(&w, &args, "pw\n", common::assets());
    assert!(ok, "{out} {err}");
    assert!(out.contains("Before anything is proved:") && !out.contains(QUESTION), "{out}");
    assert_eq!(count(&log, "SubmitAgcPayment"), 1);
    let (ok, _, err) = cli(&w, &["list", "--yes", "--network", "local"]);
    assert!(!ok && err.contains("--yes applies only to send and sweep"), "{err}");

    let (w, chain) = wallet_with_award("sweepasked");
    let (addr, log) = node(chain(), Node { log: Default::default(), state: 0, submit: Submit::Accept });
    let sweep = ["sweep", "--node", addr.as_str(), "--network", "local"];
    let (ok, out, err) = at_a_terminal(&w, &sweep, "pw\nno\n", common::assets());
    assert!(!ok && out.contains("Recipient: your own address (a sweep)") && out.contains(QUESTION), "{out} {err}");
    assert!(err.starts_with("Nothing was sent: you did not type `yes`"), "{err}");
    assert_nothing_was_sent(&w, &log);
    let (ok, out, err) = at_a_terminal(&w, &sweep, "pw\nyes\n", common::assets());
    assert!(ok, "{out} {err}");
    assert_eq!((count(&log, "SubmitAgcPayment"), outbox(&w).len()), (1, 1));
}

// ---- a new wallet's passphrase ----------------------------------------------------------------------------------------------------

/// `create` and `restore` make no file under a passphrase of fewer than 12 bytes; a file already sealed under a shorter one still opens.
#[test]
fn a_new_wallet_needs_a_passphrase_of_twelve_bytes_and_an_older_file_still_opens() {
    let old = wallet("short-passphrase", None);
    let (ok, out, err) = cli(&old, &["address", "--network", "local"]);
    assert!(ok, "{out} {err}");

    let phrase = Keys::phrase(&[7; 32]).unwrap();
    let dir = old.path.parent().unwrap();
    for (command, before) in [("create", String::new()), ("restore", format!("{}\n", &*phrase))] {
        let new = Wallet { path: dir.join(format!("{command}.agcw")), addr: old.addr, pair: old.pair.clone() };
        let typed = |passphrase: &str| format!("{before}{passphrase}\n{passphrase}\nI understand that losing my seed means losing my coins permanently\n");
        for short in ["", "a", "eleven byte"] {
            let (ok, out, err) = cli_input(&new, &[command, "--network", "local"], &typed(short));
            assert!(!ok && err.contains("at least 12 bytes"), "{command} {short:?}: {out} {err}");
            assert!(!new.path.exists(), "{command} {short:?} made a file");
        }
        let (ok, out, err) = cli_input(&new, &[command, "--network", "local"], &typed("twelve bytes"));
        assert!(ok && new.path.exists(), "{command}: {out} {err}");
    }
}
