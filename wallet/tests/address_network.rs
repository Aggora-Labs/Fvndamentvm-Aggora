//! Story 17.22 (D-829 A7): an address names its network. One test per directed pair of networks, the positive controls, the round trip, the unknown version
//! and the checksum covering the version byte. Run: `cargo test --release --test address_network` (from `wallet/`).
use agc_constants::Network::{self, LocalNet, MainNet, TestNet};
use wallet::hash::Hasher;
use wallet::keys::{address_version, network_name, network_of_version, KeyError, Keys};
use wallet::pair::{PairAddress, PAIR_ADDRESS_LEN};

const ALL: [Network; 3] = [MainNet, TestNet, LocalNet];

fn addr() -> PairAddress {
    let mut h = Hasher::new().unwrap();
    let entropy: Vec<u8> = (0u8..32).collect();
    Keys::from_entropy(&entropy, MainNet, &mut h).unwrap().pair_address().clone()
}

fn refused(a: Network, b: Network) {
    let text = addr().to_text(a);
    match PairAddress::from_text_for(&text, b) {
        Err(KeyError::WrongNetwork { address, wallet }) => {
            assert_eq!((address, wallet), (a, b));
            let m = KeyError::WrongNetwork { address, wallet }.to_string();
            assert!(m.contains(network_name(a)) && m.contains(network_name(b)) && m.contains("Nothing was spent"), "{m}");
        },
        other => panic!("{a:?} address on a {b:?} wallet: {other:?}"),
    }
}

#[test]
fn wrong_network_mainnet_address_on_testnet_wallet() { refused(MainNet, TestNet) }
#[test]
fn wrong_network_mainnet_address_on_localnet_wallet() { refused(MainNet, LocalNet) }
#[test]
fn wrong_network_testnet_address_on_mainnet_wallet() { refused(TestNet, MainNet) }
#[test]
fn wrong_network_testnet_address_on_localnet_wallet() { refused(TestNet, LocalNet) }
#[test]
fn wrong_network_localnet_address_on_mainnet_wallet() { refused(LocalNet, MainNet) }
#[test]
fn wrong_network_localnet_address_on_testnet_wallet() { refused(LocalNet, TestNet) }

#[test]
fn address_network_own_network_is_accepted_and_round_trips() {
    let a = addr();
    let mut texts = Vec::new();
    for n in ALL {
        let t = a.to_text(n);
        assert_eq!(PairAddress::from_text_for(&t, n).unwrap(), a.clone());
        assert_eq!(PairAddress::from_text(&t).unwrap(), (a.clone(), n));
        texts.push(t);
    }
    texts.sort();
    texts.dedup();
    assert_eq!(texts.len(), 3, "three networks, three texts");
}

#[test]
fn address_network_version_bytes_are_one_two_three_and_invert() {
    assert_eq!([MainNet, TestNet, LocalNet].map(address_version), [1, 2, 3]);
    for n in ALL {
        assert_eq!(network_of_version(address_version(n)), Some(n));
    }
    for v in std::iter::once(0u8).chain(4..=255) {
        assert_eq!(network_of_version(v), None);
    }
}

/// Builds a well-checksummed address text with an arbitrary version byte.
fn with_version(v: u8, flip_only: bool) -> String {
    use sha2::{Digest, Sha256};
    let a = addr();
    let mut b = bs58::decode(a.to_text(MainNet)).into_vec().unwrap();
    b[0] = v;
    if !flip_only {
        let body = PAIR_ADDRESS_LEN - 4;
        let d = Sha256::digest(Sha256::digest(&b[..body]));
        b[body..].copy_from_slice(&d[..4]);
    }
    bs58::encode(b).into_string()
}

#[test]
fn address_network_unknown_version_is_refused() {
    for v in std::iter::once(0u8).chain(4..=255) {
        let e = PairAddress::from_text(&with_version(v, false)).unwrap_err().to_string();
        assert!(e.contains("unknown version"), "{v}: {e}");
    }
}

#[test]
fn address_network_the_checksum_covers_the_version_byte() {
    for v in [2u8, 3] {
        let e = PairAddress::from_text(&with_version(v, true)).unwrap_err().to_string();
        assert!(e.contains("checksum mismatch"), "{v}: {e}");
    }
}

#[test]
fn address_network_an_old_version_one_address_is_a_mainnet_address() {
    let t = with_version(1, false);
    assert_eq!(PairAddress::from_text(&t).unwrap().1, MainNet);
    assert!(PairAddress::from_text_for(&t, MainNet).is_ok());
    assert!(matches!(PairAddress::from_text_for(&t, TestNet), Err(KeyError::WrongNetwork { .. })));
}

#[test]
fn address_network_an_old_69_byte_address_is_refused_by_length() {
    // The address of the D-234 format (version, pk, pk_d, checksum: 69 bytes) has no encapsulation key; the pair-key format needs one (D-848).
    use sha2::{Digest, Sha256};
    let a = addr();
    let mut b = vec![address_version(MainNet)];
    b.extend_from_slice(&a.pk);
    b.extend_from_slice(&a.pk_d);
    let d = Sha256::digest(Sha256::digest(&b));
    b.extend_from_slice(&d[..4]);
    assert_eq!(b.len(), 69);
    let e = PairAddress::from_text(&bs58::encode(b).into_string()).unwrap_err().to_string();
    assert!(e.contains("wrong length"), "{e}");
}
