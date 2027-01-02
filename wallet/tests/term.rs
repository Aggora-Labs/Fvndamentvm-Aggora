//! Story 10.6 (D-208, D-211): the wallet warns, with notice, when the city it would publish is announced for removal, and never builds a spend
//! that names a removed city. Pure: the node's answer is a value (`TermView`); the wire decode is tested in `grpc.rs` and against a real node in
//! `agc_node`'s `agc_payment_e2e`. Needs no `bb`.
use wallet::city::CityError;
use wallet::term::{check_city, notice_for, spend_verdict, Building, CityNotice, CityTerm, NamedRemoval, TermView};

const CITY: u32 = 7;

/// A node at epoch `tip_epoch`, in the term that ends at boundary 300, whose latest seal names `CITY` (when `named`) with a public reason.
fn view(tip_epoch: u32, named: bool, removed_epoch: Option<u32>) -> TermView {
    let next = (tip_epoch / 300 + 1) * 300;
    TermView {
        tip_height: u64::from(tip_epoch) * 10,
        tip_epoch,
        term: tip_epoch / 300,
        next_boundary: u64::from(next),
        epochs_to_boundary: u64::from(next) - u64::from(tip_epoch),
        sealed: named,
        complete: named,
        named_for_removal: if named { vec![NamedRemoval { city: CITY, reason_code: 3, reason: "no payout for a whole term".into() }] } else { vec![] },
        removed: removed_epoch.map(|e| vec![(CITY, e)]).unwrap_or_default(),
        city: Some(CityTerm { city: CITY, annual_rate: if removed_epoch.is_some() { 0 } else { 1_000 }, removed_epoch, named_for_removal: named }),
    }
}

#[test]
fn a_city_the_seal_names_is_a_warning_with_the_epochs_of_notice_and_the_way_out() {
    // 12 epochs of notice is the least a seal gives (`DECISION_NOTICE_EPOCHS`); the warning counts down from whatever the node says.
    for notice in [12u64, 30, 1] {
        let v = view(300 - notice as u32, true, None);
        let n = check_city(CITY, &v).expect("a warning is not a refusal");
        let CityNotice::NamedForRemoval { boundary, epochs_of_notice, reason_code, ref reason, .. } = n else { panic!("{n:?}") };
        assert_eq!((boundary, epochs_of_notice, reason_code, reason.as_str()), (300, notice, 3, "no payout for a whole term"));
        let m = n.message("n:1").unwrap();
        assert!(m.starts_with("Your node (n:1) reports "), "whose word comes first: {m}");
        assert!(m.contains(&format!("{notice} epoch")) && m.contains("no payout for a whole term"), "{m}");
        assert!(m.contains("city set") && m.contains("--city"), "it offers to choose again: {m}");
        assert!(m.contains("still a valid destination"), "and says the spend still works until then: {m}");
    }
    assert!(!view(299, true, None).city.unwrap().removed_epoch.is_some());
    let one = check_city(CITY, &view(299, true, None)).unwrap().message("n:1").unwrap();
    assert!(one.contains("1 epoch from now"), "singular: {one}");
}

/// ⭐ **Story 21.5 (cases C3, C4): `sweep` has `send`'s rule.** An announced removal warns and stops neither, each with its own way out; a claimed
/// removal stops both without the flag and is set aside for both with it.
#[test]
fn story_21_5_a_sweep_and_a_send_share_one_verdict() {
    let named = view(280, true, None);
    let gone = view(300, false, Some(300));
    let first = "Your node (n:1) reports ";
    for despite in [false, true] {
        let said = spend_verdict("n:1", check_city(CITY, &named), despite, Building::Sweep).expect("a warning never stops").expect("it is said");
        assert!(said.starts_with(first) && said.contains("20 epochs from now"), "{said}");
        assert!(said.contains("this sweep goes on") && !said.contains("city set") && !said.contains("--city"), "{said}");
        let said = spend_verdict("n:1", check_city(CITY, &named), despite, Building::Payment).expect("a warning never stops").expect("it is said");
        assert!(said.starts_with(first) && said.contains("city set") && !said.contains("this sweep"), "{said}");
    }
    for (building, nothing, built) in [(Building::Payment, "Nothing was spent", "builds the payment"), (Building::Sweep, "Nothing was swept", "builds the sweep")] {
        let stop = spend_verdict("n:1", check_city(CITY, &gone), false, building).expect_err("a claimed removal stops");
        assert!(stop.starts_with(first) && stop.contains(nothing) && stop.contains("--despite-node-claim"), "{stop}");
        let said = spend_verdict("n:1", check_city(CITY, &gone), true, building).expect("set aside").expect("it is said");
        assert!(said.starts_with(first) && said.contains(built) && said.contains("may refuse"), "{said}");
        assert_eq!(spend_verdict("n:1", Ok(CityNotice::Fine), false, building), Ok(None));
    }
}

/// Story 21.5: the removed list the wallet now judges by is refused where it claims a removal at epoch 0, which no removal has. HONEST CONTROL: the
/// same answer with epoch 300 decodes.
#[test]
fn story_21_5_a_removed_list_entry_at_epoch_0_is_a_malformed_answer() {
    use prost::Message;
    let answer = |removed_epoch| {
        let city = stub::CityMsg { city: 6, annual_rate: "0".into(), removed: true, removed_epoch: 300, named_for_removal: false };
        let mut r = stub_answer(300, city, vec![]);
        r.has_city = false;
        r.city = None;
        r.removed = vec![stub::RemovedCity { city: 6, removed_epoch }];
        wallet::grpc::decode_term_bytes(None, &r.encode_to_vec())
    };
    assert_eq!(answer(300).expect("an honest answer").removed, vec![(6, 300)]);
    let e = format!("{:?}", answer(0).expect_err("epoch 0"));
    assert!(e.contains("removed at epoch 0"), "{e}");
}

#[test]
fn a_replacement_seal_that_no_longer_names_the_city_lifts_the_warning() {
    assert_eq!(check_city(CITY, &view(200, false, None)), Ok(CityNotice::Fine));
    assert_eq!(CityNotice::Fine.message("n:1"), None);
}

#[test]
fn a_removed_city_is_refused_so_the_wallet_never_builds_a_spend_that_names_it() {
    for tip in [299u32, 300, 450] {
        let v = view(tip, false, Some(300));
        assert_eq!(check_city(CITY, &v), Err(CityError::Removed { city: CITY, removed_epoch: 300, in_force: tip >= 300 }), "tip epoch {tip}");
    }
    let e = check_city(CITY, &view(300, false, Some(300))).unwrap_err().to_string();
    assert!(e.contains("removed city 7 at epoch 300") && e.contains("Nothing was spent") && e.contains("city set") && e.contains("--city"), "{e}");
    assert!(e.starts_with("Your node reports that "), "whose word comes first: {e}");
    // The one block where the flag is one epoch ahead of the tip says "will remove ... from", not "removed".
    let e = check_city(CITY, &view(299, false, Some(300))).unwrap_err().to_string();
    assert!(e.contains("will remove city 7 from epoch 300") && !e.contains("removed city"), "{e}");
    // A removed city beats a stale warning: the removal is the fact.
    assert!(matches!(notice_for(CITY, &view(300, true, Some(300))), CityNotice::Removed { .. }));
}

#[test]
fn an_answer_about_another_city_says_nothing_about_this_one() {
    let v = view(280, true, None);
    assert_eq!(notice_for(CITY + 1, &v), CityNotice::Fine);
    // Story 21.5: the wallet's own answer carries no city's standing; the city is found in the answer's own lists, or in neither.
    let mut whole = v;
    whole.city = None;
    assert!(matches!(notice_for(CITY, &whole), CityNotice::NamedForRemoval { .. }));
    assert_eq!(notice_for(CITY + 1, &whole), CityNotice::Fine);
    whole.removed = vec![(CITY + 1, 150), (CITY, 300)];
    assert_eq!(check_city(CITY, &whole), Err(CityError::Removed { city: CITY, removed_epoch: 300, in_force: false }));
    assert_eq!(check_city(CITY + 1, &whole), Err(CityError::Removed { city: CITY + 1, removed_epoch: 150, in_force: true }));
    whole.named_for_removal = vec![];
    whole.removed = vec![];
    assert_eq!(notice_for(CITY, &whole), CityNotice::Fine);
}

fn run_cli(wallet: &std::path::Path, args: &[&str]) -> (bool, String, String) {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let mut c = Command::new(env!("CARGO_BIN_EXE_agc-wallet"))
        .args(["--wallet", wallet.to_str().unwrap(), "--passphrase-stdin"])
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let _ = c.stdin.take().unwrap().write_all(b"pw\n");
    let o = c.wait_with_output().unwrap();
    (o.status.success(), String::from_utf8_lossy(&o.stdout).into(), String::from_utf8_lossy(&o.stderr).into())
}

#[test]
fn the_cli_says_so_when_the_node_cannot_be_asked_and_takes_node_only_where_it_means_something() {
    use wallet::store::{Kdf, Store};
    let d = std::env::temp_dir().join(format!("agc-term-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let p = d.join("w.agcw");
    let keys = wallet::keys::Keys::from_entropy(&[7u8; 16], agc_constants::Network::MainNet, &mut wallet::hash::Hasher::new().unwrap()).unwrap();
    let mut s = Store::create(&p, "pw", Kdf::TESTING, &[7u8; 16], agc_constants::Network::MainNet, keys.address(), true).unwrap();
    s.set_default_city(6).unwrap();
    drop(s); // Story 18.5: one process holds a store at a time
    // Nothing listens on port 1: the wallet reports that it could not check; it does not pretend the city is fine, and still stops where send stops.
    let (_, out, _) = run_cli(&p, &["city", "show", "--node", "127.0.0.1:1"]);
    assert!(out.contains("Your default city") && out.contains("Could not check this city with the node"), "{out}");
    assert!(!out.contains("no removal announced"), "an unreachable node is never read as 'fine': {out}");
    let to = keys.pair_address().to_text(agc_constants::Network::MainNet);
    let (ok, out, err) = run_cli(&p, &["send", "--to", &to, "--amount", "10", "--node", "127.0.0.1:1"]);
    assert!(!ok && out.contains("Could not check this city with the node") && err.contains("Nothing was sent"), "{out} {err}");
    // --node twice, and --node on a command it means nothing for, are refused.
    let (ok, _, err) = run_cli(&p, &["city", "show", "--node", "a:1", "--node", "b:2"]);
    assert!(!ok && err.contains("--node given twice"), "{err}");
    let (ok, _, err) = run_cli(&p, &["address", "--node", "127.0.0.1:1"]);
    assert!(!ok && err.contains("--node applies only to send, scan, rescan, sweep, submit, status, receipt, check-receipt, compare-archive and city show (and city set)"), "{err}");
}

// ---- a stub node: the real wallet binary against a gRPC server that answers `GetAgcTerm` ----------------------------------------------------
// The messages are re-declared here (a stub, like the wallet's own), field numbers from base_node.proto; `agc_node`'s `agc_payment_e2e` proves the
// wallet's declarations against the node's own types.
mod stub {
    use std::{convert::Infallible, future::Future, pin::Pin, task::{Context, Poll}};
    use tonic::codegen::{http, Service};

    #[derive(Clone, PartialEq, prost::Message)]
    pub struct Req {
        #[prost(bool, tag = "1")]
        pub with_city: bool,
        #[prost(uint32, tag = "2")]
        pub city: u32,
    }
    #[derive(Clone, PartialEq, prost::Message)]
    pub struct Removal {
        #[prost(uint32, tag = "1")]
        pub city: u32,
        #[prost(uint32, tag = "2")]
        pub reason_code: u32,
        #[prost(bytes = "vec", tag = "3")]
        pub reason_text: Vec<u8>,
    }
    #[derive(Clone, PartialEq, prost::Message)]
    pub struct CityMsg {
        #[prost(uint32, tag = "1")]
        pub city: u32,
        #[prost(string, tag = "2")]
        pub annual_rate: String,
        #[prost(bool, tag = "4")]
        pub removed: bool,
        #[prost(uint32, tag = "5")]
        pub removed_epoch: u32,
        #[prost(bool, tag = "6")]
        pub named_for_removal: bool,
    }
    #[derive(Clone, PartialEq, prost::Message)]
    pub struct RemovedCity {
        #[prost(uint32, tag = "1")]
        pub city: u32,
        #[prost(uint32, tag = "2")]
        pub removed_epoch: u32,
    }
    #[derive(Clone, PartialEq, prost::Message)]
    pub struct SealMsg {
        #[prost(uint32, tag = "1")]
        pub revision: u32,
        #[prost(uint32, tag = "2")]
        pub chunk_count: u32,
        #[prost(uint32, tag = "3")]
        pub chunks_received: u32,
        #[prost(bool, tag = "4")]
        pub complete: bool,
    }
    #[derive(Clone, PartialEq, prost::Message)]
    pub struct Resp {
        #[prost(uint64, tag = "1")]
        pub tip_height: u64,
        #[prost(uint32, tag = "2")]
        pub tip_epoch: u32,
        #[prost(uint32, tag = "3")]
        pub term: u32,
        #[prost(uint64, tag = "4")]
        pub next_boundary: u64,
        #[prost(uint64, tag = "5")]
        pub epochs_to_boundary: u64,
        #[prost(bool, tag = "6")]
        pub has_seal: bool,
        #[prost(message, optional, tag = "7")]
        pub seal: Option<SealMsg>,
        #[prost(message, repeated, tag = "8")]
        pub named_for_removal: Vec<Removal>,
        #[prost(message, repeated, tag = "9")]
        pub removed: Vec<RemovedCity>,
        #[prost(bool, tag = "10")]
        pub has_city: bool,
        #[prost(message, optional, tag = "11")]
        pub city: Option<CityMsg>,
    }

    #[derive(Clone)]
    pub struct Node(pub Resp);

    impl tonic::server::NamedService for Node {
        const NAME: &'static str = "tari.rpc.BaseNode";
    }

    struct Unary(Resp);
    impl tonic::server::UnaryService<Req> for Unary {
        type Response = Resp;
        type Future = std::future::Ready<Result<tonic::Response<Resp>, tonic::Status>>;
        fn call(&mut self, request: tonic::Request<Req>) -> Self::Future {
            let mut r = self.0.clone();
            let asked = request.into_inner();
            // Answer for the city asked, whichever it is, with the scripted standing.
            if let (true, Some(c)) = (asked.with_city, r.city.as_mut()) {
                c.city = asked.city;
            } else {
                r.has_city = false;
                r.city = None;
            }
            std::future::ready(Ok(tonic::Response::new(r)))
        }
    }

    impl Service<http::Request<tonic::body::Body>> for Node {
        type Response = http::Response<tonic::body::Body>;
        type Error = Infallible;
        type Future = Pin<Box<dyn Future<Output = Result<Self::Response, Infallible>> + Send>>;
        fn poll_ready(&mut self, _: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
            Poll::Ready(Ok(()))
        }
        fn call(&mut self, req: http::Request<tonic::body::Body>) -> Self::Future {
            let svc = Unary(self.0.clone());
            Box::pin(async move {
                if req.uri().path() != "/tari.rpc.BaseNode/GetAgcTerm" {
                    return Ok(tonic::Status::unimplemented("only GetAgcTerm").into_http());
                }
                let mut grpc = tonic::server::Grpc::new(tonic::codec::ProstCodec::<Resp, Req>::default());
                Ok(grpc.unary(svc, req).await)
            })
        }
    }

    /// Serves `resp` on a free loopback port from a background thread for the rest of the test process; returns `host:port`.
    pub fn serve(resp: Resp) -> String {
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let addr: std::net::SocketAddr = ([127, 0, 0, 1], port).into();
        std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
            rt.block_on(async move {
                tonic::transport::Server::builder().add_service(Node(resp)).serve(addr).await.unwrap();
            });
        });
        for _ in 0..100 {
            if std::net::TcpStream::connect(addr).is_ok() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        addr.to_string()
    }
}

fn stub_answer(tip_epoch: u32, city: stub::CityMsg, named: Vec<stub::Removal>) -> stub::Resp {
    stub::Resp {
        tip_height: u64::from(tip_epoch) * 10,
        tip_epoch,
        term: tip_epoch / 300,
        next_boundary: u64::from((tip_epoch / 300 + 1) * 300),
        epochs_to_boundary: u64::from((tip_epoch / 300 + 1) * 300 - tip_epoch),
        has_seal: !named.is_empty(),
        seal: (!named.is_empty()).then_some(stub::SealMsg { revision: 1, chunk_count: 0, chunks_received: 0, complete: true }),
        named_for_removal: named,
        // As the node serves it: a flagged city is in the whole answer's removed list, whichever question was asked.
        removed: city.removed.then(|| stub::RemovedCity { city: city.city, removed_epoch: city.removed_epoch }).into_iter().collect(),
        has_city: true,
        city: Some(city),
    }
}

/// The wallet's file and the text of its own pair-key address (the format `send --to` takes since Story 24.7a).
fn wallet_with_default(name: &str, city: u32) -> (std::path::PathBuf, String) {
    use wallet::store::{Kdf, Store};
    let d = std::env::temp_dir().join(format!("agc-term-stub-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let p = d.join("w.agcw");
    let keys = wallet::keys::Keys::from_entropy(&[7u8; 16], agc_constants::Network::MainNet, &mut wallet::hash::Hasher::new().unwrap()).unwrap();
    Store::create(&p, "pw", Kdf::TESTING, &[7u8; 16], agc_constants::Network::MainNet, keys.address(), true).unwrap().set_default_city(city).unwrap();
    (p, keys.pair_address().to_text(agc_constants::Network::MainNet))
}

/// ⭐ A node that reports the chosen city REMOVED: `send` refuses with "Nothing was spent" and a failing exit, and does NOT print the "could not check"
/// line; `city show` says the default can no longer be used, distinct from "could not check". A node that reports the city named for removal gets a
/// warning with the notice; one that reports nothing says so.
#[test]
fn a_node_that_reports_the_city_removed_makes_send_refuse_and_city_show_say_so() {
    let removed = stub::CityMsg { city: 6, annual_rate: "0".into(), removed: true, removed_epoch: 300, named_for_removal: false };
    let node = stub::serve(stub_answer(300, removed, vec![]));
    let (p, to) = wallet_with_default("removed", 6);
    let (ok, out, err) = run_cli(&p, &["send", "--to", &to, "--amount", "10", "--node", &node]);
    assert!(!ok, "{out} {err}");
    assert!(err.contains("Nothing was spent") && err.contains("removed city 6 at epoch 300"), "{out} {err}");
    assert!(!out.contains("Could not check") && !err.contains("Nothing was sent"), "a refusal is not 'could not check', and not the DW-69 stop: {out} {err}");
    let (_, out, _) = run_cli(&p, &["city", "show", "--node", &node]);
    assert!(out.contains("can no longer be used") && out.contains("removed city 6 at epoch 300") && !out.contains("Could not check"), "{out}");

    // Flagged one epoch ahead of the tip: "will remove ... from".
    let ahead = stub::CityMsg { city: 6, annual_rate: "5".into(), removed: true, removed_epoch: 300, named_for_removal: false };
    let node = stub::serve(stub_answer(299, ahead, vec![]));
    let (ok, _, err) = run_cli(&p, &["send", "--to", &to, "--amount", "10", "--node", &node]);
    assert!(!ok && err.contains("will remove city 6 from epoch 300") && err.contains("Nothing was spent"), "{err}");

    // Named by the seal with 21 epochs of notice: a warning, and the send goes on to its own (DW-69) stop.
    let named = stub::CityMsg { city: 6, annual_rate: "5".into(), removed: false, removed_epoch: 0, named_for_removal: true };
    let reason = stub::Removal { city: 6, reason_code: 3, reason_text: b"idle for a term".to_vec() };
    let node = stub::serve(stub_answer(279, named, vec![reason]));
    let (ok, out, err) = run_cli(&p, &["send", "--to", &to, "--amount", "10", "--node", &node]);
    assert!(out.contains("21 epochs from now") && out.contains("idle for a term"), "{out}");
    assert!(!ok && err.contains("Nothing was sent"), "a warning does not refuse: {err}");

    // Story 18.1: a reason carrying escape bytes reaches the terminal inert (the decode_term site).
    let named = stub::CityMsg { city: 6, annual_rate: "5".into(), removed: false, removed_epoch: 0, named_for_removal: true };
    let reason = stub::Removal { city: 6, reason_code: 3, reason_text: b"idle\x1b[2J\x07 end".to_vec() };
    let node = stub::serve(stub_answer(279, named, vec![reason]));
    let (_, out, err) = run_cli(&p, &["send", "--to", &to, "--amount", "10", "--node", &node]);
    let all = format!("{out}{err}");
    assert!(all.contains("idle") && all.contains("x1b[2J") && !all.contains('\x1b') && !all.contains('\x07'), "{all:?}");

    // Nothing announced.
    let fine = stub::CityMsg { city: 6, annual_rate: "5".into(), removed: false, removed_epoch: 0, named_for_removal: false };
    let node = stub::serve(stub_answer(100, fine, vec![]));
    let (_, out, _) = run_cli(&p, &["city", "show", "--node", &node]);
    assert!(out.contains("no removal announced"), "{out}");
}

#[test]
fn node_flag_validation() {
    let (p, _) = wallet_with_default("flags", 6);
    for bad in [&["city", "show", "--node"][..], &["city", "show", "--node", "--wallet"][..]] {
        let (ok, _, err) = run_cli(&p, bad);
        assert!(!ok && err.contains("--node needs host:port"), "{bad:?}: {err}");
    }
    for sub in ["search x", "set"] {
        let mut a = vec!["city"];
        a.extend(sub.split(' '));
        a.extend(["--node", "127.0.0.1:1"]);
        let (ok, _, err) = run_cli(&p, &a);
        assert!(!ok && err.contains("--node applies only to `city show`"), "{a:?}: {err}");
    }
    // Story 21.5 (case C7): `city set INDEX` takes `--node` and gives the node's word as `city show` does. A node that cannot be asked is said so.
    let (ok, out, err) = run_cli(&p, &["city", "set", "5", "--node", "127.0.0.1:1"]);
    assert!(ok && out.contains("Default city set to") && out.contains("Could not check this city with the node"), "{out} {err}");
    assert!(!out.contains("no removal announced"), "{out}");
}
