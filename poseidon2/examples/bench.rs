fn main() {
    let t = std::time::Instant::now();
    let mut acc = [0u8; 32];
    acc[31] = 1;
    let mut two = [0u8; 32];
    two[31] = 2;
    let mut tag = [0u8; 32];
    tag[31] = 3;
    for _ in 0..400_000 {
        acc = agc_poseidon2::hash(&[tag, acc, two]).unwrap();
    }
    println!("400,000 hashes: {:?} ({})", t.elapsed(), acc[31]);
}
