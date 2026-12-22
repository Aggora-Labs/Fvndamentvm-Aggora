//! A gRPC node over a loopback port that answers every method with bytes the test chose, and the messages it speaks (field numbers from `base_node.proto`).
//! Shared by `tests/cli_send.rs` (where it was first written, Story 3.7) and `tests/route.rs` (Story 21.10).
#![allow(dead_code)]
use prost::Message;
use std::convert::Infallible;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use tonic::codegen::{http, Service};
use wallet::hash::{tag, Field, Hasher};

// ---- a stub node that answers every method with bytes the test chose ------------------------------------------------------------------

/// A message that is its own bytes: the request as it arrived, the answer as the test encoded it.
#[derive(Clone, Debug, Default)]
pub struct Raw(Vec<u8>);

impl Message for Raw {
    fn encode_raw(&self, buf: &mut impl prost::bytes::BufMut) {
        buf.put_slice(&self.0);
    }
    fn merge_field(&mut self, _: u32, _: prost::encoding::WireType, _: &mut impl prost::bytes::Buf, _: prost::encoding::DecodeContext) -> Result<(), prost::DecodeError> {
        unreachable!("`merge` is overridden")
    }
    fn merge(&mut self, mut buf: impl prost::bytes::Buf) -> Result<(), prost::DecodeError> {
        self.0 = buf.copy_to_bytes(buf.remaining()).to_vec();
        Ok(())
    }
    fn encoded_len(&self) -> usize {
        self.0.len()
    }
    fn clear(&mut self) {
        self.0.clear();
    }
}

pub type Handler = Arc<dyn Fn(&str, &[u8]) -> Result<Vec<u8>, tonic::Status> + Send + Sync>;

#[derive(Clone)]
pub struct Stub(Handler);

impl tonic::server::NamedService for Stub {
    const NAME: &'static str = "tari.rpc.BaseNode";
}

pub struct Unary(Handler, String);

impl tonic::server::UnaryService<Raw> for Unary {
    type Response = Raw;
    type Future = std::future::Ready<Result<tonic::Response<Raw>, tonic::Status>>;
    fn call(&mut self, request: tonic::Request<Raw>) -> Self::Future {
        let name = self.1.rsplit('/').next().unwrap_or_default().to_string();
        std::future::ready((self.0)(&name, &request.into_inner().0).map(|b| tonic::Response::new(Raw(b))))
    }
}

impl Service<http::Request<tonic::body::Body>> for Stub {
    type Response = http::Response<tonic::body::Body>;
    type Error = Infallible;
    type Future = Pin<Box<dyn Future<Output = Result<Self::Response, Infallible>> + Send>>;
    fn poll_ready(&mut self, _: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        Poll::Ready(Ok(()))
    }
    fn call(&mut self, req: http::Request<tonic::body::Body>) -> Self::Future {
        let svc = Unary(self.0.clone(), req.uri().path().to_string());
        Box::pin(async move {
            let mut grpc = tonic::server::Grpc::new(tonic::codec::ProstCodec::<Raw, Raw>::default());
            Ok(grpc.unary(svc, req).await)
        })
    }
}

/// Serves `handler` on a loopback port; returns `127.0.0.1:PORT`.
pub fn serve(handler: Handler) -> String {
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let addr: std::net::SocketAddr = ([127, 0, 0, 1], port).into();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        rt.block_on(async move {
            tonic::transport::Server::builder().add_service(Stub(handler)).serve(addr).await.unwrap();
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

// ---- the messages the stub answers with (field numbers from base_node.proto) ----------------------------------------------------------

#[derive(Clone, PartialEq, prost::Message)]
pub struct PubReq {
    #[prost(uint64, tag = "1")]
    pub start: u64,
    #[prost(uint64, tag = "2")]
    pub end: u64,
}
#[derive(Clone, PartialEq, prost::Message)]
pub struct PubResp {
    #[prost(uint64, tag = "1")]
    pub tip_height: u64,
    #[prost(bytes = "vec", tag = "2")]
    pub tip_hash: Vec<u8>,
    #[prost(uint64, tag = "3")]
    pub max_range: u64,
    #[prost(message, repeated, tag = "4")]
    pub blocks: Vec<PubBlock>,
    #[prost(bytes = "vec", tag = "5")]
    pub tip_note_root: Vec<u8>,
}
#[derive(Clone, PartialEq, prost::Message)]
pub struct PubBlock {
    #[prost(uint64, tag = "1")]
    pub height: u64,
    #[prost(bytes = "vec", tag = "2")]
    pub hash: Vec<u8>,
    #[prost(bytes = "vec", tag = "3")]
    pub prev_hash: Vec<u8>,
    #[prost(uint32, tag = "4")]
    pub epoch: u32,
    #[prost(uint64, tag = "5")]
    pub first_index: u64,
    #[prost(uint32, tag = "6")]
    pub output_count: u32,
    #[prost(message, repeated, tag = "7")]
    pub notes: Vec<PubNote>,
}
#[derive(Clone, PartialEq, prost::Message)]
pub struct PubNote {
    #[prost(uint64, tag = "1")]
    pub leaf_index: u64,
    #[prost(bytes = "vec", tag = "2")]
    pub pk: Vec<u8>,
    #[prost(uint64, tag = "3")]
    pub amount: u64,
    #[prost(bytes = "vec", tag = "4")]
    pub r: Vec<u8>,
    #[prost(uint32, tag = "5")]
    pub stamp: u32,
    #[prost(bytes = "vec", tag = "6")]
    pub commitment: Vec<u8>,
    #[prost(bytes = "vec", tag = "7")]
    pub tag_field: Vec<u8>,
}
#[derive(Clone, PartialEq, prost::Message)]
pub struct EncResp {
    #[prost(uint64, tag = "1")]
    pub tip_height: u64,
    #[prost(bytes = "vec", tag = "2")]
    pub tip_hash: Vec<u8>,
    #[prost(uint64, tag = "3")]
    pub max_range: u64,
    #[prost(uint64, tag = "4")]
    pub max_outputs: u64,
    #[prost(message, repeated, tag = "5")]
    pub blocks: Vec<EncBlock>,
    #[prost(uint64, tag = "6")]
    pub next_height: u64,
}
#[derive(Clone, PartialEq, prost::Message)]
pub struct EncBlock {
    #[prost(uint64, tag = "1")]
    pub height: u64,
    #[prost(bytes = "vec", tag = "2")]
    pub hash: Vec<u8>,
    #[prost(uint64, tag = "3")]
    pub first_index: u64,
    #[prost(uint32, tag = "4")]
    pub output_count: u32,
    #[prost(message, repeated, tag = "5")]
    pub outputs: Vec<EncOut>,
    #[prost(bytes = "vec", repeated, tag = "6")]
    pub nullifiers: Vec<Vec<u8>>,
}
#[derive(Clone, PartialEq, prost::Message)]
pub struct EncOut {
    #[prost(uint32, tag = "1")]
    pub offset: u32,
    // Story 24.7a (D-904): field 2 (the epk) is reserved. The 4-byte view tag is field 3 (a big-endian `u32`), and a first payment's 800 B handshake trailer is
    // field 4, on its slot 0 output only (empty everywhere else).
    #[prost(uint32, tag = "3")]
    pub tag: u32,
    #[prost(bytes = "vec", tag = "4")]
    pub trailer: Vec<u8>,
}
#[derive(Clone, PartialEq, prost::Message)]
pub struct CtReq {
    #[prost(uint64, tag = "1")]
    pub height: u64,
    #[prost(uint32, repeated, tag = "2")]
    pub positions: Vec<u32>,
}
#[derive(Clone, PartialEq, prost::Message)]
pub struct CtResp {
    #[prost(uint64, tag = "1")]
    pub height: u64,
    #[prost(bytes = "vec", tag = "2")]
    pub hash: Vec<u8>,
    #[prost(uint64, tag = "3")]
    pub max_positions: u64,
    #[prost(message, repeated, tag = "4")]
    pub outputs: Vec<CtOut>,
}
#[derive(Clone, PartialEq, prost::Message)]
pub struct CtOut {
    #[prost(uint32, tag = "1")]
    pub offset: u32,
    #[prost(bytes = "vec", tag = "2")]
    pub commitment: Vec<u8>,
    #[prost(bytes = "vec", tag = "3")]
    pub ciphertext: Vec<u8>,
}
#[derive(Clone, PartialEq, prost::Message)]
pub struct SubmitReq {
    #[prost(bytes = "vec", tag = "1")]
    pub payment: Vec<u8>,
}
#[derive(Clone, PartialEq, prost::Message)]
pub struct StatusResp {
    #[prost(int32, tag = "1")]
    pub state: i32,
    #[prost(uint64, tag = "2")]
    pub included_height: u64,
    #[prost(uint64, tag = "3")]
    pub tip_height: u64,
    #[prost(uint64, tag = "4")]
    pub safe_depth: u64,
    #[prost(int32, tag = "5")]
    pub spent_by: i32,
    #[prost(int32, tag = "14")]
    pub pending_is: i32,
}

/// The README 3.3 fold, by hand (the oracle; not the wallet's tree).
pub fn hand_root(h: &mut Hasher, leaves: &[Field]) -> Field {
    let mut empty = vec![[0u8; 32]];
    for l in 0..wallet::send::TREE_DEPTH {
        let z = empty[l];
        empty.push(h.sponge(&[tag("AGC/v1/node"), z, z]).unwrap());
    }
    let mut level = leaves.to_vec();
    for z in empty.iter().take(wallet::send::TREE_DEPTH) {
        let mut up = Vec::new();
        for pair in 0..level.len().div_ceil(2) {
            let right = level.get(2 * pair + 1).copied().unwrap_or(*z);
            up.push(h.sponge(&[tag("AGC/v1/node"), level[2 * pair], right]).unwrap());
        }
        level = up;
    }
    level[0]
}
