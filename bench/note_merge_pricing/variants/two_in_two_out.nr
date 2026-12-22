// AGC's payment circuit (Story 2.4): one private spend of one note into a recipient's note and a change note.
//
// It proves, for the note being spent:
//   - the spender owns it (the secret key opens the commitment) and it is in the note tree;
//   - its nullifier is the one published;
//   - `owed` is the minimum integer the demurrage rule allows for its amount, its age and the public `k`;
//   - value is conserved: input = output + change + owed + fee;
//   - the two output notes are the two commitments published, both stamped with the spend's epoch;
//   - each output's ciphertext and tag field hash to the digest published (D-17: a HASH is bound, the
//     encryption is NOT proved);
//   - the chosen city is on the roster.
// Every hash role has its own domain tag (H-1). README.md is the registry, the interface and the review brief.
//
// What the circuit does NOT check, and the node must (README "What the node must check"): that `root` is in
// the recent-root window, that `epoch` is the block's epoch, that `k` is the frozen table's entry for `age`,
// that `fee` meets the per-byte floor, that the nullifier is unspent, and that each ciphertext digest is
// the digest of the bytes the transaction carries.
mod demurrage;
mod hash;
mod params;
mod tags;
mod tree;


use demurrage::assert_owed;
use hash::{hash_ciphertext, hash_note, hash_nullifier, hash_pk};
use params::{CT_LEN, CITY_ID_BOUND, TAG_LEN, TREE_DEPTH};
use tree::merkle_root;


pub struct Statement {
    pub root: Field,
    pub epoch: u32,
    pub city: u32,
    pub fee: u64,
    pub k1: u128, pub age1: u32, pub owed1: u64, pub nullifier1: Field,
    pub k2: u128, pub age2: u32, pub owed2: u64, pub nullifier2: Field,
    pub out_recipient: Field,
    pub out_change: Field,
    pub ct_recipient: Field,
    pub ct_change: Field,
}

pub struct Input {
    pub real: bool,
    pub amount: u64,
    pub r_in: Field,
    pub stamp: u32,
    pub index: u64,
    pub path: [Field; TREE_DEPTH],
}

pub struct Witness {
    pub sk: Field,
    pub in1: Input,
    pub in2: Input,
    pub to_pk: Field,
    pub v: u64,
    pub r_to: Field,
    pub change: u64,
    pub r_chg: Field,
    pub ct_recipient: [u8; CT_LEN],
    pub tag_recipient: [u8; TAG_LEN],
    pub ct_change: [u8; CT_LEN],
    pub tag_change: [u8; TAG_LEN],
}

fn spend_input(sk: Field, pk: Field, i: Input, root: Field, epoch: u32, k: u128, age: u32, owed: u64, nf: Field) {
    let c_in = hash_note(pk, i.amount, i.r_in, i.stamp);
    // a padding input must carry no value and need not be in the tree
    assert(i.real | (i.amount == 0), "padding input carries value");
    assert((merkle_root(c_in, i.index, i.path) == root) | !i.real, "note is not in the tree");
    assert(hash_nullifier(sk, c_in) == nf, "wrong nullifier");
    assert((i.stamp as Field) + (age as Field) == (epoch as Field), "age is not epoch - stamp");
    assert_owed(i.amount, k, owed);
}

fn main(stmt: pub Statement, wit: Witness) {
    assert(stmt.city < CITY_ID_BOUND, "city is not on the roster");
    let pk = hash_pk(wit.sk);
    spend_input(wit.sk, pk, wit.in1, stmt.root, stmt.epoch, stmt.k1, stmt.age1, stmt.owed1, stmt.nullifier1);
    spend_input(wit.sk, pk, wit.in2, stmt.root, stmt.epoch, stmt.k2, stmt.age2, stmt.owed2, stmt.nullifier2);
    assert(stmt.nullifier1 != stmt.nullifier2, "same note twice");
    let total_in = (wit.in1.amount as Field) + (wit.in2.amount as Field);
    let paid_out = (wit.v as Field) + (wit.change as Field) + (stmt.owed1 as Field) + (stmt.owed2 as Field) + (stmt.fee as Field);
    assert(total_in == paid_out, "value is not conserved");
    assert(hash_note(wit.to_pk, wit.v, wit.r_to, stmt.epoch) == stmt.out_recipient, "wrong recipient commitment");
    assert(hash_note(pk, wit.change, wit.r_chg, stmt.epoch) == stmt.out_change, "wrong change commitment");
    assert(hash_ciphertext(wit.ct_recipient, wit.tag_recipient) == stmt.ct_recipient, "wrong recipient ciphertext digest");
    assert(hash_ciphertext(wit.ct_change, wit.tag_change) == stmt.ct_change, "wrong change ciphertext digest");
}
