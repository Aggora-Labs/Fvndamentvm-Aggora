program l2_unit.aleo {
    @noupgrade
    constructor() {}
    // One Merkle-path-shaped unit of work: 32 Poseidon2 hashes.
    fn work(seed: field) -> field {
        let cur: field = seed;
        for i: u32 in 0u32..32u32 { cur = Poseidon2::hash_to_field([cur, i as field]); }
        return cur;
    }
}
