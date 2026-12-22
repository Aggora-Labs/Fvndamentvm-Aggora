use tari_common::configuration::Network;
use tari_common_types::{tari_address::TariAddress, types::{CompressedPublicKey, PrivateKey}};
use tari_utilities::ByteArray;
fn main() {
    let v = CompressedPublicKey::from_secret_key(&PrivateKey::from_canonical_bytes(&[7u8; 32]).unwrap());
    let s = CompressedPublicKey::from_secret_key(&PrivateKey::from_canonical_bytes(&[9u8; 32]).unwrap());
    let a = TariAddress::new_dual_address_with_default_features(v, s, Network::LocalNet).unwrap();
    println!("{}", a.to_base58());
}
