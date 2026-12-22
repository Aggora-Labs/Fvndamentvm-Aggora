//! ⭐ Story 22.12 (D-836): notes paid to ONE-TIME keys, a miner's coinbase and a Foundation payment, and how the wallet spends them.
//!
//! A coinbase note is paid to `pk_h`, derived from the seed and the height `h` it was mined at (`Keys::coinbase_pk`); its `r` IS `h`, so the scan and the sweep find the key
//! from the note alone (no gap limit). A Foundation payee hands the director `foundation_pk(i)` for ONE payment (`agc-wallet foundation-pk`); the sweep finds the index by
//! trying `0 ..= foundation_next + FOUNDATION_GAP + FOUNDATION_SWEEP_EXTRA`.
//!
//! These notes are never picked by an ordinary payment (`send::is_one_time`): each is swept alone, as an award note is, by the sweep that is Story 22.13's. What this buys is
//! exactly "your address no longer lists what you mined or received"; the amount of a coinbase or a Foundation payment is public, so the sweep inherits L2 (Story 22.13).
//! `[CANDIDATE]`; nothing clears I-9.
use crate::enc::{height_of, FOUNDATION_GAP};
use crate::hash::{Field, HashError, Hasher};
use crate::keys::Keys;
use crate::note::Note;
use crate::store::Store;
use agc_constants::Network;
use std::collections::HashMap;
use zeroize::Zeroizing;

/// How many indices past the scan's window a sweep still tries for a Foundation note's key (T5).
pub const FOUNDATION_SWEEP_EXTRA: u32 = 10_000;

/// Finds the secret of a one-time note from the seed's two roots.
pub struct Resolver {
    coinbase_root: Zeroizing<[u8; 32]>,
    foundation_root: Zeroizing<[u8; 32]>,
    network: Network,
    /// The Foundation indices tried are `0..limit`.
    limit: u32,
    /// The scan's window, `0..window`, tried first: a payee the scan found raised the counter, so its index is almost always here.
    window: u32,
    /// `pk -> index` for `0..built`, built on first need: the window first, and out to `limit` only for a note the window does not hold.
    foundation: HashMap<Field, u32>,
    built: u32,
}

impl Resolver {
    pub fn new(entropy: &[u8], network: Network, foundation_next: u32) -> Result<Resolver, crate::keys::KeyError> {
        Ok(Resolver {
            coinbase_root: Keys::coinbase_root(entropy, network)?,
            foundation_root: Keys::foundation_root(entropy, network)?,
            network,
            limit: foundation_next.min(crate::enc::FOUNDATION_MAX_INDEX).saturating_add(FOUNDATION_GAP).saturating_add(FOUNDATION_SWEEP_EXTRA),
            window: foundation_next.min(crate::enc::FOUNDATION_MAX_INDEX).saturating_add(FOUNDATION_GAP),
            foundation: HashMap::new(),
            built: 0,
        })
    }

    pub fn of_store(store: &Store) -> Result<Resolver, String> {
        Resolver::new(&store.entropy().map_err(|e| e.to_string())?, store.network().map_err(|e| e.to_string())?, store.foundation_next()).map_err(|e| e.to_string())
    }

    /// The secret that opens `note`: a coinbase's by the height its `r` names, else a Foundation payee's by index. `Ok(None)`: the note is not this wallet's one-time note.
    /// Every key returned is CHECKED: `hash_pk(sk) == note.pk`.
    pub fn secret_for(&mut self, note: &Note, h: &mut Hasher) -> Result<Option<Zeroizing<Field>>, HashError> {
        if let Some(height) = height_of(&note.r) {
            if let Ok(sk) = Keys::coinbase_secret_of(&self.coinbase_root, self.network, height) {
                if h.pk(&sk)? == note.pk {
                    return Ok(Some(sk));
                }
            }
        }
        // The scan's window first (a few dozen hashes), the whole `0..limit` (about 10,000 more) only for a note the window does not hold; what is built is kept.
        for upto in [self.window, self.limit] {
            self.extend_to(upto, h)?;
            if let Some(i) = self.foundation.get(&note.pk) {
                return Ok(Keys::foundation_secret_of(&self.foundation_root, self.network, *i).ok());
            }
        }
        Ok(None)
    }

    /// Adds `foundation_pk(i) -> i` for `built..upto` to the map.
    fn extend_to(&mut self, upto: u32, h: &mut Hasher) -> Result<(), HashError> {
        while self.built < upto {
            if let Ok(sk) = Keys::foundation_secret_of(&self.foundation_root, self.network, self.built) {
                self.foundation.insert(h.pk(&sk)?, self.built);
            }
            self.built += 1;
        }
        Ok(())
    }
}

/// The notes this wallet holds under a one-time key (neither its address key nor a bound award key) whose secret it can derive, each with that secret. Spent ones are in the
/// list too; the caller judges them by the nullifier under the secret.
pub fn held(store: &Store, h: &mut Hasher) -> Result<Vec<(Note, Zeroizing<Field>)>, String> {
    let entropy = store.entropy().map_err(|e| e.to_string())?;
    let network = store.network().map_err(|e| e.to_string())?;
    let (sk, _) = Keys::secrets(&entropy, network).map_err(|e| e.to_string())?;
    let address_pk = h.pk(&sk).map_err(|e| e.to_string())?;
    let awards = store.award_pks().map_err(|e| e.to_string())?;
    let mut resolver = Resolver::of_store(store)?;
    let mut out = Vec::new();
    for n in store.notes().map_err(|e| e.to_string())? {
        if n.pk == address_pk || awards.contains(&n.pk) {
            continue;
        }
        if let Some(sk) = resolver.secret_for(&n, h).map_err(|e| e.to_string())? {
            out.push((n, sk));
        }
    }
    Ok(out)
}

/// [`held`], less the notes whose spend is recorded.
pub fn unspent(store: &Store, h: &mut Hasher) -> Result<Vec<Note>, String> {
    let mut out = Vec::new();
    for (n, sk) in held(store, h)? {
        let nf = n.nullifier(h, &sk).map_err(|e| e.to_string())?;
        if !store.spent_nullifiers().contains(&nf.iter().map(|b| format!("{b:02x}")).collect::<String>()) {
            out.push(n);
        }
    }
    Ok(out)
}
