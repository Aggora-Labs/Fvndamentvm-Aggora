//! Story 21.24b (D-835, T18): the wallet speaks TLS to its node with the node's certificate PINNED. `[CANDIDATE]`; nothing here clears I-9.
//! A local gRPC server with TLS (tonic's, the test side only) holds a self-signed certificate whose NAME is `not-the-host.example`: the wallet connects to an
//! address that name does not match, so a pass shows the pin replaces name checking. The server counts the requests it is sent and keeps the `authorization`
//! header of the last. The certificate and key in `tests/data/tls/` are a TEST pair made for this file (`openssl req -x509 -newkey ec ... -subj /CN=not-the-host.example`),
//! published and worthless; `node-cert.sha256` is the SHA-256 of its DER. The pair was made again on 2026-12-11 by Story 16.40 (the first was never committed, its `.pem`
//! files being ignored), and `node-cert.sha256` is the SHA-256 of the new certificate's DER.
//! The real two-host leg is Story 21.30. Run: `cargo test --release story_21_24b_` (OWED in the no-test window of 2026-12-09).
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use wallet::grpc::GrpcTransport;
use wallet::pinned_tls::{parse_pin, PinnedTls};
use wallet::submit::TransportError;

mod stub {
    use std::{convert::Infallible, future::Future, pin::Pin, sync::atomic::{AtomicUsize, Ordering}, sync::{Arc, Mutex}, task::{Context, Poll}};
    use tonic::codegen::{http, Service};

    #[derive(Clone, PartialEq, prost::Message)]
    pub struct Req {
        #[prost(bool, tag = "1")]
        pub with_city: bool,
        #[prost(uint32, tag = "2")]
        pub city: u32,
    }
    /// The fields of `GetAgcTermResponse` the wallet's check reads; the rest are empty (no seal, no city).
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
    }

    #[derive(Clone)]
    pub struct Node {
        pub requests: Arc<AtomicUsize>,
        pub last_auth: Arc<Mutex<Option<String>>>,
    }

    impl tonic::server::NamedService for Node {
        const NAME: &'static str = "tari.rpc.BaseNode";
    }

    struct Unary;
    impl tonic::server::UnaryService<Req> for Unary {
        type Response = Resp;
        type Future = std::future::Ready<Result<tonic::Response<Resp>, tonic::Status>>;
        fn call(&mut self, _: tonic::Request<Req>) -> Self::Future {
            std::future::ready(Ok(tonic::Response::new(Resp { tip_height: 100, tip_epoch: 10, term: 0, next_boundary: 300, epochs_to_boundary: 290 })))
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
            self.requests.fetch_add(1, Ordering::SeqCst);
            *self.last_auth.lock().unwrap() = req.headers().get("authorization").and_then(|v| v.to_str().ok()).map(str::to_string);
            Box::pin(async move {
                if req.uri().path() != "/tari.rpc.BaseNode/GetAgcTerm" {
                    return Ok(tonic::Status::unimplemented("only GetAgcTerm").into_http());
                }
                let mut grpc = tonic::server::Grpc::new(tonic::codec::ProstCodec::<Resp, Req>::default());
                Ok(grpc.unary(Unary, req).await)
            })
        }
    }
}

struct Server {
    port: u16,
    requests: Arc<AtomicUsize>,
    last_auth: Arc<Mutex<Option<String>>>,
}

/// Serves on `0.0.0.0` (so a LAN address reaches it) with TLS from the test pair, or in plaintext.
fn serve(tls: bool) -> Server {
    let port = std::net::TcpListener::bind("0.0.0.0:0").unwrap().local_addr().unwrap().port();
    let node = stub::Node { requests: Arc::default(), last_auth: Arc::default() };
    let server = Server { port, requests: node.requests.clone(), last_auth: node.last_auth.clone() };
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/tls");
    let cert = std::fs::read(dir.join("node-cert.pem")).unwrap();
    let key = std::fs::read(dir.join("node-key.pem")).unwrap();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        rt.block_on(async move {
            let mut builder = tonic::transport::Server::builder();
            if tls {
                builder = builder.tls_config(tonic::transport::ServerTlsConfig::new().identity(tonic::transport::Identity::from_pem(cert, key))).unwrap();
            }
            builder.add_service(node).serve(([0, 0, 0, 0], port).into()).await.unwrap();
        });
    });
    for _ in 0..100 {
        if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    server
}

/// The pin of the test certificate, from the file made by `openssl x509 -outform DER | sha256sum`.
fn right_pin() -> [u8; 32] {
    let text = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/tls/node-cert.sha256")).unwrap();
    parse_pin(&text).expect("the pin file is 64 hex characters")
}

/// An address of this machine that is not loopback (the route a packet to a documentation address would take; nothing is sent), or loopback when there is none.
fn lan_ip() -> String {
    let s = std::net::UdpSocket::bind("0.0.0.0:0").unwrap();
    match s.connect("192.0.2.1:9").and_then(|_| s.local_addr()) {
        Ok(a) if !a.ip().is_unspecified() => a.ip().to_string(),
        _ => "127.0.0.1".to_string(),
    }
}

fn unreachable_text(e: TransportError) -> String {
    let TransportError::Unreachable(why) = e else { panic!("{e:?}") };
    why
}

#[test]
fn story_21_24b_the_right_pin_completes_a_request_to_an_address_the_certificate_does_not_name() {
    let s = serve(true);
    for host in ["127.0.0.1".to_string(), lan_ip()] {
        let before = s.requests.load(Ordering::SeqCst);
        // https needs no --allow-plaintext: the pin is the decision.
        let t = GrpcTransport::new_with_tls(&format!("https://{host}:{}", s.port), false, Some(PinnedTls::new(right_pin(), None).unwrap())).unwrap();
        let view = t.term(None).unwrap_or_else(|e| panic!("{host}: {e:?}"));
        assert_eq!(view.tip_epoch, 10, "{host}");
        assert_eq!(s.requests.load(Ordering::SeqCst), before + 1, "{host}: one request reached the node");
    }
}

#[test]
fn story_21_24b_a_certificate_that_differs_from_the_pin_is_refused_before_any_request() {
    let s = serve(true);
    let mut wrong = right_pin();
    wrong[0] ^= 0xff;
    let t = GrpcTransport::new_with_tls(&format!("https://127.0.0.1:{}", s.port), false, Some(PinnedTls::new(wrong, Some("node:secret-password")).unwrap())).unwrap();
    let why = unreachable_text(t.term(None).expect_err("a certificate that is not the pinned one"));
    assert!(why.contains("does not match your pin") && why.contains("Nothing was sent"), "{why}");
    assert!(why.contains(&wallet::pinned_tls::hex(&wrong)), "it names the pin: {why}");
    assert!(why.contains(&wallet::pinned_tls::hex(&right_pin())), "it names the hash it saw: {why}");
    assert!(!why.contains("secret-password"), "the password is never printed: {why}");
    assert_eq!(s.requests.load(Ordering::SeqCst), 0, "the server was sent no request");
    assert_eq!(*s.last_auth.lock().unwrap(), None, "and no credentials");
}

#[test]
fn story_21_24b_an_unpinned_https_is_refused_by_name_as_before() {
    let s = serve(true);
    for allow in [false, true] {
        let why = unreachable_text(GrpcTransport::new_with_tls(&format!("https://127.0.0.1:{}", s.port), allow, None).err().expect("refused"));
        assert!(why.contains("https:// is not supported: this wallet has no TLS") && why.contains("--node-cert-sha256"), "{why}");
    }
    // another scheme stays refused by name, with or without a pin
    for tls in [None, Some(PinnedTls::new(right_pin(), None).unwrap())] {
        let why = unreachable_text(GrpcTransport::new_with_tls("ftp://127.0.0.1:1", false, tls).err().expect("refused"));
        assert!(why.contains("ftp:// is not supported"), "{why}");
    }
    assert_eq!(s.requests.load(Ordering::SeqCst), 0);
}

#[test]
fn story_21_24b_a_pin_with_http_is_refused_with_its_own_message() {
    for node in ["http://127.0.0.1:1", "127.0.0.1:1", "192.168.1.20:18142"] {
        let why = unreachable_text(GrpcTransport::new_with_tls(node, false, Some(PinnedTls::new(right_pin(), None).unwrap())).err().expect("refused"));
        assert!(why.contains("--node-cert-sha256 pins a certificate, and an http:// address has none"), "{node}: {why}");
    }
}

#[test]
fn story_21_24b_basic_auth_goes_over_the_pinned_channel_and_never_over_plain_http() {
    let s = serve(true);
    let tls = PinnedTls::new(right_pin(), Some("node:secret")).unwrap();
    assert!(!format!("{tls:?}").contains("secret"), "the credentials are not in Debug output");
    GrpcTransport::new_with_tls(&format!("https://127.0.0.1:{}", s.port), false, Some(tls)).unwrap().term(None).unwrap();
    // base64("node:secret")
    assert_eq!(s.last_auth.lock().unwrap().as_deref(), Some("Basic bm9kZTpzZWNyZXQ="));
    assert_eq!(wallet::pinned_tls::basic_header_for_test("node:secret"), "Basic bm9kZTpzZWNyZXQ=");
    assert_eq!(wallet::pinned_tls::basic_header_for_test("a:b"), "Basic YTpi");
    // A transport to a plain http node holds no credentials, so it sends none.
    let plain = serve(false);
    GrpcTransport::new_with_tls(&format!("http://127.0.0.1:{}", plain.port), false, None).unwrap().term(None).unwrap();
    assert_eq!(plain.requests.load(Ordering::SeqCst), 1);
    assert_eq!(*plain.last_auth.lock().unwrap(), None, "no Authorization header on plain http");
    // And credentials without a `user:password` shape are refused when the pin is made.
    assert!(PinnedTls::new(right_pin(), Some("nocolon")).is_err());
}

#[test]
fn story_21_24b_a_pin_is_read_with_or_without_colons_and_a_bad_one_is_refused() {
    let plain = wallet::pinned_tls::hex(&right_pin());
    let colons: Vec<String> = plain.as_bytes().chunks(2).map(|c| String::from_utf8(c.to_vec()).unwrap().to_uppercase()).collect();
    assert_eq!(parse_pin(&colons.join(":")).unwrap(), right_pin());
    assert_eq!(parse_pin(&plain.to_uppercase()).unwrap(), right_pin());
    for bad in ["", "abcd", &plain[..62], &format!("{plain}00"), &plain.replace('0', "g")] {
        assert!(parse_pin(bad).is_err(), "{bad:?}");
    }
}
