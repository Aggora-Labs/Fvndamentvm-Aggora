// Copyright 2026. The AggoraCoin Project
//
// Story 2.6a (D-41): conversions between AGC's block types (`blocks::agc_block`, `validation::payment`) and their p2p
// messages (`src/proto/{block,transaction}.proto`). Nothing live calls them: the Mimblewimble messages are untouched
// and still what the node sends.
//
// **A message is not a canonical encoding**, and this is where the two meet. A proto3 message cannot say "exactly 32
// bytes", "a canonical field element" or "exactly one coinbase", so every conversion *into* the node's types goes
// through the same checks a binary decode does: `AgcBlock::from_message` checks the counts and the ceiling first, then
// each payment is rebuilt, encoded with `to_wire_bytes` and decoded again with `from_wire_bytes`, so a proof that is
// not canonical, a field element at or above `r`, a ciphertext of the wrong length, are each refused by the same named
// reason on either path, with no second implementation of the rules. **Conversions *out of* the node's types refuse
// what the decode refuses too** (`TryFrom<&_>`, never `From`): a node never sends what it would itself reject.
use std::convert::TryFrom;

use tari_transaction_components::tari_proof_of_work::ProofOfWork;

use super::{core as proto_core, types as proto_types};
use crate::{
    blocks::agc_block::{self as agc_block_items, AgcBlock, AgcBlockError, AgcBlockHeader, CoinbaseOutput},
    validation::payment::{MessageParts, PaymentTransaction, WireError},
};

impl TryFrom<&PaymentTransaction> for proto_types::AgcPaymentTransaction {
    type Error = WireError;

    /// Refuses a transaction the decode would refuse (`PaymentTransaction::check_canonical`).
    fn try_from(tx: &PaymentTransaction) -> Result<Self, Self::Error> {
        tx.check_canonical()?;
        Ok(Self {
            root: tx.root.to_vec(),
            epoch: tx.epoch,
            city: u32::from(tx.city),
            fee: tx.fee,
            owed: tx.owed,
            nullifier: tx.nullifier.to_vec(),
            out0: tx.out0.to_vec(),
            out1: tx.out1.to_vec(),
            ct0: tx.carried.ct0.to_vec(),
            tag0: tx.carried.tag0.to_vec(),
            ct1: tx.carried.ct1.to_vec(),
            tag1: tx.carried.tag1.to_vec(),
            proof: tx.proof.clone(),
            trailer: tx.carried.trailer.as_ref().map(|t| t.to_vec()).unwrap_or_default(),
        })
    }
}

impl TryFrom<proto_types::AgcPaymentTransaction> for PaymentTransaction {
    type Error = WireError;

    /// Every check of the binary decode, by the binary decode itself: the message is written as the payment's wire bytes and read back by
    /// `PaymentTransaction::from_wire_bytes`, the one codec (an unknown length, a trailer that is neither empty nor 800 B, a city above 65,535, a field at or
    /// above `r` are each refused by the same named reason). The city is never narrowed.
    fn try_from(m: proto_types::AgcPaymentTransaction) -> Result<Self, Self::Error> {
        PaymentTransaction::from_message_parts(
            MessageParts {
                root: &m.root,
                epoch: m.epoch,
                city: m.city,
                fee: m.fee,
                owed: m.owed,
                nullifier: &m.nullifier,
                out0: &m.out0,
                out1: &m.out1,
                ct0: &m.ct0,
                tag0: &m.tag0,
                ct1: &m.ct1,
                tag1: &m.tag1,
                trailer: &m.trailer,
            },
            m.proof,
        )
    }
}

impl TryFrom<&CoinbaseOutput> for proto_types::AgcCoinbaseOutput {
    type Error = AgcBlockError;

    /// Refuses a `pk` that is not a canonical field element, as `CoinbaseOutput::from_slices` does on the way in.
    fn try_from(c: &CoinbaseOutput) -> Result<Self, Self::Error> {
        let c = CoinbaseOutput::new(c.pk, c.tag_field)?;
        Ok(Self { pk: c.pk.to_vec(), tag_field: c.tag_field.to_vec() })
    }
}

impl TryFrom<proto_types::AgcCoinbaseOutput> for CoinbaseOutput {
    type Error = AgcBlockError;

    fn try_from(m: proto_types::AgcCoinbaseOutput) -> Result<Self, Self::Error> {
        CoinbaseOutput::from_slices(&m.pk, &m.tag_field)
    }
}

impl From<&AgcBlockHeader> for proto_core::AgcBlockHeader {
    fn from(h: &AgcBlockHeader) -> Self {
        Self {
            version: u32::from(h.version),
            height: h.height,
            prev_hash: h.prev_hash.to_vec(),
            timestamp: h.timestamp.as_u64(),
            note_root: h.note_root.to_vec(),
            body_root: h.body_root.to_vec(),
            pow: Some(proto_core::ProofOfWork::from(h.pow.clone())),
            nonce: h.nonce,
        }
    }
}

impl TryFrom<proto_core::AgcBlockHeader> for AgcBlockHeader {
    type Error = AgcBlockError;

    fn try_from(h: proto_core::AgcBlockHeader) -> Result<Self, Self::Error> {
        let pow = match h.pow {
            Some(p) => ProofOfWork::try_from(p).map_err(AgcBlockError::Invalid)?,
            None => return Err(AgcBlockError::Invalid("No proof of work provided".into())),
        };
        AgcBlockHeader::from_parts(
            h.version,
            h.height,
            &h.prev_hash,
            h.timestamp,
            &h.note_root,
            &h.body_root,
            pow,
            h.nonce,
        )
    }
}

impl TryFrom<&AgcBlock> for proto_core::AgcBlock {
    type Error = AgcBlockError;

    fn try_from(b: &AgcBlock) -> Result<Self, Self::Error> {
        b.check_shape()?;
        // Story 17.21 (`test-list7`): the test-only seventh list has no message form (no gRPC route, no relay); a body that carries items is refused by name.
        #[cfg(feature = "test-list7")]
        if !b.body.test_seventh.is_empty() {
            return Err(AgcBlockError::Invalid("the test-only seventh list has no message form".into()));
        }
        Ok(Self {
            header: Some((&b.header).into()),
            body: Some(proto_core::AgcBlockBody {
                coinbase: b
                    .body
                    .coinbase
                    .iter()
                    .map(proto_types::AgcCoinbaseOutput::try_from)
                    .collect::<Result<Vec<_>, _>>()?,
                payments: b
                    .body
                    .payments
                    .iter()
                    .enumerate()
                    .map(|(index, p)| {
                        proto_types::AgcPaymentTransaction::try_from(p)
                            .map_err(|source| AgcBlockError::Payment { index, source })
                    })
                    .collect::<Result<Vec<_>, _>>()?,
                // Story 2.18: each item as its canonical wire encoding; a list a decode would refuse is not sent.
                awards: agc_block_items::encode_message_items(&b.body.awards)?,
                stage_actions: agc_block_items::encode_message_items(&b.body.stage_actions)?,
                cancels: agc_block_items::encode_message_items(&b.body.cancels)?,
                foundation_payments: agc_block_items::encode_message_items(&b.body.foundation_payments)?,
                term_items: agc_block_items::encode_message_items(&b.body.term_items)?,
                // Story 14.8a: each two-input payment as its canonical wire encoding (793 B, or 1,593 B behind a trailer); one a decode would refuse is not sent.
                two_input_payments: b
                    .body
                    .two_input_payments
                    .iter()
                    .enumerate()
                    .map(|(index, p)| {
                        p.check_canonical()
                            .and_then(|()| p.to_wire_bytes())
                            .map_err(|source| AgcBlockError::TwoInputPayment { index, source })
                    })
                    .collect::<Result<Vec<_>, _>>()?,
            }),
        })
    }
}

impl TryFrom<proto_core::AgcBlock> for AgcBlock {
    type Error = AgcBlockError;

    /// Every check of the binary decode, by the one shared function (`AgcBlock::from_message`): counts and height
    /// first, the ceiling before any payment is built, then the coinbase and each payment.
    fn try_from(m: proto_core::AgcBlock) -> Result<Self, Self::Error> {
        let header = AgcBlockHeader::try_from(
            m.header.ok_or_else(|| AgcBlockError::Invalid("Block header not provided".into()))?,
        )?;
        let body = m.body.ok_or_else(|| AgcBlockError::Invalid("Block body not provided".into()))?;
        AgcBlock::from_message(
            header,
            body.coinbase,
            body.payments,
            body.awards,
            body.stage_actions,
            body.cancels,
            body.foundation_payments,
            body.term_items,
            body.two_input_payments,
        )
    }
}
