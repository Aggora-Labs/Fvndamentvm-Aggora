// Copyright 2026. The AggoraCoin Project
//
// Story 2.6a (D-41): conversions between AGC's block types (`tari_core::blocks::agc_block`,
// `tari_core::validation::payment`) and their gRPC messages (`proto/{types,transaction,block}.proto`). Nothing live
// calls them: the Mimblewimble messages are untouched and still what the node serves.
//
// A message is not a canonical encoding: every conversion *into* the node's types goes through the checks a binary
// decode makes (`PaymentTransaction::into_canonical`, `CoinbaseOutput::from_slices`, `AgcBlock::from_message`), so a
// non-canonical proof, a field element at or above `r`, a wrong-length field, a second coinbase output, payments in a
// height-0 block, or a message the ceiling cannot hold is refused by the same named reason here as anywhere else.
// There is one copy of those rules, in `tari_core`. Conversions *out of* the node's types refuse what the decode
// refuses too (`TryFrom<&_>`, never `From`): a node never serves what it would itself reject, and an encoding failure
// is an error, never an empty `id`.
use std::convert::TryFrom;

use tari_core::{
    blocks::agc_block::{self as agc_block_items, AgcBlock, AgcBlockError, AgcBlockHeader, CoinbaseOutput},
    validation::payment::{MessageParts, PaymentTransaction, WireError},
};
use tari_transaction_components::tari_proof_of_work::ProofOfWork;

use crate::tari_rpc as grpc;

impl TryFrom<&PaymentTransaction> for grpc::AgcPaymentTransaction {
    type Error = WireError;

    /// Refuses a transaction the decode would refuse (`PaymentTransaction::check_canonical`): the transaction has an
    /// id if and only if it can be encoded, so `id` is never empty. Story 24.7a: no age and no `k` is carried; the trailer is empty or 800 B.
    fn try_from(tx: &PaymentTransaction) -> Result<Self, Self::Error> {
        tx.check_canonical()?;
        Ok(Self {
            id: tx.transaction_id()?.to_vec(),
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

impl TryFrom<grpc::AgcPaymentTransaction> for PaymentTransaction {
    type Error = WireError;

    /// Every check of the binary decode, by the binary decode itself (`PaymentTransaction::from_message_parts`). The `id` field is output-only and ignored.
    fn try_from(m: grpc::AgcPaymentTransaction) -> Result<Self, Self::Error> {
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

impl TryFrom<&CoinbaseOutput> for grpc::AgcCoinbaseOutput {
    type Error = AgcBlockError;

    /// Refuses a `pk` that is not a canonical field element, as `CoinbaseOutput::from_slices` does on the way in.
    fn try_from(c: &CoinbaseOutput) -> Result<Self, Self::Error> {
        let c = CoinbaseOutput::new(c.pk, c.tag_field)?;
        Ok(Self {
            pk: c.pk.to_vec(),
            tag_field: c.tag_field.to_vec(),
        })
    }
}

impl TryFrom<grpc::AgcCoinbaseOutput> for CoinbaseOutput {
    type Error = AgcBlockError;

    fn try_from(m: grpc::AgcCoinbaseOutput) -> Result<Self, Self::Error> {
        CoinbaseOutput::from_slices(&m.pk, &m.tag_field)
    }
}

impl From<&AgcBlockHeader> for grpc::AgcBlockHeader {
    fn from(h: &AgcBlockHeader) -> Self {
        Self {
            hash: h.hash().to_vec(),
            version: u32::from(h.version),
            height: h.height,
            prev_hash: h.prev_hash.to_vec(),
            timestamp: h.timestamp.as_u64(),
            note_root: h.note_root.to_vec(),
            body_root: h.body_root.to_vec(),
            pow: Some(grpc::ProofOfWork {
                pow_algo: h.pow_algo().as_u64(),
                pow_data: h.pow.pow_data.to_vec(),
            }),
            nonce: h.nonce,
        }
    }
}

impl TryFrom<grpc::AgcBlockHeader> for AgcBlockHeader {
    type Error = AgcBlockError;

    /// The `hash` field is output-only and ignored: a receiver computes the hash itself.
    fn try_from(h: grpc::AgcBlockHeader) -> Result<Self, Self::Error> {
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

impl TryFrom<&AgcBlock> for grpc::AgcBlock {
    type Error = AgcBlockError;

    fn try_from(b: &AgcBlock) -> Result<Self, Self::Error> {
        b.check_shape()?;
        Ok(Self {
            header: Some((&b.header).into()),
            body: Some(grpc::AgcBlockBody {
                coinbase: b
                    .body
                    .coinbase
                    .iter()
                    .map(grpc::AgcCoinbaseOutput::try_from)
                    .collect::<Result<Vec<_>, _>>()?,
                payments: b
                    .body
                    .payments
                    .iter()
                    .enumerate()
                    .map(|(index, p)| {
                        grpc::AgcPaymentTransaction::try_from(p)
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

impl TryFrom<grpc::AgcBlock> for AgcBlock {
    type Error = AgcBlockError;

    /// Every check of the binary decode, by the one shared function (`AgcBlock::from_message`).
    fn try_from(m: grpc::AgcBlock) -> Result<Self, Self::Error> {
        let header = AgcBlockHeader::try_from(
            m.header
                .ok_or_else(|| AgcBlockError::Invalid("Block header not provided".into()))?,
        )?;
        let body = m
            .body
            .ok_or_else(|| AgcBlockError::Invalid("Block body not provided".into()))?;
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

#[cfg(test)]
mod test {
    use tari_common::configuration::Network;
    use tari_common_types::types::FixedHash;
    use tari_core::{
        blocks::{agc_block::AgcBlockBody, genesis_block::get_agc_genesis_block},
        validation::payment::{PairCarried, BN254_FR_MODULUS_BE},
    };
    use tari_transaction_components::tari_proof_of_work::{PowAlgorithm, PowData};
    use tari_utilities::epoch_time::EpochTime;

    use super::*;

    /// A canonical proof that verifies nothing (no proving is needed to exercise the conversions): the nine point slots
    /// (`agc_plonk_verifier::POINT_OFFSETS`) hold G1's generator, compressed (`0x80 | x = 1`), and the scalars are zero. It passes the strict codec.
    fn canonical_proof() -> Vec<u8> {
        let mut p = vec![0u8; 512];
        for o in [0usize, 32, 64, 96, 128, 160, 192, 224, 448] {
            p[o] = 0x80;
            p[o + 31] = 1;
        }
        p
    }

    /// A payment with recognisable, pairwise-distinct field values and a canonical, non-verifying proof.
    fn payment(n: u8) -> PaymentTransaction {
        PaymentTransaction {
            root: [0x01 + n; 32],
            epoch: 101 + u32::from(n),
            city: 3_003 + u16::from(n),
            fee: 5_000_005 + u64::from(n),
            owed: 40_004 + u64::from(n),
            nullifier: [0x10 + n; 32],
            out0: [0x20 + n; 32],
            out1: [0x28 + n; 32],
            carried: PairCarried {
                ct0: std::array::from_fn(|i| (i as u8).wrapping_mul(3).wrapping_add(n)),
                tag0: [0x66 + n; 4],
                ct1: std::array::from_fn(|i| (i as u8).wrapping_mul(5).wrapping_add(n)),
                tag1: [0x88 - n; 4],
                // The first payment carries a handshake trailer, the second does not: both shapes cross the message.
                trailer: (n == 0).then(|| Box::new(std::array::from_fn(|i| (i as u8).wrapping_add(0x30)))),
            },
            proof: canonical_proof(),
        }
    }

    /// A block above the genesis whose header, coinbase and payments carry values that are all different from one
    /// another (height 9, nonce 77,777, version 0; epoch, city, owed and fee all apart), so a conversion that
    /// swaps two fields of one type cannot round-trip.
    fn block() -> AgcBlock {
        let body = AgcBlockBody {
            coinbase: Some(CoinbaseOutput::new([0x0D; 32], [0xDC; 32]).expect("canonical")),
            payments: vec![payment(0), payment(1)],
            ..Default::default()
        };
        let mut pow = ProofOfWork::default();
        pow.pow_algo = PowAlgorithm::RandomXM;
        pow.pow_data = PowData::from_bytes_truncate(b"agc-grpc");
        AgcBlock {
            header: AgcBlockHeader {
                version: 0,
                height: 9,
                prev_hash: FixedHash::from([0x91; 32]),
                timestamp: EpochTime::from(1_790_001_234),
                note_root: [0x07; 32],
                body_root: body.body_root(0).expect("a body the layout can hold has a body_root"),
                pow,
                nonce: 77_777,
            },
            body,
        }
    }

    #[test]
    fn agc_block_grpc_round_trips_a_block_with_a_coinbase_and_payments_and_sets_the_output_only_id() {
        let b = block();
        let msg = grpc::AgcBlock::try_from(&b).expect("to message");
        let header = msg.header.as_ref().expect("header");
        assert_eq!((header.version, header.height, header.nonce, header.timestamp), (0, 9, 77_777, 1_790_001_234));
        assert_eq!(header.hash, b.header.hash().to_vec());
        assert_eq!(header.body_root, b.header.body_root.to_vec());
        assert_eq!(header.note_root, vec![0x07; 32]);
        assert_eq!(header.prev_hash, vec![0x91; 32]);
        let body = msg.body.as_ref().expect("body");
        assert_eq!(body.coinbase.len(), 1);
        assert_eq!((&body.coinbase[0].pk, &body.coinbase[0].tag_field), (&vec![0x0D; 32], &vec![0xDC; 32]));
        assert_eq!(body.payments.len(), 2);
        // Every field lands where it belongs, and the output-only `id` is the transaction id, never empty.
        for (i, m) in body.payments.iter().enumerate() {
            let i = i as u32;
            assert_eq!((m.epoch, m.city), (101 + i, 3_003 + i), "payment {i}");
            assert_eq!((m.owed, m.fee), (40_004 + u64::from(i), 5_000_005 + u64::from(i)), "payment {i}");
            assert_eq!(m.id.len(), 32, "payment {i}: the id is set");
            assert_eq!(m.id, b.body.payments[i as usize].transaction_id().expect("id").to_vec(), "payment {i}");
        }
        assert_ne!(body.payments[0].id, body.payments[1].id, "each payment has its own id");
        // The `id`s and the `hash` a caller sends are ignored: the block is rebuilt from the rest, and is the same.
        let mut sent = msg.clone();
        sent.header.as_mut().expect("header").hash = vec![0xAA; 3];
        for p in &mut sent.body.as_mut().expect("body").payments {
            p.id = vec![0xAB; 3];
        }
        let back = AgcBlock::try_from(sent).expect("from message");
        assert_eq!(back.to_bytes().expect("encode"), b.to_bytes().expect("encode"), "every field back in its place");
        assert_eq!(back.header.hash(), b.header.hash());
        assert_eq!(back.check_body_root(), Ok(()));
        assert_eq!(back.body.coinbase, b.body.coinbase);
        for (a, e) in back.body.payments.iter().zip(&b.body.payments) {
            assert_eq!((a.epoch, a.city, a.owed, a.fee), (e.epoch, e.city, e.owed, e.fee));
        }
    }

    /// ⭐ **Story 18.21 (criterion 6, the gRPC path): REAL proofs cross the message unchanged.** The committed real payments of Story 14.9 (a one-input and a
    /// two-input first payment, each with its 800 B trailer and its 512 B proof made by the pinned prover) in a block's two payment lists: the message carries
    /// each proof's bytes as they are, the output-only id is each payment's transaction id, and the block rebuilt from the message is byte-for-byte the block
    /// sent (so its hash and its body root, which binds every proof byte, D-86), each payment re-encoding to the exact wire bytes it was made as. One proof
    /// bit changed is a different transaction id in the message (the conversion keeps no copy of a proof it could substitute).
    ///   cd node && cargo test --release --no-default-features -p minotari_app_grpc --lib -- --test-threads=1 story_18_21_
    #[test]
    fn story_18_21_real_proofs_take_the_peer_and_relay_and_grpc_paths_grpc_round_trip() {
        use tari_core::validation::payment::{TwoInputPayment, PROOF_LEN};
        const ONE: &[u8] =
            include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../base_layer/core/tests/data/story_14_9/payment_one.bin"));
        const TWO: &[u8] =
            include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../base_layer/core/tests/data/story_14_9/payment_two.bin"));
        let one = PaymentTransaction::from_wire_bytes(ONE).expect("the fixture's real one-input payment");
        let two = TwoInputPayment::from_wire_bytes(TWO).expect("the fixture's real two-input payment");
        let mut b = block();
        b.body.payments = vec![one.clone()];
        b.body.two_input_payments = vec![two.clone()];
        b.header.body_root = b.body.body_root(0).expect("a body_root");
        let msg = grpc::AgcBlock::try_from(&b).expect("to message");
        let body = msg.body.as_ref().expect("body");
        assert_eq!(body.payments.len(), 1);
        assert_eq!(body.payments[0].proof, one.proof, "the real proof's 512 bytes, as they are");
        assert_eq!(body.payments[0].proof.len(), PROOF_LEN);
        assert_eq!(body.payments[0].id, one.transaction_id().expect("id").to_vec());
        assert_eq!(body.two_input_payments, vec![TWO.to_vec()], "the two-input payment as its exact wire bytes, proof included");
        let back = AgcBlock::try_from(msg.clone()).expect("from message");
        assert_eq!(back.to_bytes().expect("encode"), b.to_bytes().expect("encode"), "the block rebuilt is the block sent");
        assert_eq!(back.header.hash(), b.header.hash());
        assert_eq!(back.check_body_root(), Ok(()));
        assert_eq!(back.body.payments[0].to_wire_bytes().expect("encode"), ONE.to_vec(), "the one-input payment re-encodes to its wire bytes");
        assert_eq!(back.body.two_input_payments[0].to_wire_bytes().expect("encode"), TWO.to_vec());
        // a proof bit changed: another transaction id in the message, and the original block's body root no longer holds
        let mut changed = b.clone();
        changed.body.payments[0].proof[PROOF_LEN - 1] ^= 0x01;
        assert_ne!(
            changed.body.payments[0].transaction_id().expect("id").to_vec(),
            body.payments[0].id,
            "a changed proof is a different transaction"
        );
        assert!(
            matches!(changed.check_body_root(), Err(tari_core::blocks::agc_block::AgcBlockError::BodyRootMismatch)),
            "the body root binds the proof bytes (D-86)"
        );
        println!("story_18_21 C6 gRPC: a {} B and a {} B real payment crossed the message byte-for-byte", ONE.len(), TWO.len());
    }

    /// Story 8.7d (D-206): the Foundation's payments travel as their canonical wire bytes in the fourth list, and the body root
    /// binds them, so a conversion that dropped the list would fail the root check.
    #[test]
    fn agc_block_grpc_carries_the_foundation_list_as_wire_bytes_and_the_root_binds_it() {
        // The payment is built from its documented wire bytes (this crate does not depend on the reference model): seq 8, amount 8, pk 32,
        // tag_field 32, purpose length 2, purpose, fee 8, expiry_height 8, signature count 2, then (signer index 4, hybrid signature 7,920) each
        // (Story 23.4, D-844: Ed25519 64, then SLH-DSA 7,856, as `FOUNDATION_SIGNATURE_WIRE_BYTES`).
        let purpose = b"translate the whitepaper";
        let mut payment = Vec::new();
        payment.extend_from_slice(&0u64.to_le_bytes());
        payment.extend_from_slice(&1_000_000_000u64.to_le_bytes());
        payment.extend_from_slice(&[0x31; 32]);
        payment.extend_from_slice(&[0x32; 32]);
        payment.extend_from_slice(&u16::try_from(purpose.len()).expect("short").to_le_bytes());
        payment.extend_from_slice(purpose);
        payment.extend_from_slice(&1_000u64.to_le_bytes());
        payment.extend_from_slice(&1_000_000u64.to_le_bytes()); // expiry_height (Story 12.9)
        payment.extend_from_slice(&1u16.to_le_bytes());
        payment.extend_from_slice(&0u32.to_le_bytes());
        payment.extend_from_slice(&[0x33; 7_920]);
        let mut msg = grpc::AgcBlock::try_from(&block()).expect("to message");
        msg.body.as_mut().expect("body").foundation_payments = vec![payment.clone()];
        let mut b = AgcBlock::try_from(msg).expect("decodes");
        b.header.body_root = b.body.body_root(0).expect("root");
        let msg = grpc::AgcBlock::try_from(&b).expect("to message");
        let body = msg.body.as_ref().expect("body");
        assert_eq!(body.foundation_payments.len(), 1, "the fourth list is in the message");
        assert_eq!(body.foundation_payments, vec![payment.clone()], "its bytes are the payment's wire bytes");
        let back = AgcBlock::try_from(msg.clone()).expect("from message");
        assert_eq!(back.body.foundation_payments.len(), 1);
        assert_eq!(back.to_bytes().expect("encode"), b.to_bytes().expect("encode"));
        assert_eq!(back.check_body_root(), Ok(()));
        // Stripping the list in transit is caught by the root, never silently accepted.
        let mut stripped = msg;
        stripped.body.as_mut().expect("body").foundation_payments.clear();
        let stripped = AgcBlock::try_from(stripped).expect("a list may be empty");
        assert_ne!(stripped.check_body_root(), Ok(()), "the root commits to the Foundation's payments");
    }

    #[test]
    fn agc_block_grpc_carries_the_term_list_as_wire_bytes_and_the_root_binds_it() {
        // A chunk by its documented wire bytes: tag 1, boundary 4, index 4, entry count 2, one rate entry (kind 0, city 4, amount 8), path count 1, one hash.
        let mut chunk = vec![1u8];
        chunk.extend_from_slice(&300u32.to_le_bytes());
        chunk.extend_from_slice(&0u32.to_le_bytes());
        chunk.extend_from_slice(&1u16.to_le_bytes());
        chunk.push(0);
        chunk.extend_from_slice(&7u32.to_le_bytes());
        chunk.extend_from_slice(&5u64.to_le_bytes());
        chunk.push(1);
        chunk.extend_from_slice(&[0x44; 32]);
        let mut msg = grpc::AgcBlock::try_from(&block()).expect("to message");
        msg.body.as_mut().expect("body").term_items = vec![chunk.clone()];
        let mut b = AgcBlock::try_from(msg).expect("decodes");
        b.header.body_root = b.body.body_root(0).expect("root");
        let msg = grpc::AgcBlock::try_from(&b).expect("to message");
        let body = msg.body.as_ref().expect("body");
        assert_eq!(body.term_items, vec![chunk.clone()], "the fifth list's bytes are the item's wire bytes");
        let back = AgcBlock::try_from(msg.clone()).expect("from message");
        assert_eq!(back.body.term_items.len(), 1);
        assert_eq!(back.to_bytes().expect("encode"), b.to_bytes().expect("encode"));
        assert_eq!(back.check_body_root(), Ok(()));
        // Stripping the list in transit is caught by the root; a byte left over is refused by the one decode.
        let mut stripped = msg.clone();
        stripped.body.as_mut().expect("body").term_items.clear();
        assert_ne!(AgcBlock::try_from(stripped).expect("a list may be empty").check_body_root(), Ok(()));
        let mut extra = msg;
        extra.body.as_mut().expect("body").term_items[0].push(0);
        assert!(AgcBlock::try_from(extra).is_err());
    }

    /// Story 2.18: Mechanism 3's items travel as their canonical wire bytes, and come back through the one decode.
    #[test]
    fn agc_block_grpc_carries_the_three_item_lists_as_wire_bytes_and_refuses_what_the_decode_refuses() {
        // The items are built from their documented wire bytes (this crate does not depend on the reference model).
        let mut award_bytes = Vec::new();
        award_bytes.extend_from_slice(&[1; 32]);
        award_bytes.extend_from_slice(&5u32.to_le_bytes());
        award_bytes.extend_from_slice(&123_456_789u128.to_le_bytes());
        award_bytes.extend_from_slice(&6u32.to_le_bytes());
        award_bytes.extend_from_slice(&[2; 32]);
        award_bytes.push(2);
        award_bytes.extend_from_slice(&5000u16.to_le_bytes());
        award_bytes.extend_from_slice(&10_000u16.to_le_bytes());
        award_bytes.extend_from_slice(&[3; 7_920]); // a city's hybrid signature (Story 23.3): Ed25519 64, then SLH-DSA 7,856
        let mut cancel_bytes = Vec::new();
        cancel_bytes.extend_from_slice(&[4; 32]);
        cancel_bytes.extend_from_slice(&5u32.to_le_bytes());
        cancel_bytes.extend_from_slice(&[2; 32]);
        cancel_bytes.extend_from_slice(&[5; 7_920]); // hybrid, as the award's
        let mut release_bytes = vec![1u8];
        release_bytes.extend_from_slice(&[2; 32]);
        release_bytes.extend_from_slice(&[6; 32]);
        release_bytes.extend_from_slice(&5000u16.to_le_bytes());
        // Items enter the node's types only through the message decode, which is the point of the test.
        let mut msg = grpc::AgcBlock::try_from(&block()).expect("to message");
        {
            let body = msg.body.as_mut().expect("body");
            body.awards = vec![award_bytes.clone()];
            body.cancels = vec![cancel_bytes.clone()];
            body.stage_actions = vec![release_bytes.clone()];
        }
        let mut b = AgcBlock::try_from(msg).expect("decodes");
        b.header.body_root = b.body.body_root(0).expect("root");
        let msg = grpc::AgcBlock::try_from(&b).expect("to message");
        let body = msg.body.as_ref().expect("body");
        assert_eq!(body.awards, vec![award_bytes.clone()], "an item's message bytes are its wire bytes");
        assert_eq!(body.stage_actions, vec![release_bytes.clone()]);
        assert_eq!(body.cancels, vec![cancel_bytes.clone()]);
        assert_eq!((body.stage_actions.len(), body.cancels.len()), (1, 1));
        let back = AgcBlock::try_from(msg.clone()).expect("from message");
        assert_eq!(back.to_bytes().expect("encode"), b.to_bytes().expect("encode"), "every item back in its place");
        assert_eq!(back.check_body_root(), Ok(()));
        assert_eq!((back.body.awards.len(), back.body.cancels.len(), back.body.stage_actions.len()), (1, 1, 1));
        // A message cannot say what a block cannot: a byte over, an item cut short, an unknown stage tag.
        let mut extra = msg.clone();
        extra.body.as_mut().expect("body").cancels[0].push(0);
        assert!(matches!(AgcBlock::try_from(extra).err(), Some(AgcBlockError::Item { .. })));
        let mut short = msg.clone();
        short.body.as_mut().expect("body").awards[0].pop();
        assert!(matches!(AgcBlock::try_from(short).err(), Some(AgcBlockError::Item { .. })));
        let mut tag = msg;
        tag.body.as_mut().expect("body").stage_actions[0][0] = 9;
        assert!(matches!(AgcBlock::try_from(tag).err(), Some(AgcBlockError::Item { .. })));
        // The genesis carries none: an item in a height-0 message is refused by count, by name.
        let mut g = grpc::AgcBlock::try_from(&get_agc_genesis_block(Network::LocalNet)).expect("to message");
        g.body.as_mut().expect("body").cancels = vec![cancel_bytes];
        assert_eq!(AgcBlock::try_from(g).err(), Some(AgcBlockError::GenesisNotEmpty { found: 1 }));
    }

    #[test]
    fn agc_block_grpc_never_serves_what_it_would_refuse_and_never_an_empty_id() {
        // A payment the layout cannot hold has no transaction id, so it has no message: an error, never `id: []`.
        let mut p = payment(0);
        // (A trailer that is neither empty nor 800 B cannot be held in the type: that refusal is the message side's, below.)
        let mut m = grpc::AgcPaymentTransaction::try_from(&p).expect("control");
        m.ct1.pop();
        assert_eq!(
            PaymentTransaction::try_from(m).err(),
            Some(WireError::BadLength { field: "ct1", expected: 40, found: 39 })
        );
        let mut m = grpc::AgcPaymentTransaction::try_from(&p).expect("control");
        m.trailer.pop();
        assert_eq!(
            PaymentTransaction::try_from(m).err(),
            Some(WireError::BadLength { field: "trailer", expected: 800, found: 799 })
        );
        let mut m = grpc::AgcPaymentTransaction::try_from(&p).expect("control");
        m.city = 65_536;
        assert_eq!(PaymentTransaction::try_from(m).err(), Some(WireError::FieldTooWide { field: "city", value: 65_536, bytes: 2 }));
        let mut p = payment(0);
        p.proof[0] &= 0x3F; // flag bits 00: gnark's uncompressed form, not a legal compressed point
        let want = p.check_canonical().err();
        assert!(matches!(want, Some(WireError::Proof(_))), "the codec's own reason: {want:?}");
        assert_eq!(grpc::AgcPaymentTransaction::try_from(&p).err(), want);
        let mut p = payment(0);
        p.root = BN254_FR_MODULUS_BE;
        assert_eq!(
            grpc::AgcPaymentTransaction::try_from(&p).err(),
            Some(WireError::NonCanonicalField { field: "root" })
        );
        assert!(grpc::AgcPaymentTransaction::try_from(&payment(0)).is_ok(), "control");
        // A coinbase `pk` at or above the modulus, and the same refusals through a whole block.
        let mut cb = CoinbaseOutput::new([1; 32], [2; 32]).expect("canonical");
        cb.pk = BN254_FR_MODULUS_BE;
        assert_eq!(grpc::AgcCoinbaseOutput::try_from(&cb).err(), Some(AgcBlockError::CoinbaseNonCanonicalPk));
        let mut b = block();
        b.body.payments[1].nullifier = BN254_FR_MODULUS_BE;
        assert_eq!(
            grpc::AgcBlock::try_from(&b).err(),
            Some(AgcBlockError::Payment { index: 1, source: WireError::NonCanonicalField { field: "nullifier" } })
        );
    }

    #[test]
    fn agc_block_grpc_refuses_a_genesis_with_payments_by_count_and_a_message_over_the_ceiling_by_size() {
        // Payments in a height-0 message: refused by name before any is built (the proof below is garbage).
        let genesis = get_agc_genesis_block(Network::LocalNet);
        let mut msg = grpc::AgcBlock::try_from(&genesis).expect("to message");
        msg.body.as_mut().expect("body").payments = vec![grpc::AgcPaymentTransaction {
            proof: vec![0xFF; 512],
            ..Default::default()
        }];
        assert_eq!(AgcBlock::try_from(msg).err(), Some(AgcBlockError::GenesisNotEmpty { found: 1 }));
        // More payments than a 2^26 B block can hold: refused by size before the first is built (each would fail by name).
        let mut msg = grpc::AgcBlock::try_from(&block()).expect("to message");
        msg.body.as_mut().expect("body").payments = vec![Default::default(); 400_000];
        assert!(matches!(AgcBlock::try_from(msg).err(), Some(AgcBlockError::TooLarge { .. })));
    }

    /// The genesis is the one AGC block that needs no proof to build, so it can be round-tripped here.
    #[test]
    fn agc_block_grpc_round_trips_the_genesis_and_ignores_the_output_only_hash() {
        for network in [Network::MainNet, Network::TestNet, Network::LocalNet] {
            let genesis = get_agc_genesis_block(network);
            let msg = grpc::AgcBlock::try_from(&genesis).expect("to message");
            let body = msg.body.as_ref().expect("body");
            assert!(body.coinbase.is_empty() && body.payments.is_empty());
            assert_eq!(msg.header.as_ref().expect("header").hash, genesis.header.hash().to_vec());
            // The `hash` a caller sends is ignored: the block is rebuilt, and hashes as before.
            let mut sent = msg.clone();
            sent.header.as_mut().expect("header").hash = vec![0xAA; 3];
            let back = AgcBlock::try_from(sent).expect("from message");
            assert_eq!(back.to_bytes().expect("encode"), genesis.to_bytes().expect("encode"));
        }
    }

    #[test]
    fn agc_block_grpc_refuses_the_wrong_shapes_by_name() {
        let genesis = get_agc_genesis_block(Network::LocalNet);
        let msg = grpc::AgcBlock::try_from(&genesis).expect("to message");
        // A coinbase in the genesis, two coinbases, and a short header field.
        let one = grpc::AgcCoinbaseOutput { pk: vec![1; 32], tag_field: vec![2; 32] };
        let mut bad = msg.clone();
        bad.body.as_mut().expect("body").coinbase = vec![one.clone()];
        assert_eq!(AgcBlock::try_from(bad).err(), Some(AgcBlockError::CoinbasePlacement { height: 0, present: true }));
        let mut bad = msg.clone();
        bad.body.as_mut().expect("body").coinbase = vec![one.clone(), one.clone()];
        assert_eq!(AgcBlock::try_from(bad).err(), Some(AgcBlockError::CoinbaseOutputCount { found: 2 }));
        let mut bad = msg.clone();
        bad.header.as_mut().expect("header").body_root.pop();
        assert_eq!(
            AgcBlock::try_from(bad).err(),
            Some(AgcBlockError::BadFieldLength { field: "body_root", expected: 32, found: 31 })
        );
        // A payment with a ciphertext of the wrong length, and a canonical proof, is refused by name. (In a block
        // above the genesis: a genesis message with any payment is refused by its count, before this.) The proof
        // comes first, so this one carries a proof of the right length for the ciphertext to be what fails.
        let proof_len = 512;
        let mut bad = grpc::AgcBlock::try_from(&block()).expect("to message");
        bad.body.as_mut().expect("body").payments = vec![grpc::AgcPaymentTransaction {
            root: vec![0; 32],
            nullifier: vec![0; 32],
            out0: vec![0; 32],
            out1: vec![0; 32],
            ct0: vec![0; 39],
            proof: vec![0; proof_len],
            ..Default::default()
        }];
        assert_eq!(
            AgcBlock::try_from(bad).err(),
            Some(AgcBlockError::Payment {
                index: 0,
                source: WireError::BadLength { field: "ct0", expected: 40, found: 39 }
            })
        );
        // A proof of the wrong length is refused first, by the codec's own reason, the one the binary decode gives.
        let mut bad = grpc::AgcBlock::try_from(&block()).expect("to message");
        bad.body.as_mut().expect("body").payments[1].proof.pop();
        match AgcBlock::try_from(bad).err() {
            Some(AgcBlockError::Payment { index: 1, source: WireError::Proof(reason) }) => {
                assert_eq!(reason.to_string(), "ProofLength: 511 bytes, a proof is exactly 512");
            },
            other => panic!("the codec's own reason for a proof one byte short, with its index: {other:?}"),
        }
        // The header `version` is 4 bytes on the wire and 2 in the header: what does not fit is refused by name.
        let mut bad = msg.clone();
        bad.header.as_mut().expect("header").version = 65_536;
        assert_eq!(AgcBlock::try_from(bad).err(), Some(AgcBlockError::Invalid("header version too large".into())));
        // The coinbase output's own shape, by name.
        assert_eq!(
            CoinbaseOutput::try_from(grpc::AgcCoinbaseOutput { pk: vec![0xFF; 32], tag_field: vec![0; 32] }).err(),
            Some(AgcBlockError::CoinbaseNonCanonicalPk)
        );
        assert_eq!(
            CoinbaseOutput::try_from(grpc::AgcCoinbaseOutput { pk: vec![1; 32], tag_field: vec![0; 31] }).err(),
            Some(AgcBlockError::CoinbaseFieldLength { field: "tag_field", expected: 32, found: 31 })
        );
    }
}
