// Copyright 2026. The AggoraCoin Project
//
// Story 2.6e (D-94 section 2, DW-224): **the pure Ed25519 key check, in a neutral module.** It used to live in `city_keys`, so
// `consensus/checkpoints.rs` imported a path the reachability guard (`agc_state_is_reachable_from_no_live_path`) rightly flags.
// The check touches no AGC state, so it lives here and BOTH sides import it; nothing was allowlisted to make the guard pass.
use curve25519_dalek::edwards::CompressedEdwardsY;
use ed25519_dalek::VerifyingKey;
use phase1_math::{HYBRID_ED25519_KEY_BYTES, HybridPublicKey};

/// Is `bytes` a usable city key: the **canonical** encoding of a point in the prime-order subgroup? Canonical, because
/// `ed25519-dalek` reduces a non-canonical `y` and accepts it, so two byte strings could name one key and slip past the
/// distinctness rule; prime-order, which also excludes every small-order point (under which signatures verify for every
/// message).
///
/// ⭐ Story 23.3 (DW-1585): this judges a 32-byte Ed25519 key, and so names that width, not the city key type: a city key is the 64-byte hybrid
/// key now, and [`usable_hybrid_key`] is its check, as it is the Foundation signer's (Story 23.4) and a founder key's (Story 23.5). Of the keys the chain
/// judges, only `k1` is a bare 32-byte Ed25519 key.
pub(crate) fn usable_key(bytes: &[u8; HYBRID_ED25519_KEY_BYTES]) -> Result<(), &'static str> {
    let point = CompressedEdwardsY(*bytes).decompress().ok_or("not a point on the curve")?;
    if point.compress().to_bytes() != *bytes {
        return Err("not the canonical encoding of its point");
    }
    if !point.is_torsion_free() || point.is_small_order() {
        return Err("not in the prime-order subgroup (a small-order or mixed-order point)");
    }
    VerifyingKey::from_bytes(bytes).map_err(|_| "not a verifying key")?;
    Ok(())
}

/// **Story 23.2 (D-844): is `bytes` a usable HYBRID authority key** (`mechanisms.md` §1.5)? Its Ed25519 half passes
/// [`usable_key`]; the two halves are not byte-equal; the SLH-DSA half is not all zero. Every 32-byte string is a
/// well-formed SLH-DSA public key (FIPS 205 has no invalid one), so the all-zero refusal only catches a slot nobody
/// filled (DW-1581, `mechanisms.md` §1.5's key admission). It judges one key: that no half is used by two keys is the rule of the table that admits them.
///
/// ⭐ Story 23.3: called wherever a city key, a term decision's ADD key or a re-key's `new_key` is admitted; Story 23.4: and a Foundation signer's.
pub(crate) fn usable_hybrid_key(bytes: &HybridPublicKey) -> Result<(), &'static str> {
    let (ed, slh) = bytes.split_at(HYBRID_ED25519_KEY_BYTES);
    let ed: &[u8; HYBRID_ED25519_KEY_BYTES] = ed.try_into().expect("the Ed25519 half is 32 bytes");
    usable_key(ed)?;
    if ed.as_slice() == slh {
        return Err("the two halves are equal");
    }
    if slh.iter().all(|b| *b == 0) {
        return Err("the SLH-DSA half is all zero");
    }
    Ok(())
}
