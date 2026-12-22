// Copyright 2026. The AggoraCoin Project
//
// Story 20.20 (D-834, AGC-09, AGC-24; DW-1136): **the peer-reachable DHT decoders, exported for the fuzz crate alone.** This module exists only under the cargo feature
// `fuzzing`, which is OFF by default, in no default set and in every release profile (`fuzz/tests/story_20_20.rs` checks it). Each function calls what the inbound
// pipeline calls on the same bytes (the same budget, the same canonical check, the same conversions) and hands back what the fuzz check must compare; none of them
// changes what the node accepts or refuses. `[CANDIDATE]`; nothing clears I-9.
use std::convert::TryFrom;

use prost::Message;
use tari_comms::decode_budget::decode_with_max_items;

use crate::{
    envelope::DhtMessageHeader,
    inbound::decode_envelope_body,
    proto::{
        dht::{DiscoveryMessage, DiscoveryResponseMessage, JoinMessage},
        envelope::DhtEnvelope,
        is_canonical,
        DHT_MESSAGE_MAX_DECODE_ITEMS,
    },
    rpc::UnvalidatedPeerInfo,
};

/// What `DeserializeLayer` made of one inbound message body.
pub struct DecodedEnvelope {
    /// The bytes are exactly the canonical encoding of the decoded envelope (a non-canonical one is dropped by the layer).
    pub canonical: bool,
    /// The header converted to a `DhtMessageHeader` (the layer's next step).
    pub header_ok: bool,
    /// The envelope encoded again.
    pub reencoded: Vec<u8>,
}

/// `DeserializeLayer`: decode the envelope, test the canonical form, convert the header. `None` when prost refuses the bytes.
pub fn envelope(raw: &[u8]) -> Option<DecodedEnvelope> {
    let env = DhtEnvelope::decode(raw).ok()?;
    let canonical = is_canonical(raw, &env);
    let header_ok = DhtMessageHeader::try_from(env.header.clone()).is_ok();
    Some(DecodedEnvelope { canonical, header_ok, reencoded: env.encode_to_vec() })
}

/// `DecryptionLayer`: the envelope body (at most 16 parts, the decode budget first). The body encoded again, or `None` when refused.
pub fn envelope_body(bytes: &[u8]) -> Option<Vec<u8>> {
    decode_envelope_body(bytes).ok().map(|b| b.encode_to_vec())
}

/// What a Join, Discovery or DiscoveryResponse body made of the bytes: the body encoded again, and whether the conversion to a peer record (the handler's next step) held.
pub struct DecodedBody {
    pub reencoded: Vec<u8>,
    pub converted: bool,
}

/// `handle_join`: the part decoded under [`DHT_MESSAGE_MAX_DECODE_ITEMS`], then converted. `None` when refused by the budget or by prost.
pub fn join(bytes: &[u8]) -> Option<DecodedBody> {
    let m: JoinMessage = decode_with_max_items(bytes, DHT_MESSAGE_MAX_DECODE_ITEMS).ok()?;
    let reencoded = m.encode_to_vec();
    Some(DecodedBody { reencoded, converted: UnvalidatedPeerInfo::try_from(m).is_ok() })
}

/// `handle_discover`: as [`join`] (a node answers a Discovery only when `answer_discovery` is on; the decoder is the same).
pub fn discovery(bytes: &[u8]) -> Option<DecodedBody> {
    let m: DiscoveryMessage = decode_with_max_items(bytes, DHT_MESSAGE_MAX_DECODE_ITEMS).ok()?;
    let reencoded = m.encode_to_vec();
    Some(DecodedBody { reencoded, converted: UnvalidatedPeerInfo::try_from(m).is_ok() })
}

/// `handle_discover_response`: as [`join`].
pub fn discovery_response(bytes: &[u8]) -> Option<DecodedBody> {
    let m: DiscoveryResponseMessage = decode_with_max_items(bytes, DHT_MESSAGE_MAX_DECODE_ITEMS).ok()?;
    let reencoded = m.encode_to_vec();
    Some(DecodedBody { reencoded, converted: UnvalidatedPeerInfo::try_from(m).is_ok() })
}
