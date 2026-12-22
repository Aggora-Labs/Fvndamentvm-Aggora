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

//! Story 12.5c: golden wire bytes for the DHT envelope and the pinned DHT RPC protocol id. The fixtures were produced by
//! the UNMODIFIED tree, before any port. A port that moves one byte or one id fails here.

use prost::Message;
use tari_comms::protocol::rpc::NamedProtocolService;

use crate::{
    proto::envelope::{DhtEnvelope, DhtHeader, DhtMessageType, dht_header::Destination},
    rpc::DhtClient,
};

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn fixed_envelope() -> DhtEnvelope {
    DhtEnvelope {
        header: Some(DhtHeader {
            major: 1,
            destination: Some(Destination::Unknown(true)),
            message_signature: vec![9; 4],
            ephemeral_public_key: vec![7; 3],
            message_type: DhtMessageType::Join as i32,
            flags: 2,
            message_tag: 99,
            expires: 1_700_000_000,
        }),
        body: vec![0xca, 0xfe],
    }
}

#[test]
fn dht_envelope_golden_bytes() {
    let env = fixed_envelope();
    let bytes = env.encode_to_vec();
    assert_eq!(hex(&bytes), "0a1b080118013204090909093a030707074001500258636080e2cfaa061202cafe", "the DhtEnvelope encoding moved");
    assert_eq!(DhtEnvelope::decode(bytes.as_slice()).unwrap(), env);
}

#[test]
fn dht_rpc_protocol_id_is_pinned() {
    assert_eq!(DhtClient::PROTOCOL_NAME, b"t/dht/1");
}

// Story 12.5e: golden bytes for the messages PRs 8139, 8146 and 8151 touch, taken from the tree BEFORE any of the
// three was ported. The dedup hash is node-local and not a wire byte, but its input (signature bytes and body) is
// pinned here so a change to it is a deliberate, recorded one (PR 8151).

use crate::{
    dedup::create_message_hash,
    message_signature::ProtoMessageSignature,
    proto::{
        common::IdentitySignature,
        dht::{DiscoveryMessage, DiscoveryResponseMessage, JoinMessage},
    },
};

fn fixed_identity_signature() -> IdentitySignature {
    IdentitySignature {
        version: 0,
        signature: vec![5; 3],
        public_nonce: vec![6; 3],
        updated_at: 1_700_000_000,
    }
}

#[test]
fn dht_message_signature_golden_bytes() {
    let sig = ProtoMessageSignature {
        signer_public_key: vec![1; 4],
        public_nonce: vec![2; 3],
        signature: vec![3; 2],
    };
    assert_eq!(hex(&sig.encode_to_vec()), "0a040101010112030202021a020303", "the message signature encoding moved");
}

#[test]
fn join_discovery_and_response_golden_bytes() {
    let join = JoinMessage {
        public_key: vec![1; 4],
        addresses: vec![vec![2; 2], vec![3; 1]],
        peer_features: 1,
        nonce: 7,
        identity_signature: Some(fixed_identity_signature()),
    };
    assert_eq!(hex(&join.encode_to_vec()), "0a040101010112020202120103180120072a1012030505051a030606062080e2cfaa06", "the JoinMessage encoding moved");
    let disc = DiscoveryMessage {
        public_key: join.public_key.clone(),
        addresses: join.addresses.clone(),
        peer_features: 1,
        nonce: 7,
        identity_signature: Some(fixed_identity_signature()),
    };
    assert_eq!(hex(&disc.encode_to_vec()), "0a040101010112020202120103180120072a1012030505051a030606062080e2cfaa06", "the DiscoveryMessage encoding moved");
    let resp = DiscoveryResponseMessage {
        public_key: join.public_key.clone(),
        addresses: join.addresses.clone(),
        peer_features: 1,
        nonce: 7,
        identity_signature: Some(fixed_identity_signature()),
    };
    assert_eq!(hex(&resp.encode_to_vec()), "0a040101010112020202120103180120072a1012030505051a030606062080e2cfaa06", "the DiscoveryResponseMessage encoding moved");
}

#[test]
fn dedup_hash_input_golden() {
    assert_eq!(hex(&create_message_hash(&[9; 4], &[0xca, 0xfe])), "110c04fb0c2162489a077674577af191d94ea2002995d4766c3e5e658792aab5", "the dedup key moved");
}
