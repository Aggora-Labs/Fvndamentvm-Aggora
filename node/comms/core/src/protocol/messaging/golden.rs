// Copyright 2020, The Tari Project
//
// Redistribution and use in source and binary forms, with or without modification, are permitted provided that the
// following conditions are met:
//
// 1. Redistributions of source code must retain the above copyright notice, this list of conditions and the following
// disclaimer.
//
// 2. Redistributions in binary form must reproduce the above copyright notice, this list of conditions and the
// following disclaimer in the documentation and/or other materials provided with the distribution.
//
// 3. Neither the name of the copyright holder nor the names of its contributors may be used to endorse or promote
// products derived from this software without specific prior written permission.
//
// THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES,
// INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
// DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
// SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR
// SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY,
// WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE
// USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.


//! Story 12.5d, byte-identical encoding fixtures (D-214 condition): taken from the UNMODIFIED tree before any port of
//! PRs 8125, 8119, 8124, 8140 or 8107. Every port of the slice must keep these green: the slice is zero bytes on the
//! wire. A failure here means the port moved a byte or an id, and the port is refused.

use futures::SinkExt;
use prost::Message;
use tokio::io::{AsyncReadExt, duplex};

use super::protocol::{MAX_FRAME_LENGTH, MessagingProtocol};
use crate::{
    connection_manager::wire_mode::LIVENESS_WIRE_MODE,
    proto::{
        envelope::EnvelopeBody,
        identity::{IdentitySignature, PeerIdentityMsg},
    },
};

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn fixed_identity() -> PeerIdentityMsg {
    PeerIdentityMsg {
        addresses: vec![vec![0x04, 0x7f, 0x00, 0x00, 0x01, 0x06, 0x1f, 0x90], b"/dns4/example.org/tcp/18189".to_vec()],
        features: 3,
        supported_protocols: vec![b"t/msg/0.1".to_vec(), b"t/rpc/0.1".to_vec()],
        user_agent: "agc/test".to_string(),
        identity_signature: Some(IdentitySignature {
            version: 0,
            signature: vec![0x11; 32],
            public_nonce: vec![0x22; 32],
            updated_at: 1_700_000_000,
        }),
    }
}

#[test]
fn peer_identity_message_encoding_is_byte_identical() {
    let bytes = fixed_identity().encode_to_vec();
    assert_eq!(hex(&bytes), GOLDEN_IDENTITY, "PeerIdentityMsg encoding moved");
    assert_eq!(PeerIdentityMsg::decode(bytes.as_slice()).unwrap(), fixed_identity());
}

#[test]
fn envelope_body_encoding_is_byte_identical() {
    let body = EnvelopeBody {
        parts: vec![vec![1, 2, 3], vec![], vec![0xff; 4]],
    };
    assert_eq!(hex(&body.encode_to_vec()), GOLDEN_ENVELOPE_BODY, "EnvelopeBody encoding moved");
}

#[tokio::test]
async fn messaging_frame_is_a_four_byte_big_endian_length_then_the_payload() {
    let (a, mut b) = duplex(1024);
    let mut framed = MessagingProtocol::framed(a);
    framed.send(bytes::Bytes::from_static(b"agc-golden-frame")).await.unwrap();
    drop(framed);
    let mut raw = Vec::new();
    b.read_to_end(&mut raw).await.unwrap();
    assert_eq!(hex(&raw), GOLDEN_MESSAGING_FRAME, "messaging frame bytes moved");
}

#[test]
fn protocol_constants_are_pinned() {
    assert_eq!(MAX_FRAME_LENGTH, 8 * 1024 * 1024);
    assert_eq!(LIVENESS_WIRE_MODE, 0xa7);
}

const GOLDEN_IDENTITY: &str = "0a08047f000001061f900a1b2f646e73342f6578616d706c652e6f72672f7463702f313831383910031a09742f6d73672f302e311a09742f7270632f302e3122086167632f746573742a4a122011111111111111111111111111111111111111111111111111111111111111111a2022222222222222222222222222222222222222222222222222222222222222222080e2cfaa06";
const GOLDEN_ENVELOPE_BODY: &str = "0a030102030a000a04ffffffff";
const GOLDEN_MESSAGING_FRAME: &str = "000000106167632d676f6c64656e2d6672616d65";
