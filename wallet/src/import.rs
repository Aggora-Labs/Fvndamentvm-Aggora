//! ⭐ Story 22.15 (D-836, L9): `import-note`. The opening of a payment the scan did not find (a wrong view tag or a broken ciphertext), as the sender's `sent` prints it,
//! is checked against this wallet's own key and recorded in the wallet file; the SCAN stores the note when it reads the block whose output has that commitment
//! ([`crate::pair_state::Payee`]). Nothing here asks a node. `[CANDIDATE]`; nothing clears I-9.
use crate::hash::{Field, Hasher};
use crate::keys::Keys;
use crate::pair_state::ImportRec;
use crate::store::Store;

/// An opening as `sent` prints it, parsed.
#[derive(Debug, PartialEq, Eq)]
pub struct Opening {
    pub commitment: Field,
    pub amount: u64,
    pub rseed: [u8; 32],
    pub stamp: u32,
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn parse_hex64(flag: &str, v: &str) -> Result<[u8; 32], String> {
    if v.len() != 64 || !v.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!("{flag} needs 64 hex digits"));
    }
    let mut out = [0u8; 32];
    for (i, o) in out.iter_mut().enumerate() {
        *o = u8::from_str_radix(&v[2 * i..2 * i + 2], 16).map_err(|_| format!("{flag} needs 64 hex digits"))?;
    }
    Ok(out)
}

/// The only parser of an opening: 64 hex digits for the commitment and the rseed, a whole number of base units above zero, an epoch number. A missing part is
/// refused naming it.
pub fn parse_opening(commitment: Option<&str>, amount: Option<&str>, rseed: Option<&str>, stamp: Option<&str>) -> Result<Opening, String> {
    let commitment = parse_hex64("--commitment", commitment.ok_or("import-note needs --commitment")?)?;
    let rseed = parse_hex64("--rseed", rseed.ok_or("import-note needs --rseed")?)?;
    let amount = amount.ok_or("import-note needs --amount")?;
    let amount: u64 = if amount.bytes().all(|b| b.is_ascii_digit()) { amount.parse().map_err(|_| "--amount needs a whole number of base units")? } else { return Err("--amount needs a whole number of base units".into()) };
    if amount == 0 {
        return Err("--amount needs a whole number of base units above zero".into());
    }
    let stamp = stamp.ok_or("import-note needs --stamp")?;
    let stamp: u32 = if stamp.bytes().all(|b| b.is_ascii_digit()) { stamp.parse().map_err(|_| "--stamp needs an epoch number (a whole number)")? } else { return Err("--stamp needs an epoch number (a whole number)".into()) };
    Ok(Opening { commitment, amount, rseed, stamp })
}

/// Records the opening, after the three checks in their order, each refusing with its own sentence and changing nothing. Returns nothing on success: the first
/// block of the opening's epoch is worked out by the caller for the command's closing words.
pub fn import_note(store: &mut Store, h: &mut Hasher, keys: &Keys, o: &Opening) -> Result<(), String> {
    // (1) The four must make the commitment under this wallet's own address key.
    let made = h.note(&keys.address().pk, o.amount, &crate::enc::note_r(&o.rseed), o.stamp).map_err(|e| e.to_string())?;
    if made != o.commitment {
        return Err(crate::words::IMPORT_REFUSED_NOT_THIS_KEY.into());
    }
    // (2) A note this wallet already holds, (3) an opening already recorded.
    if store.holds_commitment(&o.commitment) {
        return Err(crate::words::IMPORT_REFUSED_HELD.into());
    }
    let rec = ImportRec { commitment: hex(&o.commitment), value: o.amount, rseed: hex(&o.rseed), stamp: o.stamp };
    if !store.import_opening(rec).map_err(|e| e.to_string())? {
        return Err(crate::words::IMPORT_REFUSED_RECORDED.into());
    }
    Ok(())
}

/// The first block of epoch `stamp` (the payment was made in a block of that epoch), and never below block 1.
pub fn first_block_of(network: agc_constants::Network, stamp: u32) -> u64 {
    u64::from(stamp).saturating_mul(agc_constants::agc_blocks_per_epoch(network)).max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    const C: &str = "0101010101010101010101010101010101010101010101010101010101010101";

    #[test]
    fn story_22_15_parse_opening_takes_what_sent_prints() {
        let o = parse_opening(Some(C), Some("5000000000"), Some(C), Some("7")).unwrap();
        assert_eq!((o.commitment, o.amount, o.rseed, o.stamp), ([1u8; 32], 5_000_000_000, [1u8; 32], 7));
    }

    #[test]
    fn story_22_15_parse_opening_refuses_what_is_not_an_opening() {
        let short = &C[..63];
        assert!(parse_opening(Some(short), Some("1"), Some(C), Some("1")).unwrap_err().contains("--commitment"));
        assert!(parse_opening(Some(C), Some("1"), Some("zz"), Some("1")).unwrap_err().contains("--rseed"));
        assert!(parse_opening(Some(C), Some("0"), Some(C), Some("1")).unwrap_err().contains("--amount"));
        assert!(parse_opening(Some(C), Some("x"), Some(C), Some("1")).unwrap_err().contains("--amount"));
        assert!(parse_opening(Some(C), Some("-1"), Some(C), Some("1")).unwrap_err().contains("--amount"));
        assert!(parse_opening(Some(C), Some("1"), Some(C), Some("x")).unwrap_err().contains("--stamp"));
        assert!(parse_opening(None, Some("1"), Some(C), Some("1")).unwrap_err().contains("--commitment"));
        assert!(parse_opening(Some(C), None, Some(C), Some("1")).unwrap_err().contains("--amount"));
        assert!(parse_opening(Some(C), Some("1"), None, Some("1")).unwrap_err().contains("--rseed"));
        assert!(parse_opening(Some(C), Some("1"), Some(C), None).unwrap_err().contains("--stamp"));
    }
}
