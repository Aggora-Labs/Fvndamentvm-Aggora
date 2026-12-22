//! Keys that cannot be the identity or zero: the shared secret of a degenerate exchange is a fixed value (the identity's x-coordinate),
//! which is no secret at all, so the types refuse to hold one and `shared_secret_x` is fallible instead of defaulting to zero.

use ark_ec::{AffineRepr, CurveGroup};
use ark_ff::Zero;
use ark_grumpkin::{Affine, Fq, Fr as Scalar, Projective};
use note_encryption::block::{other_addresses, wallet};
use note_encryption::*;
use zcash_note_encryption::Domain;

#[test]
fn the_identity_and_an_off_curve_pair_are_not_points() {
    assert!(Point::new(Affine::zero()).is_none(), "the identity");
    // (1, 1): 1^2 = 1 but 1^3 - 17 = -16, so it is not on y^2 = x^3 - 17.
    assert!(Point::new(Affine::new_unchecked(Fq::from(1u64), Fq::from(1u64))).is_none(), "off the curve");
    assert!(Point::new(Affine::generator()).is_some());
}

#[test]
fn a_zero_ivk_is_refused_and_a_nonzero_one_is_accepted() {
    assert!(Ivk::new(Scalar::zero(), [0; 32]).is_none(), "ivk = 0 would make pk_d the identity and every secret the same");
    let one = Ivk::new(Scalar::from(1u64), [7; 32]).expect("ivk = 1 is a key");
    assert_eq!(*one.address().pk_d.get(), Affine::generator());
    assert!(Ivk::from_sk(&[9; 32]).is_some());
}

#[test]
fn the_identity_has_no_shared_secret_and_a_real_point_has_a_nonzero_one() {
    assert_eq!(shared_secret_x(&Affine::zero()), None, "the identity has no x-coordinate to use as a secret");
    let s = shared_secret_x(&Affine::generator()).expect("a real point");
    assert_ne!(s, [0u8; 32], "and it is not the all-zero value a defaulted x would give");
}

#[test]
fn an_address_cannot_hold_an_identity_key_so_encrypt_cannot_be_asked_to_use_one() {
    // `Address::pk_d` is a `Point`, and the only constructor of a `Point` refuses the identity: there is no value to pass
    // to `encrypt` that would make the ECDH degenerate. (`Address { pk_d: <identity> }` does not compile.)
    for a in other_addresses(8) {
        assert!(!a.pk_d.get().is_zero());
    }
    assert!(Point::new(Projective::zero().into_affine()).is_none());
}

#[test]
fn the_ephemeral_secret_is_never_zero_and_derive_esk_never_returns_none() {
    assert!(Esk::new(Scalar::zero()).is_none());
    assert!(Esk::new(Scalar::from(1u64)).is_some());
    // `None` from derive_esk would make the crate skip its ZIP 212 check (it reads None as "a note from before ZIP 212").
    let to = wallet("keys", 0).address();
    for i in 0..50u8 {
        let n = Note { to: to.clone(), value: 0, rseed: [i; 32], epoch: 0 };
        let esk = AgcDomain::derive_esk(&n).expect("never None: it must not skip the ZIP 212 check");
        assert!(!esk.scalar().is_zero());
    }
}

#[test]
fn sender_and_recipient_agree_on_a_secret_that_is_not_the_fixed_one() {
    for i in 0..10u64 {
        let ivk = wallet("agree", i);
        let note = Note { to: ivk.address(), value: i, rseed: [i as u8 + 1; 32], epoch: 0 };
        let esk = AgcDomain::derive_esk(&note).unwrap();
        let epk = AgcDomain::ka_derive_public(&note, &esk);
        let s_enc = AgcDomain::ka_agree_enc(&esk, &note.to.pk_d);
        let s_dec = AgcDomain::ka_agree_dec(&ivk, &epk);
        assert_eq!(s_enc, s_dec);
        assert_ne!(s_enc, [0u8; 32]);
        // different keys, different secrets
        let other = wallet("agree-other", i);
        assert_ne!(AgcDomain::ka_agree_dec(&other, &epk), s_dec);
    }
}
