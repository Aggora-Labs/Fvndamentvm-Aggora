//! Story 16.6 (D-803 2c): **the inclusion evidence a node serves with a status reply, and the checks this wallet can make of it with no node code.**
//!
//! `body_root` is a FLAT hash, not a tree, so a block's "inclusion path" is its preimage: the payment count, the coinbase, the ordered transaction
//! ids, the five item lists' roots and the two-input list's root (`node/.../agc_block/mod.rs`, `body_root_from_ids`). The node serves those parts and the
//! header's canonical bytes; this module re-derives, from the bytes alone:
//!
//! 1. the payment's own **transaction id** (a domain-separated Blake2b-256 of the wire bytes, `transaction_id_of_wire_bytes`) and that it sits at the
//!    stated **position** of the stated list;
//! 2. the **`body_root`** the served preimage hashes to, against the one the header carries (bytes 82 to 114 of the header);
//! 3. the **block hash** the header's bytes hash to, against the one the node served.
//!
//! ⭐ Story 21.8: a pruning node serves, for a block below its floor, the header in a second, 155 B form: `H(pow_data)` in the place of `pow_data`
//! ([`STRIPPED_HEADER_BYTES`]). The block hash is the same value from either form. A full header can be 155 B too (28 B of `pow_data`), so the form is
//! never chosen by length: it is the one whose recomputed hash is the block hash served, and neither is accepted if neither hashes to it.
//!
//! ⚠️ **What "checks" means, and does not.** These are consistency checks of one node's answer with itself. **Nothing here verifies proof of work**: a node
//! that fabricates the header too passes every one of them (D-803 section 3: header verification on a phone is research, not the MVP). The wallet stores the
//! evidence with the archived payment so a later verifying wallet needs no new RPC (a whole header only: a stripped one has no `pow_data` to check), and it labels what it checked ([`Checked`]) and what it did not.
//!
//! The hash construction is a copy of the node's on purpose (this crate imports nothing from `node/`, D-41 item 3): `agc_node`'s `agc_blocks` tests recompute
//! every value here from the node's own functions and refuse a difference, so the two cannot drift unseen.
use crate::hash::Field;
use blake2b_simd::Params;

/// Story 21.8: the stripped header's fixed length (a copy of the node's `PRUNED_HEADER_BYTES`): the 115 fixed bytes through the algorithm byte, the
/// 32 B `H(pow_data)` and the 8 B nonce.
pub const STRIPPED_HEADER_BYTES: usize = 155;
/// The most header bytes the node serves as evidence (a copy of the node's `MAX_EVIDENCE_HEADER_BYTES`); a longer one is not believed.
pub const MAX_HEADER_BYTES: usize = 64 * 1024;
/// The most ids one block can hold: its byte ceiling over the smallest payment (a copy of the node's bound: 2^25 B over 751 B).
pub const MAX_IDS: usize = (1usize << 25) / crate::pair_pay::WIRE_LEN;

/// AGC's network wire bytes (`node/common/src/configuration/network.rs`: the first byte of the sha256 of "AggoraCoin mainnet" and so on). A node test pins
/// them to the node's own.
pub const fn network_byte(network: agc_constants::Network) -> u8 {
    match network {
        agc_constants::Network::MainNet => 0xA5,
        agc_constants::Network::TestNet => 0x14,
        agc_constants::Network::LocalNet => 0x29,
    }
}

const DOMAIN: &[u8] = b"com.tari.base_layer.core.blocks";
/// ⭐ Story 24.7a (DW-2109): a payment's id splits at the PROOF, 512 bytes from the end, because a first payment's statement is 800 B longer than a repeat's and no offset
/// from the front names the split (the node's `transaction_id_of_wire_bytes`).
const PROOF_LEN: usize = agc_plonk_verifier::PROOF_LEN;

/// Which list holds the payment the evidence was asked about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Listed {
    /// The one-input payments (751 or 1,551 B).
    OneInput,
    /// The two-input payments (793 or 1,593 B).
    TwoInput,
    /// Not in this block: a different payment, or none was asked about.
    NotInBlock,
}

/// What a node served: the evidence of one kept block, as bytes (nothing about it is trusted until [`check`] has looked).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Evidence {
    pub block_hash: Field,
    /// The header's canonical (borsh) bytes.
    pub header: Vec<u8>,
    /// The one-input payments' transaction ids, 32 B each, in body order.
    pub payment_ids: Vec<u8>,
    /// The two-input payments' transaction ids, 32 B each, in list order.
    pub two_input_ids: Vec<u8>,
    /// `pk` then `tag_field` (64 B), or empty when the block has no coinbase.
    pub coinbase: Vec<u8>,
    /// The five item lists' roots: awards, stage actions, cancellations, Foundation payments, term items (5 x 32 B).
    pub list_roots: Vec<u8>,
    pub position: u32,
    pub listed: Listed,
}

/// What [`check`] established. Everything here was derived from the evidence's own bytes; none of it is proof of work.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checked {
    /// The payment's id is the id at `position` of the list named (`false` when the payment is not in this block, where there is nothing to place).
    pub payment_placed: bool,
    /// The served preimage hashes to the `body_root` the header carries.
    pub body_root_matches_header: bool,
    /// The header's bytes hash to the served block hash.
    pub block_hash_matches_header: bool,
    /// The block's height, read from the header.
    pub height: u64,
}

fn hasher(label: &str, net: u8) -> blake2b_simd::State {
    let label = format!("{label}.n{net}");
    let mut s = Params::new().hash_length(32).to_state();
    // `tari_crypto`'s domain tag: u64 LE length of ("<domain>.v0.<label>"), then the text.
    let len = (DOMAIN.len() + 2 + 1 + 1 + label.len()) as u64;
    s.update(&len.to_le_bytes());
    s.update(DOMAIN);
    s.update(b".v0.");
    s.update(label.as_bytes());
    s
}

fn digest(s: blake2b_simd::State) -> Field {
    s.finalize().as_bytes().try_into().expect("32 bytes")
}

fn blake(data: &[u8]) -> Field {
    Params::new().hash_length(32).hash(data).as_bytes().try_into().expect("32 bytes")
}

fn id_under(label: &str, net: u8, wire: &[u8]) -> Field {
    let (statement, proof) = wire.split_at(wire.len().saturating_sub(PROOF_LEN));
    let mut s = hasher(label, net);
    s.update(&blake(statement));
    s.update(&blake(proof));
    digest(s)
}

/// The transaction id of a one-input payment (751 or 1,551 B) on the network with wire byte `net`: `H("agc_transaction", net ‖ H(statement) ‖ H(proof))`.
pub fn transaction_id(net: u8, wire: &[u8]) -> Field {
    id_under("agc_transaction", net, wire)
}

/// The transaction id of a two-input payment (793 or 1,593 B): the same construction under `agc_transaction.two_input`.
pub fn two_input_transaction_id(net: u8, wire: &[u8]) -> Field {
    id_under("agc_transaction.two_input", net, wire)
}

/// `H("agc_body.two_input", net ‖ u32 LE count ‖ ids)`: the sixth root, built from transaction ids.
fn two_input_root(net: u8, ids: &[u8]) -> Field {
    let mut s = hasher("agc_body.two_input", net);
    s.update(&((ids.len() / 32) as u32).to_le_bytes());
    s.update(ids);
    digest(s)
}

/// The `body_root` the preimage hashes to: `H("agc_body", net ‖ count ‖ coinbase flag ‖ [pk ‖ tag] ‖ ids ‖ five roots ‖ two_input_root)`.
pub(crate) fn body_root_of(net: u8, e: &Evidence) -> Field {
    let mut s = hasher("agc_body", net);
    s.update(&((e.payment_ids.len() / 32) as u32).to_le_bytes());
    if e.coinbase.is_empty() {
        s.update(&[0u8]);
    } else {
        s.update(&[1u8]);
        s.update(&e.coinbase);
    }
    s.update(&e.payment_ids);
    s.update(&e.list_roots);
    s.update(&two_input_root(net, &e.two_input_ids));
    digest(s)
}

/// The header's fixed prefix: `version` u16, `height` u64, `prev_hash`, `timestamp` u64, `note_root`, `body_root`, then the proof of work and the nonce.
const HEADER_BODY_ROOT: std::ops::Range<usize> = 82..114;

struct HeaderView<'a> {
    version: u16,
    height: u64,
    prev_hash: &'a [u8],
    timestamp: u64,
    note_root: &'a [u8],
    body_root: Field,
    pow_algo: u8,
    pow: PowData<'a>,
    nonce: u64,
}

/// What a header holds of its proof of work, by form.
#[derive(Clone, Copy)]
enum PowData<'a> {
    /// The full header: `pow_data` as the header holds it and the node's hasher is given it: the borsh encoding, a u32 LE length then the bytes.
    Encoded(&'a [u8]),
    /// Story 21.8: the stripped header: `H(pow_data)` itself.
    Digest(Field),
}

/// The view of the fields the two forms share (the first 115 bytes), with what follows them as given.
fn view_of<'a>(h: &'a [u8], pow: PowData<'a>, nonce_at: usize) -> HeaderView<'a> {
    let u64_at = |at: usize| u64::from_le_bytes(h[at..at + 8].try_into().expect("8 bytes"));
    HeaderView {
        version: u16::from_le_bytes(h[0..2].try_into().expect("2 bytes")),
        height: u64_at(2),
        prev_hash: &h[10..42],
        timestamp: u64_at(42),
        note_root: &h[50..82],
        body_root: h[HEADER_BODY_ROOT].try_into().expect("32 bytes"),
        pow_algo: h[114],
        pow,
        nonce: u64_at(nonce_at),
    }
}

/// Story 21.8: the stripped form, if `h` has its length.
fn parse_stripped_header(h: &[u8]) -> Option<HeaderView<'_>> {
    (h.len() == STRIPPED_HEADER_BYTES).then(|| view_of(h, PowData::Digest(h[115..147].try_into().expect("32 bytes")), 147))
}

fn parse_header(h: &[u8]) -> Result<HeaderView<'_>, String> {
    let bad = || "the header is not the shape of an AGC header".to_string();
    if h.len() < 114 + 1 + 4 + 8 {
        return Err(bad());
    }
    let pow_len = u32::from_le_bytes(h[115..119].try_into().expect("4 bytes")) as usize;
    let pow_end = 119usize.checked_add(pow_len).ok_or_else(bad)?;
    // The header is exactly its fields: nothing after the nonce.
    if h.len() != pow_end + 8 {
        return Err(bad());
    }
    Ok(view_of(h, PowData::Encoded(&h[115..pow_end]), pow_end))
}

/// Story 21.18: what the chain check reads of one stripped header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChainHeader {
    pub height: u64,
    pub prev_hash: Field,
    pub timestamp: u64,
    pub note_root: Field,
    /// The block hash these bytes make on the network asked about (recomputed here, never served).
    pub hash: Field,
}

/// Story 21.18: the stripped form read for the chain check, under the network byte `net`; `None` when `h` is not [`STRIPPED_HEADER_BYTES`] long.
pub fn read_stripped_header(net: u8, h: &[u8]) -> Option<ChainHeader> {
    let v = parse_stripped_header(h)?;
    Some(ChainHeader {
        height: v.height,
        prev_hash: v.prev_hash.try_into().expect("32 bytes"),
        timestamp: v.timestamp,
        note_root: v.note_root.try_into().expect("32 bytes"),
        hash: header_hash(net, &v),
    })
}

/// A full header as a whole block begins with it, with the hash and the `body_root` these bytes make. Only the full form: a whole block carries its `pow_data`.
pub(crate) fn read_full_header(net: u8, h: &[u8]) -> Result<(ChainHeader, Field), String> {
    let v = parse_header(h)?;
    let header = ChainHeader {
        height: v.height,
        prev_hash: v.prev_hash.try_into().expect("32 bytes"),
        timestamp: v.timestamp,
        note_root: v.note_root.try_into().expect("32 bytes"),
        hash: header_hash(net, &v),
    };
    Ok((header, v.body_root))
}

/// The root one of the five item lists gives `body_root`: `H(label, net ‖ u32 LE length ‖ the list's wire bytes)`, the wire bytes being its count then its items.
pub(crate) fn list_root(net: u8, label: &str, wire: &[u8]) -> Field {
    let mut s = hasher(label, net);
    s.update(&(wire.len() as u32).to_le_bytes());
    s.update(wire);
    digest(s)
}

/// Every way `h` can be read as a header: the full form, the stripped one, or both (a full header with 28 B of `pow_data` is 155 B). Never empty.
fn header_forms(h: &[u8]) -> Result<Vec<HeaderView<'_>>, String> {
    let full = parse_header(h);
    let mut forms: Vec<HeaderView<'_>> = parse_stripped_header(h).into_iter().collect();
    match full {
        Ok(v) => forms.insert(0, v),
        Err(why) if forms.is_empty() => return Err(why),
        Err(_) => {},
    }
    Ok(forms)
}

fn header_hash(net: u8, v: &HeaderView<'_>) -> Field {
    let mut m = hasher("agc_block_header.mining", net);
    m.update(&v.version.to_le_bytes());
    m.update(&v.height.to_le_bytes());
    m.update(v.prev_hash);
    m.update(&v.timestamp.to_le_bytes());
    m.update(v.note_root);
    m.update(&v.body_root);
    let mining = digest(m);
    let pow_digest = match v.pow {
        PowData::Encoded(bytes) => {
            let mut d = hasher("agc_block_header.pow_data", net);
            d.update(bytes);
            digest(d)
        },
        PowData::Digest(d) => d,
    };
    let mut s = hasher("agc_block_header", net);
    s.update(&mining);
    s.update(&[v.pow_algo]);
    s.update(&pow_digest);
    s.update(&v.nonce.to_le_bytes());
    digest(s)
}

/// **For tests only (hidden from the docs): evidence for `wire` at position `at` among `others` other payments, self-consistent by construction** (a header
/// whose proof of work is arbitrary bytes, and the body root and block hash this module's own functions derive). It exists so a test can serve a node's
/// evidence, then alter it one way at a time; the NODE's own functions are what `agc_node`'s tests hold this module against.
#[doc(hidden)]
pub fn forge_for_test(net: u8, wire: &[u8], at: usize, others: usize) -> Evidence {
    let mut ids: Vec<u8> = Vec::new();
    for i in 0..others {
        ids.extend_from_slice(&[i as u8 + 1; 32]);
    }
    let mine = transaction_id(net, wire);
    let mut with_mine = ids[..at * 32].to_vec();
    with_mine.extend_from_slice(&mine);
    with_mine.extend_from_slice(&ids[at * 32..]);
    let mut e = Evidence {
        block_hash: [0; 32],
        header: Vec::new(),
        payment_ids: with_mine,
        two_input_ids: vec![],
        coinbase: vec![5; 64],
        list_roots: vec![9; 160],
        position: at as u32,
        listed: Listed::OneInput,
    };
    let mut h = Vec::new();
    h.extend_from_slice(&0u16.to_le_bytes());
    h.extend_from_slice(&7u64.to_le_bytes());
    h.extend_from_slice(&[1; 32]);
    h.extend_from_slice(&2u64.to_le_bytes());
    h.extend_from_slice(&[3; 32]);
    h.extend_from_slice(&body_root_of(net, &e));
    h.push(2);
    h.extend_from_slice(&3u32.to_le_bytes());
    h.extend_from_slice(&[7, 8, 9]);
    h.extend_from_slice(&11u64.to_le_bytes());
    e.block_hash = header_hash(net, &parse_header(&h).unwrap());
    e.header = h;
    e
}


/// Why a node's evidence is refused before any hash is made: a shape no honest node serves.
fn shape(e: &Evidence) -> Result<(), String> {
    if e.header.len() > MAX_HEADER_BYTES {
        return Err(format!("its header is {} bytes, over the {MAX_HEADER_BYTES} this wallet believes", e.header.len()));
    }
    if e.payment_ids.len() % 32 != 0 || e.two_input_ids.len() % 32 != 0 {
        return Err("its transaction ids are not whole 32-byte ids".into());
    }
    if e.payment_ids.len() / 32 > MAX_IDS || e.two_input_ids.len() / 32 > MAX_IDS {
        return Err("it lists more payments than a block can hold".into());
    }
    if !e.coinbase.is_empty() && e.coinbase.len() != 64 {
        return Err(format!("its coinbase is {} bytes, not 64", e.coinbase.len()));
    }
    if e.list_roots.len() != 5 * 32 {
        return Err(format!("its list roots are {} bytes, not 160", e.list_roots.len()));
    }
    Ok(())
}

/// **Checks what this wallet can without node code** (see the module doc for what that is not). `wire` is the payment the evidence was asked about and
/// `net` the network's wire byte. An `Err` names the first thing that does not hold; the caller then treats the node's claim as unchecked. ⭐ Story 21.9:
/// whatever this says, it decides nothing about the payment: the wallet's own scan does (`submit::settle`), and the evidence is said and kept.
pub fn check(e: &Evidence, wire: &[u8], net: u8) -> Result<Checked, String> {
    shape(e)?;
    let Some((shape, _)) = crate::pair_pay::shape_of_len(wire.len()) else {
        return Err(format!(
            "a payment is {}, {}, {} or {} bytes, this is {}",
            crate::pair_pay::WIRE_LEN,
            crate::pair_pay::WIRE_LEN_FIRST,
            crate::pair_pay::WIRE_LEN_TWO,
            crate::pair_pay::WIRE_LEN_TWO_FIRST,
            wire.len()
        ));
    };
    let (one, two) = (shape == crate::pair_pay::Shape::One, shape == crate::pair_pay::Shape::Two);
    let placed = match e.listed {
        Listed::NotInBlock => false,
        Listed::OneInput | Listed::TwoInput => {
            let (ids, want, mine) = match e.listed {
                Listed::OneInput => (&e.payment_ids, one, transaction_id(net, wire)),
                _ => (&e.two_input_ids, two, two_input_transaction_id(net, wire)),
            };
            if !want {
                return Err("it places the payment in the list for the other kind of payment".into());
            }
            let at = e.position as usize;
            let slot = ids.get(at * 32..at * 32 + 32).ok_or_else(|| format!("it puts the payment at position {at}, but the list holds {} ids", ids.len() / 32))?;
            if slot != mine.as_slice() {
                return Err(format!("the payment's transaction id is not the id at position {at}"));
            }
            true
        },
    };
    Ok(Checked { payment_placed: placed, ..check_block(e, net)? })
}

/// **Story 21.26b: the part of [`check`] that needs no payment**: the shape, the preimage against the header's `body_root`, and the header against the block hash
/// served. `payment_placed` is `false` (nothing was placed). A receipt file holds no payment's bytes, so its checker can say no more than this of the evidence.
pub fn check_block(e: &Evidence, net: u8) -> Result<Checked, String> {
    shape(e)?;
    let forms = header_forms(&e.header)?;
    // Both forms carry the `body_root` and the height in the same bytes.
    let (body_root, height) = (forms[0].body_root, forms[0].height);
    let body_root_matches_header = body_root_of(net, e) == body_root;
    if !body_root_matches_header {
        return Err("the transaction ids, coinbase and list roots it served do not hash to the body_root in its header".into());
    }
    // The form is the one that hashes to the block hash served; there is no other way to choose it.
    let block_hash_matches_header = forms.iter().any(|v| header_hash(net, v) == e.block_hash);
    if !block_hash_matches_header {
        return Err("its header does not hash to the block hash it served".into());
    }
    Ok(Checked { payment_placed: false, body_root_matches_header, block_hash_matches_header, height })
}

#[cfg(test)]
mod chain_check_tests;

#[cfg(test)]
mod tests {
    use super::*;

    /// The shape refusals fire before any hash: each malformed field is named.
    #[test]
    fn a_shape_no_honest_node_serves_is_refused_by_name() {
        let good = Evidence {
            block_hash: [1; 32],
            header: vec![0; 140],
            payment_ids: vec![0; 64],
            two_input_ids: vec![],
            coinbase: vec![],
            list_roots: vec![0; 160],
            position: 0,
            listed: Listed::NotInBlock,
        };
        assert!(shape(&good).is_ok());
        let mut e = good.clone();
        e.payment_ids.push(1);
        assert!(shape(&e).unwrap_err().contains("whole 32-byte ids"));
        let mut e = good.clone();
        e.coinbase = vec![0; 63];
        assert!(shape(&e).unwrap_err().contains("coinbase"));
        let mut e = good.clone();
        e.list_roots.pop();
        assert!(shape(&e).unwrap_err().contains("list roots"));
        let mut e = good.clone();
        e.header = vec![0; MAX_HEADER_BYTES + 1];
        assert!(shape(&e).unwrap_err().contains("header"));
        let mut e = good;
        e.payment_ids = vec![0; 32 * (MAX_IDS + 1)];
        assert!(shape(&e).unwrap_err().contains("more payments"));
    }

    #[test]
    fn a_header_is_exactly_its_fields() {
        // 114 fixed bytes, an algorithm byte, a u32 length and that many bytes of pow data, then the nonce.
        let mut h = vec![0u8; 114];
        h.push(2);
        h.extend_from_slice(&3u32.to_le_bytes());
        h.extend_from_slice(&[7, 8, 9]);
        h.extend_from_slice(&5u64.to_le_bytes());
        let v = parse_header(&h).unwrap();
        let PowData::Encoded(pow) = v.pow else { panic!("a full header holds its pow data") };
        assert_eq!((v.pow_algo, &pow[4..], v.nonce), (2, &[7u8, 8, 9][..], 5));
        h.push(0);
        assert!(parse_header(&h).is_err(), "a trailing byte is not an AGC header");
        assert!(parse_header(&h[..100]).is_err());
    }

    /// ⭐ **Story 21.8: the two header forms of ONE length.** A full header with 28 B of `pow_data` is 155 B, the stripped form's length. Each is accepted
    /// under the block hash served for it; neither is accepted under a third hash, and no altered byte of either is accepted under the block's hash.
    #[test]
    fn story_21_8_a_stripped_header_and_a_full_header_of_the_same_length_are_told_apart_by_the_block_hash() {
        let net = 0x29;
        let wire = vec![0xC3u8; crate::pair_pay::WIRE_LEN];
        let base = forge_for_test(net, &wire, 1, 3);
        // A full header of 155 B: the forged one's first 115 bytes, 28 B of pow data, a nonce.
        let mut full = base.header[..115].to_vec();
        full.extend_from_slice(&28u32.to_le_bytes());
        full.extend_from_slice(&[0x5A; 28]);
        full.extend_from_slice(&11u64.to_le_bytes());
        assert_eq!(full.len(), STRIPPED_HEADER_BYTES, "the two forms collide in length");
        assert_eq!(header_forms(&full).unwrap().len(), 2, "so the bytes alone read both ways");
        let full_hash = header_hash(net, &parse_header(&full).unwrap());
        let as_stripped_hash = header_hash(net, &parse_stripped_header(&full).unwrap());
        assert_ne!(full_hash, as_stripped_hash);

        let with = |header: &[u8], block_hash: Field| {
            let mut e = base.clone();
            e.header = header.to_vec();
            e.block_hash = block_hash;
            e
        };
        assert!(check(&with(&full, full_hash), &wire, net).unwrap().block_hash_matches_header, "the full form, under its own hash");

        // The stripped form of that same block: `H(pow_data)` in the place of the pow data. Same block hash, 155 B.
        let mut d = hasher("agc_block_header.pow_data", net);
        d.update(&full[115..147]);
        let mut stripped = full[..115].to_vec();
        stripped.extend_from_slice(&digest(d));
        stripped.extend_from_slice(&11u64.to_le_bytes());
        assert_eq!(stripped.len(), STRIPPED_HEADER_BYTES);
        let ok = check(&with(&stripped, full_hash), &wire, net).expect("the stripped form hashes to the block's own hash");
        assert_eq!((ok.payment_placed, ok.block_hash_matches_header, ok.height), (true, true, 7));

        // A stripped header whose pow data is long gone (its full form is not 155 B) is accepted the same way.
        let mut d = hasher("agc_block_header.pow_data", net);
        d.update(&base.header[115..base.header.len() - 8]);
        let mut short = base.header[..115].to_vec();
        short.extend_from_slice(&digest(d));
        short.extend_from_slice(&base.header[base.header.len() - 8..]);
        assert!(check(&with(&short, base.block_hash), &wire, net).is_ok(), "the forged block in its stripped form");

        // Nothing is accepted that does not hash to the served block hash: neither form under a third hash, and no altered byte of either form
        // (from the algorithm byte on, which leaves the body root alone).
        for header in [&full, &stripped, &short] {
            assert!(check(&with(header, [0xEE; 32]), &wire, net).unwrap_err().contains("block hash"));
        }
        for header in [&full, &stripped] {
            for at in 114..header.len() {
                let mut bad = header.clone();
                bad[at] ^= 1;
                assert!(check(&with(&bad, full_hash), &wire, net).is_err(), "byte {at}");
            }
        }
        // A stripped header one byte short or long is no header.
        for bad in [stripped[..154].to_vec(), [stripped.clone(), vec![0]].concat()] {
            assert!(check(&with(&bad, full_hash), &wire, net).is_err());
        }
    }

    /// ⭐ What the wallet CAN check, and that it refuses each way the node's evidence can lie: a wrong id at the position, a position out of range, a
    /// preimage that does not hash to the header's body root, a header that does not hash to the block hash. Each with a negative control (the same
    /// evidence, untouched, passes), so the assertion can fail.
    #[test]
    fn the_wallet_refuses_evidence_that_does_not_hold_together_and_accepts_the_one_that_does() {
        let net = 0x29;
        let wire = vec![0xC3u8; crate::pair_pay::WIRE_LEN];
        let e = forge_for_test(net, &wire, 2, 4);
        let ok = check(&e, &wire, net).expect("consistent evidence passes");
        assert_eq!((ok.payment_placed, ok.body_root_matches_header, ok.block_hash_matches_header, ok.height), (true, true, true, 7));
        // Another network's byte: every hash changes, so it does not hold together.
        assert!(check(&e, &wire, 0xA5).is_err(), "evidence is bound to its network");
        // A payment that is not the one at that position.
        let other = vec![0xC4u8; crate::pair_pay::WIRE_LEN];
        assert!(check(&e, &other, net).unwrap_err().contains("not the id at position 2"));
        // A position past the list.
        let mut far = e.clone();
        far.position = 9;
        assert!(check(&far, &wire, net).unwrap_err().contains("position 9"));
        // A swapped id changes the preimage, so it no longer hashes to the header's body root.
        let mut swapped = e.clone();
        swapped.payment_ids[0] ^= 1;
        assert!(check(&swapped, &wire, net).unwrap_err().contains("do not hash to the body_root"));
        // A header altered after the fact does not hash to the block hash the node served (or, if its body root moved, to the preimage).
        let mut hdr = e.clone();
        *hdr.header.last_mut().unwrap() ^= 1;
        assert!(check(&hdr, &wire, net).unwrap_err().contains("block hash"));
        let mut hash = e.clone();
        hash.block_hash[0] ^= 1;
        assert!(check(&hash, &wire, net).unwrap_err().contains("block hash"));
        // A payment the evidence says is in the other list.
        let mut wrong_list = e.clone();
        wrong_list.listed = Listed::TwoInput;
        assert!(check(&wrong_list, &wire, net).unwrap_err().contains("other kind"));
        // Not in the block: nothing to place, but the preimage and the hash still have to hold.
        let mut absent = e.clone();
        absent.listed = Listed::NotInBlock;
        assert!(!check(&absent, &wire, net).unwrap().payment_placed);
    }
}
