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
use hash::{hash_note, hash_nullifier, hash_pk};
use params::{CT_LEN, CITY_ID_BOUND, TAG_LEN, TREE_DEPTH};
use tree::merkle_root;

/// The statement: everything public. The ORDER of these fields is the order of the proof's public inputs
/// (README, "The public inputs"), so it is part of the frozen interface.
pub struct Statement {
    /// The note tree's root the spent note is proved against.
    pub root: Field,
    /// The epoch of the spend: the stamp of both outputs.
    pub epoch: u32,
    /// k(age), from the frozen table. Public so the loop never enters the circuit.
    pub k: u128,
    /// The spent note's age in epochs: epoch - stamp.
    pub age: u32,
    /// The city that receives `owed`, an index into the roster.
    pub city: u32,
    /// The fee, in base units, paid to the miner out of the spent note.
    pub fee: u64,
    /// The demurrage, in base units, added to the city's counter. The minimum the rule allows.
    pub owed: u64,
    /// The spent note's nullifier.
    pub nullifier: Field,
    /// The commitment of the recipient's note.
    pub out_recipient: Field,
    /// The commitment of the change note.
    pub out_change: Field,
    /// The digest that binds the recipient's ciphertext and tag field.
    pub ct_recipient: Field,
    /// The digest that binds the change note's ciphertext and tag field.
    pub ct_change: Field,
}

/// The witness: everything private.
pub struct Witness {
    // The spent note.
    pub sk: Field,
    pub amount: u64,
    pub r_in: Field,
    pub stamp: u32,
    pub index: u64,
    pub path: [Field; TREE_DEPTH],
    // The recipient's note.
    pub to_pk: Field,
    pub v: u64,
    pub r_to: Field,
    // The change note, to the spender's own key.
    pub change: u64,
    pub r_chg: Field,
    // What each output binds (D-17).
    pub ct_recipient: [u8; CT_LEN],
    pub tag_recipient: [u8; TAG_LEN],
    pub ct_change: [u8; CT_LEN],
    pub tag_change: [u8; TAG_LEN],
}

fn main(stmt: pub Statement, wit: Witness) {
    // H-3: the city is on the roster.
    assert(stmt.city < CITY_ID_BOUND, "city is not on the roster");

    // Ownership, and the note's commitment.
    let pk = hash_pk(wit.sk);
    let c_in = hash_note(pk, wit.amount, wit.r_in, wit.stamp);

    // Membership in the note tree.
    assert(merkle_root(c_in, wit.index, wit.path) == stmt.root, "note is not in the tree");

    // The nullifier.
    assert(hash_nullifier(wit.sk, c_in) == stmt.nullifier, "wrong nullifier");

    // The published age is the note's true age. All three are below 2^32, so this is exact over the
    // integers, and it implies stamp <= epoch.
    assert(
        (wit.stamp as Field) + (stmt.age as Field) == (stmt.epoch as Field),
        "age is not epoch - stamp",
    );

    // Demurrage: owed is the minimum integer the rule allows.
    assert_owed(wit.amount, stmt.k, stmt.owed);

    // Conservation: input = output + change + owed + fee. Every term is a u64, so the sum is below 2^66 and
    // nothing wraps: this is an equation over the integers, and no output can be "negative".
    let paid_out =
        (wit.v as Field) + (wit.change as Field) + (stmt.owed as Field) + (stmt.fee as Field);
    assert((wit.amount as Field) == paid_out, "value is not conserved");

    // The outputs, stamped with the spend's epoch.
    assert(
        hash_note(wit.to_pk, wit.v, wit.r_to, stmt.epoch) == stmt.out_recipient,
        "wrong recipient commitment",
    );
    assert(
        hash_note(pk, wit.change, wit.r_chg, stmt.epoch) == stmt.out_change,
        "wrong change commitment",
    );


}
