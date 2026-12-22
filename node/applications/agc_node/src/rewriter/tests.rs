// Copyright 2026. The AggoraCoin Project
//
// Story 21.14: the rewriter against a scripted node on loopback. Each lie has its honest control: the rewriter with nothing armed gives the node's own
// bytes. What each lie does to an answer is Story 21.13's function; these tests show it is applied on the wire, to the stated field.
use std::{collections::HashMap, convert::Infallible};

use bytes::Bytes;
use tonic::Code;

use super::*;

/// What the scripted node says to one method: messages (a stream where there are several), or an error.
#[derive(Clone)]
enum Say {
    Messages(Vec<Vec<u8>>),
    Refuse(Code, &'static str),
}

#[derive(Default)]
struct NodeScript {
    says: Mutex<HashMap<&'static str, Say>>,
    asked: Mutex<Vec<(String, Bytes)>>,
    /// The answer to a path `says` does not name: the one read the rewriter makes on its own (the block range route).
    otherwise: Mutex<Option<Say>>,
}

impl NodeScript {
    fn says(&self, path: &'static str, message: &impl Message) {
        self.says.lock().unwrap().insert(path, Say::Messages(vec![message.encode_to_vec()]));
    }

    fn asked(&self, path: &str) -> usize {
        self.asked.lock().unwrap().iter().filter(|(p, _)| p == path).count()
    }
}

async fn scripted() -> (SocketAddr, Arc<NodeScript>) {
    let script = Arc::new(NodeScript::default());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let node = script.clone();
    tokio::spawn(async move {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            let node = node.clone();
            tokio::spawn(async move {
                let service = service_fn(move |request: Request<Incoming>| {
                    let node = node.clone();
                    async move {
                        let path = request.uri().path().to_string();
                        let body = request.into_body().collect().await.unwrap().to_bytes();
                        node.asked.lock().unwrap().push((path.clone(), body));
                        let listed = node.says.lock().unwrap().get(path.as_str()).cloned();
                        let say = listed.or_else(|| node.otherwise.lock().unwrap().clone());
                        Ok::<_, Infallible>(match say {
                            Some(Say::Messages(messages)) => {
                                let mut out = Vec::new();
                                for m in messages {
                                    out.push(0);
                                    out.extend_from_slice(&(m.len() as u32).to_be_bytes());
                                    out.extend_from_slice(&m);
                                }
                                let mut trailers = HeaderMap::new();
                                trailers.insert("grpc-status", HeaderValue::from_static("0"));
                                let body = Full::new(Bytes::from(out))
                                    .with_trailers(async move { Some(Ok::<_, Infallible>(trailers)) })
                                    .map_err(|never| match never {});
                                Response::builder()
                                    .header("content-type", "application/grpc")
                                    .body(body.boxed())
                                    .unwrap()
                            },
                            Some(Say::Refuse(code, text)) => error_response(Status::new(code, text)),
                            None => error_response(Status::unimplemented("the script says nothing of this method")),
                        })
                    }
                });
                // The scripted node sends no `date`, so the relay tests also show the rewriter adds none.
                let _ = hyper::server::conn::http2::Builder::new(TokioExecutor::new())
                    .auto_date_header(false)
                    .serve_connection(TokioIo::new(stream), service)
                    .await;
            });
        }
    });
    (address, script)
}

async fn rewriter(lies: &[Lie], nodes: &[SocketAddr]) -> Vec<SocketAddr> {
    let rewriter = Arc::new(Rewriter::new(lies.iter().copied()));
    let mut listening = Vec::new();
    for node in nodes {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        listening.push(listener.local_addr().unwrap());
        tokio::spawn(rewriter.clone().serve(listener, *node));
    }
    listening
}

/// All of an answer as it came: the status line, the headers, the body and the trailers.
#[derive(Debug, PartialEq)]
struct Got {
    status: u16,
    headers: HeaderMap,
    body: Bytes,
    trailers: Option<HeaderMap>,
}

impl Got {
    /// The gRPC code and message, from the headers (a refusal) or the trailers.
    fn grpc(&self) -> (Code, String) {
        let map = if self.headers.contains_key("grpc-status") { &self.headers } else { self.trailers.as_ref().unwrap() };
        let status = Status::from_header_map(map).unwrap_or_else(|| Status::new(Code::Ok, ""));
        (status.code(), status.message().to_string())
    }

    fn message<M: Message + Default>(&self) -> M {
        assert_eq!(self.grpc().0, Code::Ok, "{self:?}");
        decoded(&self.body).expect("one message")
    }
}

async fn ask(at: SocketAddr, path: &str, request: &impl Message) -> Got {
    let request = Request::post(path)
        .header("content-type", "application/grpc")
        .header("te", "trailers")
        .body(Full::new(framed(request)).map_err(|never| match never {}).boxed())
        .unwrap();
    let (head, body) = forward(at, request).await.unwrap().into_parts();
    let collected = body.collect().await.unwrap();
    let trailers = collected.trailers().cloned();
    Got { status: head.status.as_u16(), headers: head.headers, body: collected.to_bytes(), trailers }
}

fn note(leaf_index: u64) -> tari_rpc::AgcPublicNote {
    tari_rpc::AgcPublicNote { leaf_index, pk: vec![7; 32], amount: 5, r: vec![1; 32], stamp: 0, commitment: vec![2; 32], tag_field: vec![3; 32] }
}

/// A chain of `tip + 1` blocks with one public note each.
fn public_notes(tip: u64) -> tari_rpc::AgcPublicNotesResponse {
    tari_rpc::AgcPublicNotesResponse {
        tip_height: tip,
        tip_hash: vec![tip as u8; 32],
        tip_note_root: vec![0x80 | tip as u8; 32],
        max_range: 256,
        blocks: (1..=tip)
            .map(|h| tari_rpc::AgcPublicBlock {
                height: h,
                hash: vec![h as u8; 32],
                prev_hash: vec![h as u8 - 1; 32],
                epoch: 0,
                first_index: h,
                output_count: 1,
                notes: vec![note(h)],
            })
            .collect(),
        ..Default::default()
    }
}

fn encrypted_outputs(tip: u64) -> tari_rpc::AgcEncryptedOutputsResponse {
    tari_rpc::AgcEncryptedOutputsResponse {
        tip_height: tip,
        tip_hash: vec![tip as u8; 32],
        max_range: 32,
        max_outputs: 32_768,
        blocks: (1..=tip)
            .map(|h| tari_rpc::AgcEncryptedBlock {
                height: h,
                hash: vec![h as u8; 32],
                first_index: 2 * h,
                output_count: 2,
                outputs: (0..2).map(|o| tari_rpc::AgcEncryptedOutput { offset: o, tag: 7, ..Default::default() }).collect(),
                nullifiers: vec![vec![0x4E; 32]],
            })
            .collect(),
        next_height: tip + 1,
        ..Default::default()
    }
}

fn included(height: u64, tip: u64) -> tari_rpc::AgcPaymentStatusResponse {
    tari_rpc::AgcPaymentStatusResponse {
        state: tari_rpc::AgcPaymentState::AgcPaymentIncluded as i32,
        included_height: height,
        tip_height: tip,
        safe_depth: 1_440,
        spent_by: tari_rpc::AgcSpentBy::This as i32,
        ..Default::default()
    }
}

fn notes_request() -> tari_rpc::AgcPublicNotesRequest {
    tari_rpc::AgcPublicNotesRequest { start_height: 1, end_height: 100 }
}

fn status_request(with_evidence: bool) -> tari_rpc::AgcPaymentStatusRequest {
    tari_rpc::AgcPaymentStatusRequest {
        nullifier: vec![0x4E; 32],
        payment: vec![0x11; tari_core::validation::payment::PAIR_WIRE_LEN],
        with_evidence,
    }
}

/// A scripted node that has an answer for every method a lie touches, at tip `tip`.
fn answers_everything(script: &NodeScript, tip: u64) {
    script.says(PUBLIC_NOTES, &public_notes(tip));
    script.says(ENCRYPTED_OUTPUTS, &encrypted_outputs(tip));
    script.says(CIPHERTEXTS, &tari_rpc::AgcCiphertextsResponse { height: 2, hash: vec![2; 32], max_positions: 4_096, outputs: vec![], ..Default::default() });
    script.says(HEADER_RANGE, &tari_rpc::AgcHeaderRangeResponse {
        tip_height: tip,
        tip_hash: vec![tip as u8; 32],
        max_range: 128,
        headers: (1..=tip).map(|h| vec![h as u8; 155]).collect(),
        ..Default::default()
    });
    script.says(PAYMENT_STATUS, &included(tip, tip));
    script.says(SUBMIT_PAYMENT, &tari_rpc::SubmitAgcPaymentResponse { ..Default::default() });
    script.says(CITY_COUNTERS, &tari_rpc::AgcCityCountersResponse {
        tip_height: tip,
        tip_hash: vec![tip as u8; 32],
        total_cities: 1,
        page_size: 1,
        page: 0,
        cities: vec![],
        ..Default::default()
    });
    script.says(FOUNDER_CHECKPOINT, &founder_checkpoint());
}

/// Story 21.31: a founder-checkpoint answer of one signer's length (8,025 B), each byte its offset's low byte so every changed byte shows.
fn founder_checkpoint() -> tari_rpc::GetAgcFounderCheckpointResponse {
    tari_rpc::GetAgcFounderCheckpointResponse { checkpoint: (0..8_025u32).map(|i| i as u8).collect(), retired: false }
}

const LIED_IN: [&str; 8] =
    [PUBLIC_NOTES, ENCRYPTED_OUTPUTS, CIPHERTEXTS, HEADER_RANGE, PAYMENT_STATUS, SUBMIT_PAYMENT, CITY_COUNTERS, FOUNDER_CHECKPOINT];

#[tokio::test]
async fn story_21_14_with_no_lie_every_answer_is_relayed_byte_for_byte() {
    let (node, script) = scripted().await;
    answers_everything(&script, 3);
    // A method this tool knows nothing of: a stream of two messages that are not protobuf of anything it declares, and a refusal.
    script.says.lock().unwrap().insert("/tari.rpc.BaseNode/GetViewTags", Say::Messages(vec![vec![0xFF; 9], vec![0xFE; 3]]));
    script.says.lock().unwrap().insert("/tari.rpc.BaseNode/GetAgcTerm", Say::Refuse(Code::OutOfRange, "no such term"));
    let at = rewriter(&[], &[node]).await[0];
    let request = notes_request();
    for path in LIED_IN.into_iter().chain(["/tari.rpc.BaseNode/GetViewTags", "/tari.rpc.BaseNode/GetAgcTerm", "/no.Such/Method"]) {
        let direct = ask(node, path, &request).await;
        let relayed = ask(at, path, &request).await;
        assert_eq!(relayed, direct, "{path}");
        let asked = script.asked.lock().unwrap();
        let last = &asked[asked.len() - 2..];
        assert_eq!(last[0], last[1], "{path}: the node is asked the same bytes through the rewriter");
    }
}

#[tokio::test]
async fn story_21_14_an_armed_rewriter_leaves_the_methods_no_lie_touches_alone() {
    let (node, script) = scripted().await;
    answers_everything(&script, 3);
    let at = rewriter(&[Lie::RefuseAndRelay], &[node]).await[0];
    for path in LIED_IN.into_iter().filter(|p| *p != SUBMIT_PAYMENT) {
        assert_eq!(ask(at, path, &notes_request()).await, ask(node, path, &notes_request()).await, "{path}");
    }
}

#[test]
fn story_21_14_the_test_ranges_are_taken_and_a_public_address_is_refused() {
    for ok in ["127.0.0.1:1", "127.9.9.9:1", "[::1]:1", "10.1.2.3:1", "172.16.0.1:1", "192.168.1.1:1", "192.0.2.1:1", "198.51.100.7:1",
        "203.0.113.9:1", "http://127.0.0.1:1/", "[::ffff:127.0.0.1]:1"]
    {
        check_address(ok).unwrap_or_else(|e| panic!("{ok}: {e}"));
    }
    for public in ["8.8.8.8:18142", "1.1.1.1:1", "0.0.0.0:1", "172.32.0.1:1", "169.254.1.1:1", "100.64.0.1:1", "[2001:db8::1]:1", "[fd00::1]:1",
        "[::]:1", "[::ffff:8.8.8.8]:1", "http://8.8.8.8:1"]
    {
        let e = check_address(public).expect_err(public);
        assert!(e.contains("outside the test address ranges"), "{public}: {e}");
    }
}

#[test]
fn story_21_14_a_name_that_resolves_to_a_public_address_is_refused() {
    let to = |addresses: &'static [&'static str]| {
        move |_: &str| Ok(addresses.iter().map(|a| a.parse().unwrap()).collect::<Vec<SocketAddr>>())
    };
    let e = check_address_with("node.example:1", to(&["93.184.216.34:1"])).unwrap_err();
    assert!(e.contains("node.example") && e.contains("93.184.216.34") && e.contains("refused"), "{e}");
    // One public address among test ones is enough.
    check_address_with("node.example:1", to(&["127.0.0.1:1", "93.184.216.34:1"])).unwrap_err();
    // The control: a name that resolves inside the ranges is taken, as the address it resolved to.
    assert_eq!(check_address_with("node.example:1", to(&["10.0.0.5:1"])).unwrap(), "10.0.0.5:1".parse().unwrap());
    check_address_with("node.example:1", to(&[])).unwrap_err();
    // IPv4 is taken though the name resolved to IPv6 first.
    assert_eq!(check_address_with("node.example:1", to(&["[::1]:1", "127.0.0.1:1"])).unwrap(), "127.0.0.1:1".parse().unwrap());
}

#[test]
fn story_21_14_a_tls_node_is_refused_with_its_reason() {
    for tls in ["https://127.0.0.1:1", "HTTPS://localhost:1", "grpcs://127.0.0.1:1"] {
        let e = check_address(tls).unwrap_err();
        assert!(e.contains("PLAINTEXT intermediary") && e.contains("no TLS"), "{tls}: {e}");
    }
    check_address("user@127.0.0.1:1").unwrap_err();
}

#[tokio::test]
async fn story_21_14_one_refused_target_means_no_listener_is_opened() {
    let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    let specs = [format!("{free}=127.0.0.1:1"), "127.0.0.1:0=8.8.8.8:1".to_string()];
    let e = bind(&specs).await.unwrap_err();
    assert!(e.contains("outside the test address ranges"), "{e}");
    TcpStream::connect(free).await.expect_err("the first route's listener was not opened");
    // A listener on a public or unspecified address is refused too, and there are at most two routes.
    bind(&["0.0.0.0:0=127.0.0.1:1".to_string()]).await.unwrap_err();
    bind(&[]).await.unwrap_err();
    // A route into the rewriter's own listener.
    let own = bind(&["127.0.0.1:9=127.0.0.1:9".to_string()]).await.unwrap_err();
    assert!(own.contains("own listening addresses"), "{own}");
    // The same address written as IPv4-mapped, and one route pointing into the other's listener.
    for looped in [vec!["127.0.0.1:9=[::ffff:127.0.0.1]:9"], vec!["127.0.0.1:9=127.0.0.1:1", "127.0.0.1:8=127.0.0.1:9"]] {
        let e = routes(&looped.iter().map(|s| s.to_string()).collect::<Vec<_>>()).unwrap_err();
        assert!(e.contains("own listening addresses"), "{e}");
    }
    // `serve` checks for itself, for a caller that did not come through `bind`.
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let served = tokio::time::timeout(std::time::Duration::from_secs(5), Arc::new(Rewriter::default()).serve(listener, "8.8.8.8:1".parse().unwrap()));
    served.await.expect("`serve` returned").unwrap_err();
    bind(&vec!["127.0.0.1:0=127.0.0.1:1".to_string(); 3]).await.unwrap_err();
    assert_eq!(bind(&specs[..1]).await.unwrap().len(), 1);
}

#[test]
fn story_21_14_the_lies_are_named_as_21_13_names_them() {
    assert_eq!(parse_rewrite(Some("freeze-tip, omit-output")).unwrap(), BTreeSet::from([Lie::FreezeTip, Lie::OmitOutput]));
    assert!(parse_rewrite(None).unwrap().is_empty());
    let e = parse_rewrite(Some("freze-tip")).unwrap_err();
    assert!(e.contains(REWRITE_ENV) && !e.contains(LIE_ENV), "{e}");
    for lie in Lie::ALL {
        assert!(LIED_IN.iter().any(|p| lies_of(p).contains(&lie)), "{} touches no method", lie.name());
    }
}

/// The node's own answer, through an honest rewriter and through one that tells `lie`.
async fn both<M: Message + Default + PartialEq + std::fmt::Debug>(lie: Lie, node: SocketAddr, path: &str, request: &impl Message) -> (M, M) {
    let honest = rewriter(&[], &[node]).await[0];
    let lying = rewriter(&[lie], &[node]).await[0];
    let truth = ask(node, path, request).await;
    assert_eq!(ask(honest, path, request).await, truth, "the control: nothing armed, nothing changed");
    (truth.message(), ask(lying, path, request).await.message())
}

#[tokio::test]
async fn story_21_14_omit_output_drops_one_note_and_one_encrypted_output() {
    let (node, script) = scripted().await;
    answers_everything(&script, 3);
    let (mut truth, bent): (tari_rpc::AgcPublicNotesResponse, _) =
        both(Lie::OmitOutput, node, PUBLIC_NOTES, &notes_request()).await;
    truth.blocks[0].notes.remove(0);
    assert_eq!(bent, truth);
    let (mut truth, bent): (tari_rpc::AgcEncryptedOutputsResponse, _) =
        both(Lie::OmitOutput, node, ENCRYPTED_OUTPUTS, &notes_request()).await;
    truth.blocks[0].outputs.remove(0);
    assert_eq!(bent, truth);
}

#[tokio::test]
async fn story_21_14_change_note_key_changes_one_pk_and_nothing_else() {
    let (node, script) = scripted().await;
    answers_everything(&script, 3);
    let (mut truth, bent): (tari_rpc::AgcPublicNotesResponse, _) =
        both(Lie::ChangeNoteKey, node, PUBLIC_NOTES, &notes_request()).await;
    truth.blocks[0].notes[0].pk[31] ^= 1;
    assert_eq!(bent, truth);
}

#[tokio::test]
async fn story_21_14_wrong_epoch_moves_one_blocks_epoch() {
    let (node, script) = scripted().await;
    answers_everything(&script, 3);
    let (mut truth, bent): (tari_rpc::AgcPublicNotesResponse, _) =
        both(Lie::WrongEpoch, node, PUBLIC_NOTES, &notes_request()).await;
    truth.blocks[0].epoch += 1;
    assert_eq!(bent, truth);
}

/// Story 21.31: each checkpoint lie bends the founder-checkpoint answer on the wire exactly as the lying node's function does, and touches nothing else:
/// another block (bytes 8..40), a bad Ed25519 half (one byte at 41 + 64), an over-long field (one byte over 31,977), the field dropped.
#[tokio::test]
async fn story_21_31_the_checkpoint_lies_bend_the_founder_checkpoint_answer_on_the_wire() {
    use crate::grpc::agc_founder_checkpoint::lies;
    let (node, script) = scripted().await;
    answers_everything(&script, 3);
    let request = tari_rpc::GetAgcFounderCheckpointRequest {};
    type Bend = fn(tari_rpc::GetAgcFounderCheckpointResponse) -> tari_rpc::GetAgcFounderCheckpointResponse;
    let cases: [(Lie, Bend); 4] = [
        (Lie::CheckpointOtherBlock, lies::other_block),
        (Lie::CheckpointBadSignature, lies::bad_signature),
        (Lie::CheckpointOverLong, lies::over_long),
        (Lie::DropCheckpoint, lies::drop_checkpoint),
    ];
    for (lie, f) in cases {
        let (truth, bent): (tari_rpc::GetAgcFounderCheckpointResponse, _) = both(lie, node, FOUNDER_CHECKPOINT, &request).await;
        assert_eq!(truth, founder_checkpoint(), "{}: the control", lie.name());
        assert_eq!(bent, f(truth.clone()), "{}", lie.name());
        assert_ne!(bent, truth, "{}: the lie changed the answer", lie.name());
    }
    let changed = |bent: &[u8]| (0..bent.len().min(8_025)).filter(|i| bent[*i] != *i as u8).collect::<Vec<_>>();
    assert_eq!(changed(&lies::other_block(founder_checkpoint()).checkpoint), (8..40).collect::<Vec<_>>());
    assert_eq!(changed(&lies::bad_signature(founder_checkpoint()).checkpoint), vec![41 + 64]);
    assert_eq!(lies::over_long(founder_checkpoint()).checkpoint.len(), tari_core::consensus::checkpoints::MAX_CHECKPOINT_WIRE_BYTES + 1);
    assert!(lies::drop_checkpoint(founder_checkpoint()).checkpoint.is_empty());
}

#[tokio::test]
async fn story_21_14_two_lies_armed_together_both_change_one_answer() {
    let (node, script) = scripted().await;
    answers_everything(&script, 3);
    let lying = rewriter(&[Lie::OmitOutput, Lie::WrongEpoch], &[node]).await[0];
    let mut expected = public_notes(3);
    expected.blocks[0].notes.remove(0);
    expected.blocks[0].epoch += 1;
    let bent: tari_rpc::AgcPublicNotesResponse = ask(lying, PUBLIC_NOTES, &notes_request()).await.message();
    assert_eq!(bent, expected);
}

#[tokio::test]
async fn story_21_14_other_block_hashes_renames_the_blocks_and_the_tip_on_every_read_that_names_them() {
    let (node, script) = scripted().await;
    answers_everything(&script, 3);
    let lie = Lie::OtherBlockHashes;
    let (truth, bent): (tari_rpc::AgcPublicNotesResponse, tari_rpc::AgcPublicNotesResponse) =
        both(lie, node, PUBLIC_NOTES, &notes_request()).await;
    assert_eq!(bent, agc_public_notes::lies::other_block_hashes(truth.clone()));
    assert!(bent.tip_hash != truth.tip_hash && bent.blocks.iter().zip(&truth.blocks).all(|(b, t)| b.hash != t.hash));
    let (truth, bent): (tari_rpc::AgcEncryptedOutputsResponse, tari_rpc::AgcEncryptedOutputsResponse) =
        both(lie, node, ENCRYPTED_OUTPUTS, &notes_request()).await;
    assert!(bent.tip_hash != truth.tip_hash && bent.blocks.iter().zip(&truth.blocks).all(|(b, t)| b.hash != t.hash));
    let request = tari_rpc::AgcCiphertextsRequest { height: 2, positions: vec![0] };
    let (truth, bent): (tari_rpc::AgcCiphertextsResponse, tari_rpc::AgcCiphertextsResponse) =
        both(lie, node, CIPHERTEXTS, &request).await;
    assert_ne!(bent.hash, truth.hash);
    let (truth, bent): (tari_rpc::AgcHeaderRangeResponse, tari_rpc::AgcHeaderRangeResponse) =
        both(lie, node, HEADER_RANGE, &notes_request()).await;
    assert!(bent.tip_hash != truth.tip_hash && bent.headers == truth.headers);
    let request = tari_rpc::AgcCityCountersRequest { page: 0 };
    let (truth, bent): (tari_rpc::AgcCityCountersResponse, tari_rpc::AgcCityCountersResponse) =
        both(lie, node, CITY_COUNTERS, &request).await;
    assert_ne!(bent.tip_hash, truth.tip_hash);
}

#[tokio::test]
async fn story_21_14_refuse_and_relay_gives_the_node_the_payment_and_tells_the_wallet_it_was_refused() {
    let (node, script) = scripted().await;
    answers_everything(&script, 3);
    let honest = rewriter(&[], &[node]).await[0];
    let lying = rewriter(&[Lie::RefuseAndRelay], &[node]).await[0];
    let request = tari_rpc::SubmitAgcPaymentRequest { payment: vec![0x11; tari_core::validation::payment::PAIR_WIRE_LEN] };
    assert_eq!(ask(honest, SUBMIT_PAYMENT, &request).await.grpc().0, Code::Ok, "the control");
    let before = script.asked(SUBMIT_PAYMENT);
    let told = ask(lying, SUBMIT_PAYMENT, &request).await.grpc();
    assert_eq!(told, (Code::InvalidArgument, agc_payments::lies::FALSE_REFUSAL.to_string()));
    assert_eq!(script.asked(SUBMIT_PAYMENT), before + 1, "the node was given the payment");
    assert_eq!(script.asked.lock().unwrap().last().unwrap().1, framed(&request));
    // A true refusal is passed on as it is.
    script.says.lock().unwrap().insert(SUBMIT_PAYMENT, Say::Refuse(Code::ResourceExhausted, "busy"));
    assert_eq!(ask(lying, SUBMIT_PAYMENT, &request).await, ask(node, SUBMIT_PAYMENT, &request).await);
}

#[tokio::test]
async fn story_21_14_fabricate_evidence_names_a_block_the_payment_is_not_in() {
    let (node, script) = scripted().await;
    let unknown = tari_rpc::AgcPaymentStatusResponse { tip_height: 5, safe_depth: 1_440, ..Default::default() };
    script.says(PAYMENT_STATUS, &unknown);
    let range = tari_rpc::AgcRangeResponse {
        tip_height: 5,
        blocks: vec![tari_rpc::AgcRangeBlock { height: 1, hash: vec![1; 32], block: agc_blocks::sample_kept_bytes() }],
        ..Default::default()
    };
    *script.otherwise.lock().unwrap() = Some(Say::Messages(vec![range.encode_to_vec()]));
    let (truth, bent): (tari_rpc::AgcPaymentStatusResponse, tari_rpc::AgcPaymentStatusResponse) =
        both(Lie::FabricateEvidence, node, PAYMENT_STATUS, &status_request(true)).await;
    assert_eq!(truth, unknown);
    assert_eq!(bent.state, tari_rpc::AgcPaymentState::AgcPaymentIncluded as i32);
    assert_eq!((bent.included_height, bent.spent_by), (1, tari_rpc::AgcSpentBy::This as i32));
    assert_eq!((bent.tip_height, bent.safe_depth), (5, 1_440));
    assert!(bent.block_hash.len() == 32 && !bent.header.is_empty() && !bent.payment_ids.is_empty(), "{bent:?}");
    // Evidence goes out only when it is asked for, and a status that carries no payment cannot be forged for.
    let lying = rewriter(&[Lie::FabricateEvidence], &[node]).await[0];
    let bare: tari_rpc::AgcPaymentStatusResponse = ask(lying, PAYMENT_STATUS, &status_request(false)).await.message();
    assert!(bare.included_height == 1 && bare.header.is_empty() && bare.block_hash.is_empty(), "{bare:?}");
    let no_payment = tari_rpc::AgcPaymentStatusRequest { payment: vec![], ..status_request(true) };
    assert_eq!(ask(lying, PAYMENT_STATUS, &no_payment).await, ask(node, PAYMENT_STATUS, &no_payment).await);
}

#[tokio::test]
async fn story_21_14_freeze_tip_holds_two_nodes_behind_one_rewriter_at_one_old_tip() {
    let ((first, one), (second, two)) = (scripted().await, scripted().await);
    answers_everything(&one, 3);
    answers_everything(&two, 3);
    let lying = rewriter(&[Lie::FreezeTip], &[first, second]).await;
    let honest = rewriter(&[], &[first, second]).await;
    // The first read freezes the tip at 3.
    let at_first: tari_rpc::AgcPublicNotesResponse = ask(lying[0], PUBLIC_NOTES, &notes_request()).await.message();
    assert_eq!(at_first, public_notes(3));
    answers_everything(&one, 4);
    answers_everything(&two, 4);
    for (at, plain) in lying.iter().zip(&honest) {
        let control: tari_rpc::AgcPublicNotesResponse = ask(*plain, PUBLIC_NOTES, &notes_request()).await.message();
        assert_eq!(control, public_notes(4), "the control: the node is at 4");
        let notes: tari_rpc::AgcPublicNotesResponse = ask(*at, PUBLIC_NOTES, &notes_request()).await.message();
        assert_eq!(notes, public_notes(3));
        let outputs: tari_rpc::AgcEncryptedOutputsResponse = ask(*at, ENCRYPTED_OUTPUTS, &notes_request()).await.message();
        assert_eq!(outputs, encrypted_outputs(3));
        let headers: tari_rpc::AgcHeaderRangeResponse = ask(*at, HEADER_RANGE, &notes_request()).await.message();
        assert_eq!((headers.tip_height, headers.headers.len()), (3, 2 + 1));
        let status: tari_rpc::AgcPaymentStatusResponse = ask(*at, PAYMENT_STATUS, &status_request(false)).await.message();
        assert_eq!(status.state, tari_rpc::AgcPaymentState::AgcPaymentPending as i32);
        assert_eq!((status.tip_height, status.included_height, status.pending_is), (3, 0, tari_rpc::AgcPendingIs::This as i32));
        let counters: tari_rpc::AgcCityCountersResponse =
            ask(*at, CITY_COUNTERS, &tari_rpc::AgcCityCountersRequest { page: 0 }).await.message();
        assert_eq!((counters.tip_height, counters.tip_hash), (3, vec![3; 32]));
        let above = tari_rpc::AgcCiphertextsRequest { height: 4, positions: vec![0] };
        assert_eq!(ask(*at, CIPHERTEXTS, &above).await.grpc().0, Code::NotFound);
        // Over the position cap the refusal is the node's to give, above the frozen tip too.
        let over = tari_rpc::AgcCiphertextsRequest { height: 4, positions: vec![0; MAX_CIPHERTEXT_POSITIONS as usize + 1] };
        assert_eq!(ask(*at, CIPHERTEXTS, &over).await.grpc().0, Code::Ok, "passed to the scripted node, which takes it");
        // At the frozen tip itself the node's answer still comes.
        let at_the_tip = tari_rpc::AgcCiphertextsRequest { height: 3, positions: vec![0] };
        assert_eq!(ask(*at, CIPHERTEXTS, &at_the_tip).await.grpc().0, Code::Ok);
    }
}

#[tokio::test]
async fn story_21_14_a_node_that_cannot_be_read_is_unavailable_never_an_unfrozen_answer() {
    // `freeze-tip` armed and no tip to freeze: the node's current answer is not served in its place.
    let (node, script) = scripted().await;
    answers_everything(&script, 3);
    script.says.lock().unwrap().insert(PUBLIC_NOTES, Say::Refuse(Code::Internal, "no tip"));
    let at = rewriter(&[Lie::FreezeTip], &[node]).await[0];
    let (code, message) = ask(at, CITY_COUNTERS, &tari_rpc::AgcCityCountersRequest { page: 0 }).await.grpc();
    assert_eq!(code, Code::Unavailable, "{message}");
    assert!(message.contains("could not read the tip to freeze"), "{message}");
    // A node that is not there, on a relayed method and on an armed one.
    let gone = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    for lies in [&[][..], &[Lie::OmitOutput][..]] {
        let at = rewriter(lies, &[gone]).await[0];
        let (code, message) = ask(at, PUBLIC_NOTES, &notes_request()).await.grpc();
        assert_eq!(code, Code::Unavailable, "{message}");
    }
}
