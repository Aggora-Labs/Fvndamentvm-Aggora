//  Copyright 2021, The Tari Project
//
//  Redistribution and use in source and binary forms, with or without modification, are permitted provided that the
//  following conditions are met:
//
//  1. Redistributions of source code must retain the above copyright notice, this list of conditions and the following
//  disclaimer.
//
//  2. Redistributions in binary form must reproduce the above copyright notice, this list of conditions and the
//  following disclaimer in the documentation and/or other materials provided with the distribution.
//
//  3. Neither the name of the copyright holder nor the names of its contributors may be used to endorse or promote
//  products derived from this software without specific prior written permission.
//
//  THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES,
//  INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
//  DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
//  SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR
//  SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY,
//  WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE
//  USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.

//! Story 12.5c: golden wire bytes for the RPC messages this slice's ports touch. The fixtures were produced by the
//! UNMODIFIED tree, before any port. A port that moves one byte or one constant fails here.

use bytes::Bytes;
use prost::Message;

use crate::{
    message::MessageExt,
    proto::rpc::{RpcRequest, RpcResponse, RpcSession, RpcSessionReply, rpc_session_reply::SessionResult},
    protocol::rpc::handshake::SUPPORTED_RPC_VERSIONS,
};

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn check<M: Message + Default + PartialEq + std::fmt::Debug>(msg: &M, golden: &str) {
    let bytes = msg.to_encoded_bytes();
    assert_eq!(hex(&bytes), golden, "the encoding of {msg:?} moved");
    // And it round-trips through the decoder.
    let back = M::decode(Bytes::from(bytes)).unwrap();
    assert_eq!(&back, msg);
}

#[test]
fn rpc_session_golden_bytes() {
    check(&RpcSession { supported_versions: vec![0] }, "0a0100");
    check(&RpcSession { supported_versions: vec![0, 1, 300] }, "0a040001ac02");
}

#[test]
fn rpc_session_reply_golden_bytes() {
    check(
        &RpcSessionReply {
            session_result: Some(SessionResult::AcceptedVersion(0)),
            reject_reason: 0,
        },
        "0800",
    );
    check(
        &RpcSessionReply {
            session_result: Some(SessionResult::Rejected(true)),
            reject_reason: 2,
        },
        "10011802",
    );
}

#[test]
fn rpc_request_golden_bytes() {
    check(
        &RpcRequest {
            request_id: 7,
            method: 3,
            flags: 0,
            deadline: 120,
            payload: vec![0xde, 0xad, 0xbe, 0xef],
        },
        "0807100320785204deadbeef",
    );
}

#[test]
fn rpc_response_golden_bytes() {
    check(
        &RpcResponse {
            request_id: 7,
            status: 0,
            flags: 2,
            payload: vec![1, 2, 3],
        },
        "080718025203010203",
    );
}

#[test]
fn rpc_handshake_constants_are_pinned() {
    assert_eq!(SUPPORTED_RPC_VERSIONS, &[0u32]);
}
