// Copyright 2026. The AggoraCoin Project
//
// Story 20.20 (D-834, AGC-24; DW-1136): the liveness message (`PingPongMessage`), the one domain message anyone subscribes to, decoded as the service decodes it
// (`PING_PONG_MAX_DECODE_ITEMS` first), exported for the fuzz crate alone. This module exists only under the cargo feature `fuzzing`, which is OFF by default and in no default
// set (`fuzz/tests/story_20_20.rs` checks it). `[CANDIDATE]`; nothing clears I-9.
use prost::Message;
use tari_comms::decode_budget::decode_with_max_items;

use crate::{proto::liveness::PingPongMessage, services::liveness::PING_PONG_MAX_DECODE_ITEMS};

/// What the liveness service made of the bytes.
pub struct DecodedPingPong {
    /// Entries in the metadata map (the budget bounds them).
    pub metadata_len: usize,
    /// Decoding the message's own encoding gives the same value back.
    pub stable: bool,
}

/// The service's decode: `None` when the budget or prost refuses the bytes.
pub fn ping_pong(bytes: &[u8]) -> Option<DecodedPingPong> {
    let m = decode_with_max_items::<PingPongMessage>(bytes, PING_PONG_MAX_DECODE_ITEMS).ok()?;
    let once = m.encode_to_vec();
    let stable = decode_with_max_items::<PingPongMessage>(&once, PING_PONG_MAX_DECODE_ITEMS).ok().as_ref() == Some(&m);
    Some(DecodedPingPong { metadata_len: m.metadata.len(), stable })
}
