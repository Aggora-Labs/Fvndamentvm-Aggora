//! The vector generator's own tests: it is the one place the Go side trusts, so it is checked against known answers, not against itself.
//! (The statement's own tests are in `cases.rs`, the k tree's in `kroot.rs`.)
use super::*;

#[test]
fn readme_known_answers_hold() {
    // circuits/plonk/REGISTRY.md section 4: the roles the circuits take over unchanged (the nullifier's and the digest's known answers moved with
    // the new statement: REGISTRY.md section 9, tested in `cases.rs`)
    let hex = |x: &BigUint| format!("{:064x}", x);
    assert_eq!(hex(&h_pk(&u(1))), "203af5eb93c957e7cf1129b92ab72675ae26a8ea46e9918dfd5ddf943c42ac5c");
    assert_eq!(hex(&h_note(&u(2), &u(3), &u(4), &u(5))), "19def547cd150a0baf905cb566ac50bd4e48b855b7472afd07544a68544de0f7");
    assert_eq!(hex(&h_node(&u(6), &u(7))), "2db4a350d1ff19e553018f4cd5018fb77175f7d4350b5caeb200c73e412e13b7");
}

#[test]
fn the_tree_conventions_hold() {
    let hex = |x: &BigUint| format!("{:064x}", x);
    let path: Vec<BigUint> = (0..DEPTH as u128).map(|i| u(1000 + i)).collect();
    assert_eq!(hex(&up(&u(42), &u(12345), &path)), "22d08c9aeb293f97ce3805429b51eb43d6d1ecf8045dd42866f7e5411b16c4c8");
    let mut z = u(0);
    for i in 0..DEPTH {
        z = h_node(&z, &z);
        if i == 0 {
            assert_eq!(hex(&z), "0acac2fdb94b081e2a3363a8260437b62665ebc2f9fd15d59adf9ddb576ec384");
        }
    }
    assert_eq!(hex(&z), "1076d36ba8a290516df3cf0a61632241b6dfb9bd5d236190f113791104f5cfba");
}

#[test]
fn the_worked_example_owes_58377194() {
    assert_eq!(owed_honest(&u(COIN), &u(k_of(12))), u(58_377_194));
    assert_eq!(k_of(0), 1u128 << 64, "k(0) = 2^64: nothing owed");
}

#[test]
fn json_strings_are_escaped() {
    assert_eq!(esc("a\"b\\c\nd\u{1}"), "a\\\"b\\\\c\\nd\\u0001");
}
