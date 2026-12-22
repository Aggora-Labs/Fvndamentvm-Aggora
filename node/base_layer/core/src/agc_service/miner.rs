// Copyright 2026. The AggoraCoin Project
//
// Story 2.6c: **the miner's coinbase key comes from configuration.** A miner chooses exactly two things about its coinbase,
// `pk` (a canonical field element, the note's owner key `H(TAG_PK, sk)`) and the 32-byte `tag_field` (D-41 item 6); the node
// derives the amount (`reward + fees - P`), `r = height` and the stamp itself. So the configuration carries those two and
// nothing else, as hex, and refuses a wrong shape at load, before a template is ever built from it.
use crate::{
    blocks::agc_block::{AgcBlockError, CoinbaseOutput},
    validation::payment::TAG_FIELD_LEN,
};

/// Why a miner's configured coinbase key is refused. Every variant is a distinct, named reason.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MinerConfigError {
    #[error("the miner {field} is not valid hex: {reason}")]
    NotHex { field: &'static str, reason: String },
    #[error("the miner {field} must be {expected} bytes ({} hex digits), got {found} bytes", expected * 2)]
    WrongLength { field: &'static str, expected: usize, found: usize },
    #[error("the miner pk is not a canonical field element (it is >= the BN254 scalar modulus)")]
    NonCanonicalPk,
    /// Any other refusal of the coinbase output as such (its own variant: it used to be reported as a `NotHex` of a field
    /// called "coinbase", which it is not).
    #[error("the configured miner coinbase output was refused: {reason}")]
    CoinbaseRefused { reason: String },
    #[error("no miner pk is configured: a node that builds block templates needs one")]
    Missing,
}

/// The miner's coinbase `(pk, tag_field)` as configured (`[base_node] agc_miner_pk`, `agc_miner_tag_field`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AgcMinerConfig {
    coinbase: CoinbaseOutput,
}

/// A coinbase `pk` is one field element: 32 bytes.
const PK_LEN: usize = 32;

fn decode(field: &'static str, hex_str: &str, expected: usize) -> Result<Vec<u8>, MinerConfigError> {
    let trimmed = hex_str.trim();
    // At most one `0x` prefix: `0x0x..` is not hex and is refused as such.
    let bytes = hex::decode(trimmed.strip_prefix("0x").unwrap_or(trimmed))
        .map_err(|e| MinerConfigError::NotHex { field, reason: e.to_string() })?;
    if bytes.len() != expected {
        return Err(MinerConfigError::WrongLength { field, expected, found: bytes.len() });
    }
    Ok(bytes)
}

impl AgcMinerConfig {
    /// Reads the two configured values. `tag_field` may be left out (an all-zero tag field: a miner is found by `pk` in the
    /// block, not by view tag), but a `pk` may not (`Missing`).
    pub fn from_hex(pk: Option<&str>, tag_field: Option<&str>) -> Result<Self, MinerConfigError> {
        let pk = pk.ok_or(MinerConfigError::Missing)?;
        let pk = decode("pk", pk, PK_LEN)?;
        let tag_field = match tag_field {
            Some(t) => decode("tag_field", t, TAG_FIELD_LEN)?,
            None => vec![0u8; TAG_FIELD_LEN],
        };
        let coinbase = CoinbaseOutput::from_slices(&pk, &tag_field).map_err(|e| match e {
            AgcBlockError::CoinbaseNonCanonicalPk => MinerConfigError::NonCanonicalPk,
            AgcBlockError::CoinbaseFieldLength { field, expected, found } => {
                MinerConfigError::WrongLength { field, expected, found }
            },
            other => MinerConfigError::CoinbaseRefused { reason: other.to_string() },
        })?;
        Ok(AgcMinerConfig { coinbase })
    }

    /// The coinbase output every template this node builds carries.
    pub fn coinbase(&self) -> CoinbaseOutput {
        self.coinbase
    }
}
