// Copyright 2026. The AggoraCoin Project
//
// Story 21.14 (D-835): **the rewriter on the wire**, a TEST TOOL: the plaintext-network intermediary between `agc-wallet` and one or two LocalNet
// nodes. The example `agc_rewriter` is its command line.
//
// It relays HTTP/2 and knows no gRPC method it does not lie in: such a call passes through frame by frame, with its trailers. For the seven methods
// Story 21.13 lies in and Story 21.31's founder-checkpoint read, and only when an armed lie touches the method, the answer is decoded, bent by **Story 21.13's own functions** (`lies` in each
// `grpc/agc_*.rs`) and encoded again; an answer no lie changed goes on as the node's own bytes. With no lie armed nothing is decoded.
//
// One rewriter is one party: its routes share the armed lies and one frozen tip, so two nodes behind it tell one story.
//
// Where 21.13 reads the node's own chain model, this reads the node over the wire: `GetAgcPublicNotes(0, 0)` for the tip to freeze, and the block
// range route for the real header `fabricate-evidence` forges from (a node must allow that method, or the lie says it could not apply).
//
// ⛔ It exists only under the Cargo feature `localnet-lying-node`. It forwards only to, and listens only on, the test address ranges
// ([`in_test_ranges`]). It speaks plaintext only: it terminates no TLS.
use std::{
    collections::BTreeSet,
    convert::Infallible,
    net::{IpAddr, SocketAddr, ToSocketAddrs},
    sync::{Arc, Mutex},
};

use bytes::Bytes;
use http_body_util::{combinators::BoxBody, BodyExt, Full, Limited, StreamBody};
use hyper::{
    body::{Frame, Incoming},
    header::{HeaderValue, CONTENT_LENGTH},
    service::service_fn,
    HeaderMap,
    Request,
    Response,
    Uri,
};
use hyper_util::rt::{TokioExecutor, TokioIo};
use minotari_app_grpc::tari_rpc::{self, base_node_client::BaseNodeClient};
use prost::Message;
use tari_common::{configuration::Network, MAX_GRPC_MESSAGE_SIZE};
use tari_core::chain_storage::chain_model_driver::MAX_CIPHERTEXT_POSITIONS;
use tokio::net::{TcpListener, TcpStream};
use tonic::{transport::Channel, Status};

use crate::{
    grpc::{agc_blocks, agc_encrypted_outputs, agc_founder_checkpoint, agc_header_range, agc_payments, agc_public_notes},
    lying_node::{claimed_height, parse_lies, FrozenTip, Lie, LIE_ENV},
};

/// `AGC_REWRITE=<name>[,<name>...]`: which lies are armed, by Story 21.13's names. Unset or empty: none.
pub const REWRITE_ENV: &str = "AGC_REWRITE";

/// The most routes (listener and node) one rewriter has.
pub const MAX_ROUTES: usize = 2;

type BoxError = Box<dyn std::error::Error + Send + Sync>;
type Body = BoxBody<Bytes, BoxError>;

const PUBLIC_NOTES: &str = "/tari.rpc.BaseNode/GetAgcPublicNotes";
const ENCRYPTED_OUTPUTS: &str = "/tari.rpc.BaseNode/GetAgcEncryptedOutputs";
const CIPHERTEXTS: &str = "/tari.rpc.BaseNode/GetAgcCiphertexts";
const HEADER_RANGE: &str = "/tari.rpc.BaseNode/GetAgcHeaderRange";
const PAYMENT_STATUS: &str = "/tari.rpc.BaseNode/GetAgcPaymentStatus";
const SUBMIT_PAYMENT: &str = "/tari.rpc.BaseNode/SubmitAgcPayment";
const CITY_COUNTERS: &str = "/tari.rpc.BaseNode/GetAgcCityCounters";
const FOUNDER_CHECKPOINT: &str = "/tari.rpc.BaseNode/GetAgcFounderCheckpoint";

/// The armed lies that bend an answer of `path`, as `lying_node.rs` applies them.
fn lies_of(path: &str) -> &'static [Lie] {
    use Lie::{
        ChangeNoteKey,
        CheckpointBadSignature,
        CheckpointOtherBlock,
        CheckpointOverLong,
        DropCheckpoint,
        FabricateEvidence,
        FreezeTip,
        OmitOutput,
        OtherBlockHashes,
        RefuseAndRelay,
        WrongEpoch,
    };
    match path {
        PUBLIC_NOTES => &[FreezeTip, OmitOutput, ChangeNoteKey, WrongEpoch, OtherBlockHashes],
        ENCRYPTED_OUTPUTS => &[FreezeTip, OmitOutput, OtherBlockHashes],
        CIPHERTEXTS | HEADER_RANGE | CITY_COUNTERS => &[FreezeTip, OtherBlockHashes],
        PAYMENT_STATUS => &[FreezeTip, FabricateEvidence],
        SUBMIT_PAYMENT => &[RefuseAndRelay],
        FOUNDER_CHECKPOINT => &[CheckpointOtherBlock, CheckpointBadSignature, CheckpointOverLong, DropCheckpoint],
        _ => &[],
    }
}

/// The names in `value` as lies; Story 21.13's parser, so the names are the same and a typo is refused.
pub fn parse_rewrite(value: Option<&str>) -> Result<BTreeSet<Lie>, String> {
    parse_lies(value).map_err(|e| e.replace(LIE_ENV, REWRITE_ENV))
}

/// The test address ranges: loopback (127.0.0.0/8, ::1), RFC 1918 and the RFC 5737 documentation ranges. An IPv4-mapped address is judged as IPv4.
pub fn in_test_ranges(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(v4) => v4.is_loopback() || v4.is_private() || v4.is_documentation(),
        IpAddr::V6(v6) => v6.is_loopback(),
    }
}

/// The address `spec` (`HOST:PORT`, or `http://HOST:PORT`) names, **if every address the name resolves to is in the test ranges**. The address returned
/// is the one to connect to or bind: the name is not resolved again. No socket is opened here.
pub fn check_address_with(
    spec: &str,
    resolve: impl Fn(&str) -> std::io::Result<Vec<SocketAddr>>,
) -> Result<SocketAddr, String> {
    let rest = match spec.split_once("://") {
        Some((scheme, rest)) if scheme.eq_ignore_ascii_case("http") => rest,
        Some((scheme, _)) => {
            return Err(format!(
                "{spec}: the scheme {scheme} is refused. This rewriter is the PLAINTEXT intermediary: it terminates no TLS and forwards to no TLS \
                 node; give HOST:PORT or http://HOST:PORT"
            ))
        },
        None => spec,
    };
    let host_port = rest.strip_suffix('/').unwrap_or(rest);
    if host_port.contains(['/', '@']) {
        return Err(format!("{spec} is not HOST:PORT"));
    }
    let resolved = resolve(host_port).map_err(|e| format!("{spec} does not resolve: {e}"))?;
    if let Some(outside) = resolved.iter().find(|a| !in_test_ranges(a.ip())) {
        return Err(format!(
            "{spec} resolves to {}, which is outside the test address ranges (loopback, RFC 1918, RFC 5737): refused",
            outside.ip()
        ));
    }
    // IPv4 first, as the wallet takes `localhost`: a node that listens on 127.0.0.1 alone is not reached at `::1`.
    resolved.iter().find(|a| a.is_ipv4()).or_else(|| resolved.first()).copied().ok_or_else(|| format!("{spec} resolves to no address"))
}

/// [`check_address_with`] with the system's resolver.
pub fn check_address(spec: &str) -> Result<SocketAddr, String> {
    check_address_with(spec, |host_port| Ok(host_port.to_socket_addrs()?.collect()))
}

/// One listener the wallet is pointed at, and the node behind it. Both are checked.
#[derive(Clone, Copy, Debug)]
pub struct Route {
    pub listen: SocketAddr,
    pub node: SocketAddr,
}

/// The routes of `LISTEN=NODE` specs, one or two, **every address checked before any socket is opened**.
pub fn routes(specs: &[String]) -> Result<Vec<Route>, String> {
    if specs.is_empty() || specs.len() > MAX_ROUTES {
        return Err(format!("give one or {MAX_ROUTES} routes (LISTEN=NODE), not {}", specs.len()));
    }
    let routes = specs
        .iter()
        .map(|spec| {
            let (listen, node) = spec.split_once('=').ok_or_else(|| format!("{spec} is not LISTEN=NODE"))?;
            Ok(Route { listen: check_address(listen)?, node: check_address(node)? })
        })
        .collect::<Result<Vec<_>, String>>()?;
    // A route into the rewriter itself would open connections without end.
    // Compared in canonical form: `[::ffff:127.0.0.1]` is 127.0.0.1.
    let same = |a: SocketAddr, b: SocketAddr| a.port() == b.port() && a.ip().to_canonical() == b.ip().to_canonical();
    if let Some(r) = routes.iter().find(|r| routes.iter().any(|l| same(l.listen, r.node))) {
        return Err(format!("the node {} is one of the rewriter's own listening addresses", r.node));
    }
    Ok(routes)
}

/// Checks the routes, then binds every listener. Nothing is bound if any address of any route is refused.
pub async fn bind(specs: &[String]) -> Result<Vec<(TcpListener, SocketAddr)>, String> {
    let mut bound = Vec::new();
    for route in routes(specs)? {
        let listener = TcpListener::bind(route.listen).await.map_err(|e| format!("cannot listen on {}: {e}", route.listen))?;
        bound.push((listener, route.node));
    }
    Ok(bound)
}

/// One rewriter: its armed lies and the tip it froze.
#[derive(Default)]
pub struct Rewriter {
    armed: BTreeSet<Lie>,
    frozen: Mutex<Option<FrozenTip>>,
}

/// What one answer is, once the node has given it.
struct Answer {
    head: hyper::http::response::Parts,
    body: Bytes,
    trailers: Option<HeaderMap>,
}

impl Answer {
    /// A gRPC answer with a message: no error in the headers, `grpc-status` 0 in the trailers.
    fn is_ok(&self) -> bool {
        let zero = HeaderValue::from_static("0");
        self.head.status.is_success() &&
            !self.head.headers.contains_key("grpc-status") &&
            self.trailers.as_ref().is_some_and(|t| t.get("grpc-status") == Some(&zero))
    }

    /// The answer to send on. The body states no length of its own, so no `content-length` the node did not send is added.
    fn into_response(self) -> Response<Body> {
        let data = (!self.body.is_empty()).then(|| Frame::data(self.body));
        let frames = data.into_iter().chain(self.trailers.map(Frame::trailers)).map(Ok::<_, Infallible>);
        let body = StreamBody::new(futures::stream::iter(frames)).map_err(|never| match never {});
        Response::from_parts(self.head, body.boxed())
    }
}

/// The one message of a unary gRPC body, uncompressed.
fn message_of(body: &[u8]) -> Option<&[u8]> {
    let (prefix, message) = (body.get(..5)?, body.get(5..)?);
    let length = u32::from_be_bytes(prefix[1..].try_into().ok()?);
    (prefix[0] == 0 && u32::try_from(message.len()).ok() == Some(length)).then_some(message)
}

fn framed(message: &impl Message) -> Bytes {
    let encoded = message.encode_to_vec();
    let mut out = Vec::with_capacity(encoded.len() + 5);
    out.push(0);
    out.extend_from_slice(&u32::try_from(encoded.len()).unwrap_or(u32::MAX).to_be_bytes());
    out.extend_from_slice(&encoded);
    out.into()
}

fn decoded<M: Message + Default>(body: &[u8]) -> Option<M> {
    M::decode(message_of(body)?).ok()
}

/// The request a lie must read; says so where it cannot, so an armed lie is never silently not told.
fn asked_as<M: Message + Default>(body: &[u8]) -> Option<M> {
    let request = decoded(body);
    if request.is_none() {
        say("an armed lie was not applied: the request does not decode");
    }
    request
}

/// [`asked_as`], for the node's answer.
fn answered_as<M: Message + Default>(body: &[u8]) -> Option<M> {
    let answer = decoded(body);
    if answer.is_none() {
        say("an armed lie was not applied: the answer does not decode");
    }
    answer
}

/// `r` bent by `f` if the lie is armed; as `lying_node.rs`, says so where the lie found nothing to change.
fn told<M: Clone + PartialEq>(armed: bool, lie: Lie, r: M, f: impl FnOnce(M) -> M) -> M {
    if !armed {
        return r;
    }
    let bent = f(r.clone());
    if bent == r {
        say(&format!("the armed lie {} could not apply to this answer: there is nothing in it to change", lie.name()));
    }
    bent
}

fn error_response(status: Status) -> Response<Body> {
    status.into_http()
}

fn say(text: &str) {
    eprintln!("agc_rewriter: {text}");
}

/// `request`, addressed to `node`.
fn to_node<B>(request: Request<B>, node: SocketAddr) -> Result<Request<B>, Status> {
    let (mut head, body) = request.into_parts();
    let path = head.uri.path_and_query().map_or("/", |p| p.as_str()).to_string();
    head.uri = Uri::builder()
        .scheme("http")
        .authority(node.to_string())
        .path_and_query(path)
        .build()
        .map_err(|e| Status::internal(format!("agc_rewriter: the request cannot be addressed to {node}: {e}")))?;
    Ok(Request::from_parts(head, body))
}

/// Sends `request` to the node over a new plaintext HTTP/2 connection.
async fn forward(node: SocketAddr, request: Request<Body>) -> Result<Response<Incoming>, Status> {
    let unreachable = |e: &dyn std::fmt::Display| {
        Status::unavailable(format!("agc_rewriter: the node {node} gave no plaintext HTTP/2 answer (a TLS node is not supported): {e}"))
    };
    let stream = TcpStream::connect(node).await.map_err(|e| unreachable(&e))?;
    let (mut sender, connection) = hyper::client::conn::http2::handshake(TokioExecutor::new(), TokioIo::new(stream))
        .await
        .map_err(|e| unreachable(&e))?;
    tokio::spawn(connection);
    sender.send_request(to_node(request, node)?).await.map_err(|e| unreachable(&e))
}

/// A client of the node's own methods, for what a lie must read that the answer being bent does not carry.
async fn client(node: SocketAddr) -> Result<BaseNodeClient<Channel>, String> {
    BaseNodeClient::connect(format!("http://{node}"))
        .await
        .map(|c| c.max_decoding_message_size(MAX_GRPC_MESSAGE_SIZE))
        .map_err(|e| e.to_string())
}

impl Rewriter {
    pub fn new(lies: impl IntoIterator<Item = Lie>) -> Self {
        Self { armed: lies.into_iter().collect(), frozen: Mutex::new(None) }
    }

    pub fn armed(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.armed.iter().map(|l| l.name())
    }

    fn tells(&self, lie: Lie) -> bool {
        self.armed.contains(&lie)
    }

    /// Serves one listener in front of `node`, until the task is dropped.
    pub async fn serve(self: Arc<Self>, listener: TcpListener, node: SocketAddr) -> std::io::Result<()> {
        // Checked again here, so a caller that skipped `routes` still cannot point it, or listen, outside the ranges.
        for address in [listener.local_addr()?, node] {
            if !in_test_ranges(address.ip()) {
                return Err(std::io::Error::other(format!("{address} is outside the test address ranges")));
            }
        }
        loop {
            // One failed accept must not end the rewriter, and with it the other route.
            let stream = match listener.accept().await {
                Ok((stream, _)) => stream,
                Err(e) => {
                    say(&format!("a connection was not accepted: {e}"));
                    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                    continue;
                },
            };
            let rewriter = self.clone();
            tokio::spawn(async move {
                let service = service_fn(move |request| {
                    let rewriter = rewriter.clone();
                    async move { Ok::<_, Infallible>(rewriter.answer(node, request).await.unwrap_or_else(error_response)) }
                });
                // No `date` of its own: an answer the node sent without one goes on without one.
                if let Err(e) = hyper::server::conn::http2::Builder::new(TokioExecutor::new())
                    .auto_date_header(false)
                    .serve_connection(TokioIo::new(stream), service)
                    .await
                {
                    say(&format!("a connection ended: {e}"));
                }
            });
        }
    }

    async fn answer(&self, node: SocketAddr, request: Request<Incoming>) -> Result<Response<Body>, Status> {
        let path = request.uri().path().to_string();
        if !lies_of(&path).iter().any(|l| self.tells(*l)) {
            // Relayed as it is: both bodies and the trailers, unread.
            let request = request.map(|b| b.map_err(BoxError::from).boxed());
            return Ok(forward(node, request).await?.map(|b| b.map_err(BoxError::from).boxed()));
        }
        let (mut head, body) = request.into_parts();
        // One message and its 5-byte prefix.
        let asked = Limited::new(body, MAX_GRPC_MESSAGE_SIZE + 5)
            .collect()
            .await
            .map_err(|e| Status::resource_exhausted(format!("agc_rewriter: the request could not be read: {e}")))?
            .to_bytes();
        // An answer to be read must not come compressed.
        head.headers.remove("grpc-accept-encoding");
        // 21.13's order: the tip to freeze is taken before the node answers.
        let frozen = if lies_of(&path).contains(&Lie::FreezeTip) && self.tells(Lie::FreezeTip) { Some(self.frozen(node).await?) } else { None };
        if let (CIPHERTEXTS, Some(f)) = (path.as_str(), frozen) {
            if let Some(q) = asked_as::<tari_rpc::AgcCiphertextsRequest>(&asked) {
                if q.positions.len() as u64 <= MAX_CIPHERTEXT_POSITIONS && q.height > f.height {
                    say(&format!("bent {path}: block {} is above the frozen tip {}", q.height, f.height));
                    return Err(agc_encrypted_outputs::lies::no_block_above_the_frozen_tip(q.height, f));
                }
            }
        }
        let request = Request::from_parts(head, Full::new(asked.clone()).map_err(|never| match never {}).boxed());
        let (head, body) = forward(node, request).await?.into_parts();
        // The same bound as the request.
        let collected = Limited::new(body, MAX_GRPC_MESSAGE_SIZE + 5)
            .collect()
            .await
            .map_err(|e| Status::unavailable(format!("agc_rewriter: the node's answer broke off: {e}")))?;
        let trailers = collected.trailers().cloned();
        let mut answer = Answer { head, body: collected.to_bytes(), trailers };
        if !answer.is_ok() {
            say(&format!("{path}: the node answered with an error, passed on as it is"));
            return Ok(answer.into_response());
        }
        if path == SUBMIT_PAYMENT {
            let Some(accepted) = decoded::<tari_rpc::SubmitAgcPaymentResponse>(&answer.body) else {
                say(&format!("{path}: the answer does not decode, passed on as it is"));
                return Ok(answer.into_response());
            };
            say(&format!("bent {path}: the node took the payment and the wallet is told it was refused"));
            agc_payments::lies::refuse_and_relay(Ok(accepted))?;
            return Ok(answer.into_response());
        }
        match self.bend(node, &path, &asked, &answer.body, frozen).await? {
            Some(bent) => {
                say(&format!("bent {path}"));
                answer.body = bent;
                answer.head.headers.remove(CONTENT_LENGTH);
            },
            None => say(&format!("{path}: no armed lie changed this answer")),
        }
        Ok(answer.into_response())
    }

    /// The tip every route of this rewriter keeps answering with, read from the node at the first call.
    async fn frozen(&self, node: SocketAddr) -> Result<FrozenTip, Status> {
        if let Some(f) = *self.frozen.lock().unwrap_or_else(|e| e.into_inner()) {
            return Ok(f);
        }
        let unread = |e: String| Status::unavailable(format!("the armed lie freeze-tip could not read the tip to freeze: {e}"));
        let now = client(node)
            .await
            .map_err(unread)?
            .get_agc_public_notes(tari_rpc::AgcPublicNotesRequest { start_height: 0, end_height: 0 })
            .await
            .map_err(|e| unread(e.to_string()))?
            .into_inner();
        let tip = FrozenTip {
            height: now.tip_height,
            hash: now.tip_hash.try_into().map_err(|_| unread("the tip hash is not 32 bytes".into()))?,
            note_root: now.tip_note_root.try_into().map_err(|_| unread("the note root is not 32 bytes".into()))?,
        };
        say(&format!("the tip is frozen at block {}", tip.height));
        Ok(*self.frozen.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert(tip))
    }

    /// `body` bent by the armed lies, in `lying_node.rs`'s order; `None` where nothing changed (or nothing could be read).
    async fn bend(
        &self,
        node: SocketAddr,
        path: &str,
        asked: &[u8],
        body: &[u8],
        frozen: Option<FrozenTip>,
    ) -> Result<Option<Bytes>, Status> {
        /// Decodes the answer, applies `f`, and encodes it if it changed.
        fn with<M: Message + Default + Clone + PartialEq>(body: &[u8], f: impl FnOnce(M) -> M) -> Option<Bytes> {
            let honest = answered_as::<M>(body)?;
            let bent = f(honest.clone());
            (bent != honest).then(|| framed(&bent))
        }
        let apply = |lie: Lie| self.tells(lie);
        Ok(match path {
            PUBLIC_NOTES => with(body, |mut r: tari_rpc::AgcPublicNotesResponse| {
                use agc_public_notes::lies;
                if let Some(f) = frozen {
                    r = lies::freeze_tip(r, f);
                }
                r = told(apply(Lie::OmitOutput), Lie::OmitOutput, r, lies::omit_output);
                r = told(apply(Lie::ChangeNoteKey), Lie::ChangeNoteKey, r, lies::change_note_key);
                r = told(apply(Lie::WrongEpoch), Lie::WrongEpoch, r, lies::wrong_epoch);
                r = told(apply(Lie::OtherBlockHashes), Lie::OtherBlockHashes, r, lies::other_block_hashes);
                r
            }),
            ENCRYPTED_OUTPUTS => {
                let Some(q) = asked_as::<tari_rpc::AgcEncryptedOutputsRequest>(asked) else { return Ok(None) };
                with(body, |mut r: tari_rpc::AgcEncryptedOutputsResponse| {
                    use agc_encrypted_outputs::lies;
                    if let Some(f) = frozen {
                        r = lies::freeze_tip(r, q.start_height, f);
                    }
                    r = told(apply(Lie::OmitOutput), Lie::OmitOutput, r, lies::omit_output);
                    r = told(apply(Lie::OtherBlockHashes), Lie::OtherBlockHashes, r, lies::other_block_hashes);
                    r
                })
            },
            CIPHERTEXTS => with(body, |mut r: tari_rpc::AgcCiphertextsResponse| {
                r = told(apply(Lie::OtherBlockHashes), Lie::OtherBlockHashes, r, agc_encrypted_outputs::lies::other_ciphertext_hash);
                r
            }),
            HEADER_RANGE => {
                let Some(q) = asked_as::<tari_rpc::AgcHeaderRangeRequest>(asked) else { return Ok(None) };
                with(body, |mut r: tari_rpc::AgcHeaderRangeResponse| {
                    if let Some(f) = frozen {
                        r = agc_header_range::lies::freeze_tip(r, q.start_height, f);
                    }
                    r = told(apply(Lie::OtherBlockHashes), Lie::OtherBlockHashes, r, agc_header_range::lies::other_tip_hash);
                    r
                })
            },
            FOUNDER_CHECKPOINT => with(body, |mut r: tari_rpc::GetAgcFounderCheckpointResponse| {
                use agc_founder_checkpoint::lies;
                r = told(apply(Lie::CheckpointOtherBlock), Lie::CheckpointOtherBlock, r, lies::other_block);
                r = told(apply(Lie::CheckpointBadSignature), Lie::CheckpointBadSignature, r, lies::bad_signature);
                r = told(apply(Lie::CheckpointOverLong), Lie::CheckpointOverLong, r, lies::over_long);
                r = told(apply(Lie::DropCheckpoint), Lie::DropCheckpoint, r, lies::drop_checkpoint);
                r
            }),
            CITY_COUNTERS => with(body, |mut r: tari_rpc::AgcCityCountersResponse| {
                if let Some(f) = frozen {
                    r = agc_payments::lies::freeze_counters(r, f);
                }
                r = told(apply(Lie::OtherBlockHashes), Lie::OtherBlockHashes, r, agc_payments::lies::other_counter_tip);
                r
            }),
            PAYMENT_STATUS => {
                let Some(q) = asked_as::<tari_rpc::AgcPaymentStatusRequest>(asked) else { return Ok(None) };
                let Some(honest) = answered_as::<tari_rpc::AgcPaymentStatusResponse>(body) else { return Ok(None) };
                let mut r = honest.clone();
                if let Some(f) = frozen {
                    r = agc_payments::lies::freeze_status(r, f);
                }
                if self.tells(Lie::FabricateEvidence) {
                    r = fabricated(node, r, q).await;
                }
                (r != honest).then(|| framed(&r))
            },
            _ => None,
        })
    }
}

/// `fabricate-evidence` as `lying_node.rs` applies it, with the header read from the node's block range route.
async fn fabricated(
    node: SocketAddr,
    r: tari_rpc::AgcPaymentStatusResponse,
    q: tari_rpc::AgcPaymentStatusRequest,
) -> tari_rpc::AgcPaymentStatusResponse {
    let could_not = |why: String| say(&format!("the armed lie fabricate-evidence could not apply to this answer: {why}"));
    if q.payment.is_empty() {
        could_not("the request carries no payment".into());
        return r;
    }
    let mut node_client = match client(node).await {
        Ok(c) => c,
        Err(e) => {
            could_not(e);
            return r;
        },
    };
    // As deep as a wallet needs, where the node holds a block there; else the tip.
    for height in [claimed_height(r.tip_height, r.safe_depth), r.tip_height] {
        if height == 0 {
            continue;
        }
        let range = tari_rpc::AgcRangeRequest { start_height: height, end_height: height + 1 };
        let blocks = match node_client.get_agc_block_range(range).await {
            Ok(answer) => answer.into_inner().blocks,
            Err(e) => {
                // Not yet a failure of the lie: the tip is still to be tried.
                say(&format!("fabricate-evidence: the node served no block at {height}: {e}"));
                continue;
            },
        };
        let forged = blocks
            .first()
            .and_then(|b| agc_blocks::header_of_kept_bytes(&b.block))
            .and_then(|header| agc_blocks::fabricated_evidence(Network::LocalNet, &header, &q.payment));
        if let Some(evidence) = forged {
            return agc_payments::lies::fabricate_evidence(r, height, evidence, q.with_evidence);
        }
    }
    could_not(format!("no header at the claimed height or the tip {}, or {} bytes is no payment length", r.tip_height, q.payment.len()));
    r
}

#[cfg(test)]
mod tests;
