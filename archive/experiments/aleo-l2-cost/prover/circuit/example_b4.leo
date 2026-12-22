// L2 batch prover benchmark: ONE transition proves B private payments.
// Per payment: ownership (sk -> pk), input note commitment, Merkle membership at depth 32,
// nullifier, demurrage owed from a public k (D-6), value conservation, two output notes.
// NOT the AGC design. A cost probe shaped like a note-based private payment.
const SCALE: u128 = 18446744073709551616u128;
struct Payment {
    sk: field, v_in: u64, r_in: field, stamp: u32,
    path: [field; 32], index: u32,
    k: u128, to_pk: field, v_out: u64, r_out: field, r_chg: field,
}
struct Pub { root: field, nullifier: field, c_out: field, c_chg: field, owed: u64 }
program l2_batch_b4.aleo {
    @noupgrade
    constructor() {}
    fn prove_batch(batch: [Payment; 4]) -> [Pub; 4] {
        let out: [Pub; 4] = [Pub { root: 0field, nullifier: 0field, c_out: 0field, c_chg: 0field, owed: 0u64 }; 4];
        for j: u32 in 0u32..4u32 {
            let p: Payment = batch[j];
            let pk: field = Poseidon2::hash_to_field(p.sk);
            let c_in: field = Poseidon4::hash_to_field([pk, p.v_in as field, p.r_in, p.stamp as field]);
            let cur: field = c_in;
            for i: u32 in 0u32..32u32 {
                let bit: bool = ((p.index >> i) & 1u32) == 1u32;
                let l: field = bit ? p.path[i] : cur;
                let r: field = bit ? cur : p.path[i];
                cur = Poseidon2::hash_to_field([l, r]);
            }
            let nul: field = Poseidon2::hash_to_field([p.sk, c_in]);
            let a: u128 = p.v_in as u128;
            let owed: u128 = (a * (SCALE - p.k) + SCALE - 1u128) / SCALE;
            let chg: u128 = a - owed - (p.v_out as u128);
            let c_out: field = Poseidon4::hash_to_field([p.to_pk, p.v_out as field, p.r_out, 0field]);
            let c_chg: field = Poseidon4::hash_to_field([pk, chg as field, p.r_chg, 0field]);
            out[j] = Pub { root: cur, nullifier: nul, c_out: c_out, c_chg: c_chg, owed: owed as u64 };
        }
        return out;
    }
}
