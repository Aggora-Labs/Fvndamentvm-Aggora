//! Spend key, view key, address and seed backup.
//!
//! ```text
//! backup  = BIP-39 mnemonic (D-52); entropy 16..32 bytes, 24 words by default
//! seed    = BIP-39 `to_seed("")`: 64 bytes (PBKDF2-HMAC-SHA512, 2048 rounds)
//! label   = "AGC/v1/wallet/<net>/<role>"          net: main | test | local; one function of (network, role): [`label`] (D-902)
//! sk      = HMAC-SHA512(key = label(net, spend), seed)[0..31]   as a 248-bit big-endian field element
//! ivk     = HMAC-SHA512(key = label(net, view),  seed) mod r    (r = Grumpkin's scalar field)
//! sk_C    = HMAC-SHA512(key = label(net, award), seed || C)[0..31]   one key per award (Story 9.13, D-141 2.1)
//! kem     = HMAC-SHA512(key = label(net, kem),   seed)          the ML-KEM-512 seed d || z, 64 bytes (Story 24.7, D-848)
//! change  = HMAC-SHA512(key = label(net, change), seed)[0..32]  the change secret of the pair-key format (Story 24.7)
//! coinbase_root   = HMAC-SHA512(key = label(net, coinbase),   entropy)[0..32]       Story 22.12 (D-836): what the scan carries to find a mined block's key
//! coinbase_sk(h)  = HMAC-SHA512(key = label(net, coinbase),   root || h_le8)[0..31]   one key per block height
//! foundation_root / foundation_sk(i): the same under label(net, foundation), `i` a 4-byte little-endian payment index
//! pk      = Poseidon2(TAG_PK, sk)                 the circuit's own key (`hash_pk`); pk_C = Poseidon2(TAG_PK, sk_C)
//! pk_d    = ivk * G on Grumpkin, 32 bytes compressed (D-17's key-exchange key)
//! address = base58( version || pk || pk_d || sha256(sha256(those 65 bytes))[0..4] )
//! version = 0x01 MainNet, 0x02 TestNet, 0x03 LocalNet (Story 17.22, D-829 A7): `address_version`, the one definition
//! ```
//!
//! `sk` takes 31 bytes so it is below 2^248 and never needs reduction mod the BN254 field.
//!
//! ⭐ **D-902 (DW-1690): every network, MainNet included, has its own keys.** One seed gives three unrelated wallets; a wallet file records its network and
//! refuses any other (`store.rs`). It does not separate forks of one network, and a leaked phrase still exposes every network. ⛔ No function that derives
//! `ivk`, the KEM seed or the change secret takes `sk` or `sk_C` (D-900 item 3).
//!
//! ⚠️ `[CANDIDATE]`: **the derivation labels above and the address text are NOT frozen.** D-58 lets a dev proceed on a
//! candidate that is reversible; a seed derivation is not (changing it changes every wallet restored from an existing
//! backup), and an address format is read by other people's software. Both wait for the sitting that ratifies
//! `docs/wallet/wallet-ux.md`, and nothing here may ship to mainnet before then. D-17's exact Grumpkin point encoding (Story
//! 3.2's scan) may also differ from the arkworks compressed form used for `pk_d`. Nothing is audited (I-9).
use crate::hash::{Field, HashError, Hasher};
use crate::pair::{PairAddress, PairKeys};
use ark_ec::{AffineRepr, CurveGroup, PrimeGroup};
use ark_ff::{BigInteger, PrimeField};
use ark_grumpkin::{Fr as GrumpkinScalar, Projective};
use ark_serialize::{CanonicalDeserialize, CanonicalSerialize};
use bip39::{Language, Mnemonic};
use hmac::{Hmac, Mac};
use sha2::Sha512;
use zeroize::{Zeroize, Zeroizing};
use agc_constants::Network;

/// What a seed-derived secret is for. With the network it picks the derivation label ([`label`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// `sk`, the spend key.
    Spend,
    /// `ivk`, the incoming viewing key.
    View,
    /// `sk_C`, the one-time key of an award (Story 9.13, D-141 section 2.1).
    Award,
    /// The ML-KEM-512 seed of the pair handshake (Story 24.7).
    Kem,
    /// The change secret of the pair-key format (Story 24.7).
    Change,
    /// Story 22.12 (D-836): the one-time keys a miner is paid to, one per block height.
    Coinbase,
    /// Story 22.12 (D-836): the one-time keys a Foundation payee hands over, one per payment.
    Foundation,
}

/// **D-902: the ONE place a derivation label is chosen.** Every pair is written out, with no default arm: a new network or a new role does not compile until
/// it has its own label. `[CANDIDATE]`: not frozen before the wallet-ux sitting.
pub const fn label(network: Network, role: Role) -> &'static [u8] {
    use Network::{LocalNet, MainNet, TestNet};
    match (network, role) {
        (MainNet, Role::Spend) => b"AGC/v1/wallet/main/spend",
        (MainNet, Role::View) => b"AGC/v1/wallet/main/view",
        (MainNet, Role::Award) => b"AGC/v1/wallet/main/award",
        (MainNet, Role::Kem) => b"AGC/v1/wallet/main/kem",
        (MainNet, Role::Change) => b"AGC/v1/wallet/main/change",
        (MainNet, Role::Coinbase) => b"AGC/v1/wallet/main/coinbase",
        (MainNet, Role::Foundation) => b"AGC/v1/wallet/main/foundation",
        (TestNet, Role::Spend) => b"AGC/v1/wallet/test/spend",
        (TestNet, Role::View) => b"AGC/v1/wallet/test/view",
        (TestNet, Role::Award) => b"AGC/v1/wallet/test/award",
        (TestNet, Role::Kem) => b"AGC/v1/wallet/test/kem",
        (TestNet, Role::Change) => b"AGC/v1/wallet/test/change",
        (TestNet, Role::Coinbase) => b"AGC/v1/wallet/test/coinbase",
        (TestNet, Role::Foundation) => b"AGC/v1/wallet/test/foundation",
        (LocalNet, Role::Spend) => b"AGC/v1/wallet/local/spend",
        (LocalNet, Role::View) => b"AGC/v1/wallet/local/view",
        (LocalNet, Role::Award) => b"AGC/v1/wallet/local/award",
        (LocalNet, Role::Kem) => b"AGC/v1/wallet/local/kem",
        (LocalNet, Role::Change) => b"AGC/v1/wallet/local/change",
        (LocalNet, Role::Coinbase) => b"AGC/v1/wallet/local/coinbase",
        (LocalNet, Role::Foundation) => b"AGC/v1/wallet/local/foundation",
    }
}

/// Story 17.22 (D-829 A7): the address's version byte, the ONE place it is defined. MainNet keeps 0x01 (an address made before this story stays valid
/// there); TestNet 0x02; LocalNet 0x03. The checksum covers it. Wallet format, not consensus.
pub const fn address_version(network: Network) -> u8 {
    match network {
        Network::MainNet => 0x01,
        Network::TestNet => 0x02,
        Network::LocalNet => 0x03,
    }
}

/// The inverse of [`address_version`]: `None` for a byte no network uses.
pub const fn network_of_version(v: u8) -> Option<Network> {
    match v {
        0x01 => Some(Network::MainNet),
        0x02 => Some(Network::TestNet),
        0x03 => Some(Network::LocalNet),
        _ => None,
    }
}

/// The name a person reads for a network.
pub const fn network_name(network: Network) -> &'static str {
    match network {
        Network::MainNet => "MainNet",
        Network::TestNet => "TestNet",
        Network::LocalNet => "LocalNet",
    }
}

/// The `--network` word for a network.
pub const fn network_flag(network: Network) -> &'static str {
    match network {
        Network::MainNet => "main",
        Network::TestNet => "test",
        Network::LocalNet => "local",
    }
}
/// The BN254 scalar field's modulus, big-endian: a field element is canonical only if it is below this.
const BN254_MODULUS_BE: [u8; 32] = [
    0x30, 0x64, 0x4e, 0x72, 0xe1, 0x31, 0xa0, 0x29, 0xb8, 0x50, 0x45, 0xb6, 0x81, 0x81, 0x58, 0x5d, 0x28, 0x33, 0xe8,
    0x48, 0x79, 0xb9, 0x70, 0x91, 0x43, 0xe1, 0xf5, 0x93, 0xf0, 0x00, 0x00, 0x01,
];
/// 24 words.
pub const DEFAULT_ENTROPY_BYTES: usize = 32;

#[derive(Debug, thiserror::Error)]
pub enum KeyError {
    /// BIP-39's own reason: wrong length, an unknown word, a bad checksum.
    #[error("that seed is not valid: {0}")]
    BadSeed(String),
    #[error("{0}")]
    Hash(#[from] HashError),
    #[error("that is not an AGC address: {0}")]
    BadAddress(&'static str),
    /// Story 17.22: an address of one network offered to a wallet acting on another.
    #[error("that is a {} address; this wallet is acting on {} (pass --network {} to act on {}). Nothing was spent.", network_name(*.address), network_name(*.wallet), network_flag(*.address), network_name(*.address))]
    WrongNetwork { address: Network, wallet: Network },
    #[error("derivation produced a zero key; refusing it")]
    DegenerateKey,
}

/// The two public KEYS of a wallet: the note key `pk` and the Diffie-Hellman key `pk_d`. ⭐ Story 24.7a: this is no longer an address (it has no text and no ML-KEM
/// key); the address a payer needs is [`crate::pair::PairAddress`], which holds these two and the encapsulation key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Address {
    pub pk: Field,
    pub pk_d: [u8; 32],
}

impl Address {
    /// The checks every address of this wallet's formats holds its two public keys to (the running address's, which [`crate::pair::PairAddress::from_text`] runs): `pk`
    /// a canonical field element, `pk_d` a point of Grumpkin's subgroup other than the identity.
    pub fn check(pk: &Field, pk_d: &[u8; 32]) -> Result<(), KeyError> {
        // Big-endian byte strings of equal length compare as integers.
        if *pk >= BN254_MODULUS_BE {
            return Err(KeyError::BadAddress("pk is not a canonical field element"));
        }
        // Checks the encoding, that the point is on the curve and in the subgroup.
        match ark_grumpkin::Affine::deserialize_compressed(&pk_d[..]) {
            Ok(pt) if !pt.is_zero() => Ok(()),
            _ => Err(KeyError::BadAddress("pk_d is not a valid Grumpkin point")),
        }
    }
}

/// A wallet's secrets. Zeroed on drop (best effort).
pub struct Keys {
    sk: Zeroizing<Field>,
    ivk: Zeroizing<[u8; 32]>,
    address: Address,
    /// Story 24.7a: everything the pair-key format needs, all derived from the seed under its own labels and none from `sk`.
    pair: PairKeys,
    /// Story 22.12 (D-836): the roots of the one-time keys (a miner's, a Foundation payee's), so a scan finds them without the seed, and the network they are for.
    coinbase_root: Zeroizing<[u8; 32]>,
    foundation_root: Zeroizing<[u8; 32]>,
    network: Network,
}

impl Keys {
    /// Generates a fresh seed from the operating system's CSPRNG. Returns the entropy (to be stored) and the keys.
    pub fn generate(network: Network, h: &mut Hasher) -> Result<(Zeroizing<Vec<u8>>, Keys), KeyError> {
        use rand::RngCore;
        let mut entropy = Zeroizing::new(vec![0u8; DEFAULT_ENTROPY_BYTES]);
        rand::rngs::OsRng.fill_bytes(&mut entropy);
        let keys = Keys::from_entropy(&entropy, network, h)?;
        Ok((entropy, keys))
    }

    /// The backup phrase for an entropy. Shown once, at creation (wallet-ux 3.1); never stored as text.
    pub fn phrase(entropy: &[u8]) -> Result<Zeroizing<String>, KeyError> {
        let m = Mnemonic::from_entropy_in(Language::English, entropy).map_err(|e| KeyError::BadSeed(e.to_string()))?;
        Ok(Zeroizing::new(m.to_string()))
    }

    /// Reads a backup phrase. A malformed one is refused with BIP-39's reason (wrong length, unknown word, checksum).
    pub fn entropy_from_phrase(phrase: &str) -> Result<Zeroizing<Vec<u8>>, KeyError> {
        // BIP-39's English list is lower case; a backup written in capitals is the same backup.
        let lower = Zeroizing::new(phrase.trim().to_lowercase());
        let m = Mnemonic::parse_in_normalized(Language::English, &lower)
            .map_err(|e| KeyError::BadSeed(e.to_string()))?;
        Ok(Zeroizing::new(m.to_entropy()))
    }

    pub fn from_phrase(phrase: &str, network: Network, h: &mut Hasher) -> Result<(Zeroizing<Vec<u8>>, Keys), KeyError> {
        let entropy = Keys::entropy_from_phrase(phrase)?;
        let keys = Keys::from_entropy(&entropy, network, h)?;
        Ok((entropy, keys))
    }

    /// The keys of `network` for this seed (D-902).
    pub fn from_entropy(entropy: &[u8], network: Network, h: &mut Hasher) -> Result<Keys, KeyError> {
        let (sk, ivk) = Keys::secrets(entropy, network)?;
        let pk = h.pk(&sk)?;
        Keys::assemble(sk, ivk, pk, entropy, network)
    }

    /// Story 9.13 (D-141 section 2.1, W-1): the one-time spend key of the award whose code is `c`:
    /// `HMAC-SHA512(label(network, award), seed || C)[0..31]` as a 248-bit field element. One key per award, never the address key; `C` is in
    /// the derivation, so two awards can never share a key (W-3). A zero key is refused. Derived without the hasher, like [`Keys::secrets`].
    /// `[CANDIDATE]`: not frozen before the wallet-ux sitting (a seed derivation is not reversible once wallets exist).
    pub fn award_secret(entropy: &[u8], network: Network, c: &Field) -> Result<Zeroizing<Field>, KeyError> {
        let seed = seed_of(entropy)?;
        let mut msg = Zeroizing::new(Vec::with_capacity(seed.len() + c.len()));
        msg.extend_from_slice(&seed[..]);
        msg.extend_from_slice(c);
        let mut s = mac(label(network, Role::Award), &msg);
        let mut sk = Zeroizing::new([0u8; 32]);
        sk[1..].copy_from_slice(&s[..31]);
        s.zeroize();
        if sk.iter().all(|b| *b == 0) {
            return Err(KeyError::DegenerateKey);
        }
        Ok(sk)
    }

    /// The public key of the award `c`: `hash_pk(sk_C)`. This is what a worker hands the city for the first sync (`--payee-pk`).
    pub fn award_pk(entropy: &[u8], network: Network, c: &Field, h: &mut Hasher) -> Result<Field, KeyError> {
        let sk = Keys::award_secret(entropy, network, c)?;
        Ok(h.pk(&sk)?)
    }

    /// ⭐ Story 22.12 (D-836, T1/T2): the root a scan carries so it can find the key of any mined height without the seed: `HMAC-SHA512(label(network, coinbase), entropy)[0..32]`.
    /// `[CANDIDATE]`: a derivation label is a restore format, not frozen before the wallet-ux sitting. (The spec's T1 writes the key as `HMAC(label, entropy || height)`; the
    /// two-level form here, root then key, is the one T2's "the scan key carries the coinbase root" needs: the scan never holds the entropy.)
    pub fn coinbase_root(entropy: &[u8], network: Network) -> Result<Zeroizing<[u8; 32]>, KeyError> {
        root_of(label(network, Role::Coinbase), entropy)
    }

    /// The one-time key of the block mined at `height`, from the root: `HMAC-SHA512(label(network, coinbase), root || height_le8)[0..31]` as a 248-bit field element.
    /// A zero key is refused, as [`Keys::award_secret`] refuses it.
    pub fn coinbase_secret_of(root: &[u8; 32], network: Network, height: u64) -> Result<Zeroizing<Field>, KeyError> {
        one_time_secret(label(network, Role::Coinbase), root, &height.to_le_bytes())
    }

    /// [`Keys::coinbase_secret_of`] from the seed's entropy.
    pub fn coinbase_secret(entropy: &[u8], network: Network, height: u64) -> Result<Zeroizing<Field>, KeyError> {
        let root = Keys::coinbase_root(entropy, network)?;
        Keys::coinbase_secret_of(&root, network, height)
    }

    /// The public key a miner is paid to at `height`: `hash_pk(coinbase_sk(height))`.
    pub fn coinbase_pk(entropy: &[u8], network: Network, height: u64, h: &mut Hasher) -> Result<Field, KeyError> {
        let sk = Keys::coinbase_secret(entropy, network, height)?;
        Ok(h.pk(&sk)?)
    }

    /// Story 22.12: the root of the Foundation payee keys, `HMAC-SHA512(label(network, foundation), entropy)[0..32]`.
    pub fn foundation_root(entropy: &[u8], network: Network) -> Result<Zeroizing<[u8; 32]>, KeyError> {
        root_of(label(network, Role::Foundation), entropy)
    }

    /// The one-time key of the Foundation payment `index`, from the root: `HMAC-SHA512(label(network, foundation), root || index_le4)[0..31]`. A zero key is refused.
    pub fn foundation_secret_of(root: &[u8; 32], network: Network, index: u32) -> Result<Zeroizing<Field>, KeyError> {
        one_time_secret(label(network, Role::Foundation), root, &index.to_le_bytes())
    }

    /// [`Keys::foundation_secret_of`] from the seed's entropy.
    pub fn foundation_secret(entropy: &[u8], network: Network, index: u32) -> Result<Zeroizing<Field>, KeyError> {
        let root = Keys::foundation_root(entropy, network)?;
        Keys::foundation_secret_of(&root, network, index)
    }

    /// The public key handed to the Foundation's director for payment `index`: `hash_pk(foundation_sk(index))`.
    pub fn foundation_pk(entropy: &[u8], network: Network, index: u32, h: &mut Hasher) -> Result<Field, KeyError> {
        let sk = Keys::foundation_secret(entropy, network, index)?;
        Ok(h.pk(&sk)?)
    }

    /// The two secrets, derived without the hasher (so opening a store never needs `bb`).
    pub fn secrets(entropy: &[u8], network: Network) -> Result<(Zeroizing<Field>, Zeroizing<[u8; 32]>), KeyError> {
        let seed = seed_of(entropy)?;
        let mut s = mac(label(network, Role::Spend), &seed[..]);
        let mut sk = Zeroizing::new([0u8; 32]);
        sk[1..].copy_from_slice(&s[..31]);
        s.zeroize();
        if sk.iter().all(|b| *b == 0) {
            return Err(KeyError::DegenerateKey);
        }
        let mut v = mac(label(network, Role::View), &seed[..]);
        let ivk_scalar = GrumpkinScalar::from_be_bytes_mod_order(&v);
        v.zeroize();
        let mut ivk = Zeroizing::new([0u8; 32]);
        let be = Zeroizing::new(ivk_scalar.into_bigint().to_bytes_be());
        ivk.copy_from_slice(&be);
        if ivk_scalar == GrumpkinScalar::from(0u64) {
            return Err(KeyError::DegenerateKey);
        }
        Ok((sk, ivk))
    }

    /// Story 24.7 (D-848, D-900 item 3): the 64 bytes `d || z` of this seed's ML-KEM-512 key pair on `network`. From the seed alone, never from `sk`.
    pub fn kem_seed(entropy: &[u8], network: Network) -> Result<Zeroizing<[u8; 64]>, KeyError> {
        let seed = seed_of(entropy)?;
        let mut m = mac(label(network, Role::Kem), &seed[..]);
        let out = Zeroizing::new(m);
        m.zeroize();
        Ok(out)
    }

    /// Story 24.7 (D-848, D-900 item 3): the change secret of this seed on `network`. From the seed alone, never from `sk`.
    pub fn change_secret(entropy: &[u8], network: Network) -> Result<Zeroizing<[u8; 32]>, KeyError> {
        let seed = seed_of(entropy)?;
        let mut m = mac(label(network, Role::Change), &seed[..]);
        let mut out = Zeroizing::new([0u8; 32]);
        out.copy_from_slice(&m[..32]);
        m.zeroize();
        Ok(out)
    }

    fn assemble(sk: Zeroizing<Field>, ivk: Zeroizing<[u8; 32]>, pk: Field, entropy: &[u8], network: Network) -> Result<Keys, KeyError> {
        let scalar = GrumpkinScalar::from_be_bytes_mod_order(&ivk[..]);
        let point = (Projective::generator() * scalar).into_affine();
        let mut pk_d = [0u8; 32];
        point.serialize_compressed(&mut pk_d[..]).expect("a compressed Grumpkin point is 32 bytes");
        let address = Address { pk, pk_d };
        let pair = PairKeys::build(&address, &ivk, entropy, network)?;
        let coinbase_root = Keys::coinbase_root(entropy, network)?;
        let foundation_root = Keys::foundation_root(entropy, network)?;
        Ok(Keys { sk, ivk, address, pair, coinbase_root, foundation_root, network })
    }

    /// The two public keys (`pk`, `pk_d`). The address text a payer needs is [`Keys::pair_address`].
    pub fn address(&self) -> &Address {
        &self.address
    }

    /// ⭐ **This wallet's address** in the pair-key format (D-848): `pk`, `pk_d` and the ML-KEM-512 encapsulation key.
    pub fn pair_address(&self) -> &PairAddress {
        self.pair.address()
    }

    /// Everything this wallet's scan and its change need besides `sk`: the view key, the decapsulation key and the change secret.
    pub fn pair_keys(&self) -> &PairKeys {
        &self.pair
    }

    /// Story 22.12: the root of the one-time keys of the blocks this wallet mines (see [`Keys::coinbase_root`]).
    pub fn coinbase_root_key(&self) -> &[u8; 32] {
        &self.coinbase_root
    }

    /// Story 22.12: the root of the one-time keys of the Foundation payments this wallet is handed (see [`Keys::foundation_root`]).
    pub fn foundation_root_key(&self) -> &[u8; 32] {
        &self.foundation_root
    }

    /// The network these keys are for.
    pub fn network(&self) -> Network {
        self.network
    }

    /// The spending key: for the circuit's witness and the nullifier. Never printed, never written outside the store.
    pub fn spend_key(&self) -> &Field {
        &self.sk
    }

    /// The incoming viewing key, for Story 3.2's scan.
    pub fn view_key(&self) -> &[u8; 32] {
        &self.ivk
    }
}

/// The BIP-39 seed (empty passphrase) of an entropy.
fn seed_of(entropy: &[u8]) -> Result<Zeroizing<[u8; 64]>, KeyError> {
    let m = Mnemonic::from_entropy_in(Language::English, entropy).map_err(|e| KeyError::BadSeed(e.to_string()))?;
    Ok(Zeroizing::new(m.to_seed("")))
}

/// Story 22.12: `HMAC-SHA512(label, entropy)[0..32]`; the entropy must be one BIP-39 takes (16 to 32 bytes), as every other derivation here requires.
fn root_of(label: &[u8], entropy: &[u8]) -> Result<Zeroizing<[u8; 32]>, KeyError> {
    Mnemonic::from_entropy_in(Language::English, entropy).map_err(|e| KeyError::BadSeed(e.to_string()))?;
    let mut m = mac(label, entropy);
    let mut out = Zeroizing::new([0u8; 32]);
    out.copy_from_slice(&m[..32]);
    m.zeroize();
    Ok(out)
}

/// Story 22.12: `HMAC-SHA512(label, root || index)[0..31]` as a 248-bit big-endian field element; a zero key is refused.
fn one_time_secret(label: &[u8], root: &[u8; 32], index: &[u8]) -> Result<Zeroizing<Field>, KeyError> {
    let mut msg = Zeroizing::new(Vec::with_capacity(32 + index.len()));
    msg.extend_from_slice(root);
    msg.extend_from_slice(index);
    let mut s = mac(label, &msg);
    let mut sk = Zeroizing::new([0u8; 32]);
    sk[1..].copy_from_slice(&s[..31]);
    s.zeroize();
    if sk.iter().all(|b| *b == 0) {
        return Err(KeyError::DegenerateKey);
    }
    Ok(sk)
}

fn mac(label: &[u8], seed: &[u8]) -> [u8; 64] {
    let mut m = <Hmac<Sha512> as Mac>::new_from_slice(label).expect("hmac takes any key length");
    m.update(seed);
    m.finalize().into_bytes().into()
}
