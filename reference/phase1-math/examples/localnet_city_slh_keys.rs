//! Story 23.3 (D-844): the SLH-DSA halves of the LocalNet city keys, `Resources/city-signing-keys-localnet.bin`'s bytes 32..64 of each row.
//!
//!     cargo run --release --example localnet_city_slh_keys -- <out_file>
//!
//! City `i`'s SLH-DSA-SHA2-128s key generation takes `SK.seed || SK.prf || PK.seed` (16 bytes each, FIPS 205 Algorithm 18) from the first 48 bytes of
//! `SHA-512("AGC/v1/localnet-city-slh" || i as u32 little-endian)`. The seed material is PUBLISHED on purpose: anyone can sign as a LocalNet city.
//! The output is the 28,414 public halves, 32 bytes each (`PK.seed || PK.root`), in roster order. `Resources/build_localnet_city_keys.py` runs this
//! program and joins each half to its Ed25519 half; `phase1-math` has no SLH-DSA implementation at run time (D-60), so this is an example, using
//! the dev-dependency `slh-dsa` `=0.2.0`. Deterministic; threads only split the cities, never the arithmetic.
//! ⚠️ The same derivation is `agc_node`'s `authority_sig::hybrid_public_of` (a test pins that the two agree). `[CANDIDATE]`; nothing clears I-9.
use sha2::{Digest, Sha512};
use slh_dsa::{Sha2_128s, SigningKey, VerifyingKey};

const CITY_COUNT: usize = 28_414;
const LABEL: &[u8] = b"AGC/v1/localnet-city-slh";

fn seed48(i: u32) -> [u8; 48] {
    let digest = Sha512::new().chain_update(LABEL).chain_update(i.to_le_bytes()).finalize();
    digest[..48].try_into().expect("SHA-512 gives 64 bytes")
}

fn slh_public(i: u32) -> [u8; 32] {
    let s = seed48(i);
    let sk = SigningKey::<Sha2_128s>::slh_keygen_internal(&s[..16], &s[16..32], &s[32..]);
    let pk: &VerifyingKey<Sha2_128s> = sk.as_ref();
    pk.to_bytes().as_slice().try_into().expect("an SLH-DSA-SHA2-128s public key is 32 bytes")
}

fn main() {
    let out = std::env::args().nth(1).expect("usage: localnet_city_slh_keys <out_file>");
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
    let started = std::time::Instant::now();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let rows: Vec<std::sync::Mutex<[u8; 32]>> = (0..CITY_COUNT).map(|_| std::sync::Mutex::new([0u8; 32])).collect();
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if i >= CITY_COUNT {
                    break;
                }
                *rows[i].lock().expect("no panic holds this lock") = slh_public(i as u32);
            });
        }
    });
    let mut blob = Vec::with_capacity(CITY_COUNT * 32);
    for row in &rows {
        blob.extend_from_slice(&*row.lock().expect("no panic holds this lock"));
    }
    std::fs::write(&out, &blob).expect("write the output file");
    eprintln!("wrote {} bytes for {CITY_COUNT} cities on {threads} threads in {:.1?}", blob.len(), started.elapsed());
}
