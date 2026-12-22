//! Story 6.7a (D-921 (a)): the known answers of the city-key tool's derivation, checked here by a THIRD route: `fips205` (a second SLH-DSA implementation, not
//! the `slh-dsa` the node uses) and `ed25519-dalek`, from material this program hashes itself.
//!
//!     cargo run --release --example city_seed_slh_kat
//!
//! For the throwaway master `AGC-WORTHLESS-CITY-SEED-MASTER-1` (32 ASCII bytes), each network's tag pair (`AGC/v1/<network>-city-ed`, `AGC/v1/<network>-city-slh`) and cities 0, 1, 7103 and 28,413:
//! `ed_seed = SHA-512(tag_ed || master || i LE)[..32]`, `slh_material = SHA-512(tag_slh || master || i LE)[..48]` (`SK.seed || SK.prf || PK.seed`, FIPS 205
//! Algorithm 18). The pinned literals are the ones `node/scripts/city_seed_kat.py` prints (pure Python, `hashlib` and its own FIPS 205 and RFC 8032 code, no crate)
//! and the ones `agc_node`'s test `story_6_7a_the_derivation_known_answers_hold_for_both_tag_sets` holds. Three implementations, one answer. Exit status 1 on
//! the first difference. ⚠️ A published, worthless master. `[CANDIDATE]`; nothing clears I-9.
use ed25519_dalek::SigningKey;
use fips205::{
    slh_dsa_sha2_128s as second,
    traits::{KeyGen, SerDes},
};
use sha2::{Digest, Sha512};

const KNOWN: [(&str, u32, &str, &str, &str); 8] = [
    ("testnet", 0, "4e73442cc3afdd7a704cf21834f06919a369b9f51f340c61054519c6450c452545efa8e8505d7336acbcc3fa5c86e40866fcfbad0f141df05ad446d6978822940ff9a91338cd3757ffde48488161f3a1", "4e70f9dadf534b4e4cd0b56c8d49a060aa0d18b9113d45648ad41d01a6a82cef", "0ff9a91338cd3757ffde48488161f3a1722f4f34dc6828bfe21967bf97299ea1"),
    ("testnet", 1, "a4cec0ad9e4320a7c44e3a5ac9b75356c0ce1fde2e68360e3bf6809f8bc05d05c7c2e647b574f84dde28723cb43a7459f16960a7375a74595317a1fa208cfe3c7375143f12d5c18dda6de86ac7cef840", "987f24686b3341f1446c530726c9e8604655ccf804d02fcf35c5590f69e6ea37", "7375143f12d5c18dda6de86ac7cef840d839f55e0921ea87e888c1f3bc43a2f2"),
    ("testnet", 7103, "4dfa321172e311e05f41463a3e51217c936c3b865f61953dcec06dae533294fd421d3c0bddbe7854234cdaf589afa025aab714825a805d35deeb387b18fd549733e70190d4c0119a2fcf6c2c9613acf8", "20a250e3bc00b43e05f6cb39ad7d4211e26180842de3dad75f73d17912979085", "33e70190d4c0119a2fcf6c2c9613acf80e08c0a4296f0bbd8f9340292e144d95"),
    ("testnet", 28413, "412c7bdb18b20dbad593a42b3796e63e297dd5ad2455305b30d4d9244235d42398fce5eb1e5b4e500c89d97331deffc6823c52902180c6e3e2ea168d86f71e7b47bbf5783c8f82cf3b5bd086d079a420", "728b522f1359dd76c6102242f26d2dbf17e53c063299aa3287c1170caf05b003", "47bbf5783c8f82cf3b5bd086d079a4203d29af6705dc273cd06349123505f1e3"),
    ("mainnet", 0, "e1a19f7c753fbc77262d6521fda47dd13dfd6baff9a633c92cc6467f94890082b94ed2a19f3f9fde763b61ed63a278b006113b76c1f755a02c232d939844c3e6dca4564af7bac5732c6c872122c106a3", "516afba416449ff3199b8a37a103082d498a772351161bf6c163a5f1d5f76ad4", "dca4564af7bac5732c6c872122c106a30166b7975fa5c2651497597583ec62ef"),
    ("mainnet", 1, "cd428c9ad075995cae95e1d2d3cdf473a72af936617848d4b67b6d21b3aacfd58ee6b1d0fbd0e010f6a91765c3fef4c686f29711856f7034dd6103be74a17556c94c6cd6da9c14e5a6fd790d45aad8d6", "4177903ed313a34c65605aded9bab536c55992b35ac88bf5e323620fd714a764", "c94c6cd6da9c14e5a6fd790d45aad8d6188dbee7ae5bab99dccf2383be7b63aa"),
    ("mainnet", 7103, "ffa5418aff085676ab52644cae48ac6133c85aeb8996c4463468928216c75d52d08e67aef8136425258e28b1dbb17354c80f7a4aa5757af436aca1db86a3215987f4e958f02f28dbbba97e8079acef5c", "000adc017d251435f5af02c400b6a61d287a539d98a7c2e2375d1e5f96d6c766", "87f4e958f02f28dbbba97e8079acef5c014b661530a2a256a6f589b8127bc93f"),
    ("mainnet", 28413, "315ec29771713f3779c9193ecccfbc14647d859f870ceaaabe5d5875260ba3c5deb3c4faea5c069ee6d1cb5d25b0c739468d3dfa79695a15c85be93e69eabf330e2350c59b827962f2f5d014a4945cbd", "2fee2926e4aeb7f7f36b94398253f2f2b51a62fba9f8f567343726b4b8b559c8", "0e2350c59b827962f2f5d014a4945cbdca0ca0536ee4f0fc4175cd5fdf55cf68"),
];

fn hash(tag: &str, city: u32) -> [u8; 64] {
    let digest = Sha512::new().chain_update(tag.as_bytes()).chain_update(*b"AGC-WORTHLESS-CITY-SEED-MASTER-1").chain_update(city.to_le_bytes()).finalize();
    digest.as_slice().try_into().expect("SHA-512 gives 64 bytes")
}

fn main() {
    for (network, city, material, ed_public, slh_public) in KNOWN {
        let ed = hash(&format!("AGC/v1/{network}-city-ed"), city);
        let slh = hash(&format!("AGC/v1/{network}-city-slh"), city);
        let ed_seed: [u8; 32] = ed[..32].try_into().expect("32 bytes");
        let got_material = format!("{}{}", hex(&ed_seed), hex(&slh[..48]));
        let got_ed = hex(SigningKey::from_bytes(&ed_seed).verifying_key().as_bytes());
        let part = |from: usize| -> [u8; 16] { slh[from..from + 16].try_into().expect("16 bytes") };
        let (pk, _sk) = second::KG::keygen_from_seed(&part(0), &part(16), &part(32));
        let got_slh = hex(&pk.into_bytes());
        for (what, got, want) in [("material", &got_material, material), ("Ed25519 half", &got_ed, ed_public), ("SLH-DSA half", &got_slh, slh_public)] {
            if got != want {
                eprintln!("DIFFERS: {network} city {city}, {what}: got {got}, pinned {want}");
                std::process::exit(1);
            }
        }
        println!("ok: {network} city {city}");
    }
    println!("ok: 8 known answers, three implementations");
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
