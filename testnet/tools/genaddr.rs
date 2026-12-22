// Story 4.1: prints AGC localnet addresses for the private testnet's miners. Throwaway, and NOT part of
// AGC: the keys are public constants ([n; 31] then 0) so anyone can rebuild the same addresses. Localnet coins have
// no value. Run from a scratch copy in the node workspace, never committed there:
//   cp testnet/tools/genaddr.rs node/applications/agc_node/examples/genaddr.rs
//   (cd node && env $(. ../testnet/scripts/lib.sh && cargo_env) cargo run --release -p agc_node --no-default-features --example genaddr -- 12)
//   rm node/applications/agc_node/examples/genaddr.rs
// (Story 2.6x: this used to run inside minotari_merge_mining_proxy, which is no longer a workspace member.)
// (lib.sh's `cargo_env` supplies the LIBRARY_PATH for libsqlite3; the count, 12, is how many addresses lib.sh's MINER_ADDRS holds.
// Nothing checks them against this output: after a change here, compare the two by hand.)
use tari_common::configuration::Network;
use tari_common_types::{
    tari_address::TariAddress,
    types::{CompressedPublicKey, PrivateKey},
};
use tari_utilities::ByteArray;

fn main() {
    let count: u8 = match std::env::args().nth(1) {
        None => 4,
        Some(s) => s.parse().unwrap_or_else(|_| panic!("the count must be a number from 1 to 154, got '{s}'")),
    };
    // the spend scalars are i + 101 in one byte, so more than 154 addresses would wrap into duplicates
    assert!((1..=154).contains(&count), "the count must be from 1 to 154, got {count}");
    // A canonical Ristretto scalar needs a top byte below 0x10, hence the zeroed last byte.
    let scalar = |b: u8| {
        let mut bytes = [b; 32];
        bytes[31] = 0;
        PrivateKey::from_canonical_bytes(&bytes).unwrap()
    };
    for i in 0..count {
        let view = CompressedPublicKey::from_secret_key(&scalar(i + 1));
        let spend = CompressedPublicKey::from_secret_key(&scalar(i + 101));
        let address = TariAddress::new_dual_address_with_default_features(view, spend, Network::LocalNet).unwrap();
        println!("miner{} {}", i, address.to_base58());
    }
}
