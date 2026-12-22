//! Story 17.12, Jean's attack on the tests (testnet/results/story-17-12/jean.md, F2): the city input of the sync check. A squat that copies the victim's public code and expiry and holds a LEAKED k1 (the first release publishes k2, so k1 = link(k2)) is refused only because its city differs.
use phase1_math::*;
fn toy(inputs: &[[u8; 32]]) -> Result<[u8; 32], ()> {
    let mut out = [0u8; 32];
    for (lane, o) in out.iter_mut().enumerate() {
        let mut h: u64 = 0xcbf29ce484222325 ^ lane as u64;
        for i in inputs.iter().flatten() {
            h = (h ^ *i as u64).wrapping_mul(0x100000001b3);
        }
        *o = (h >> 40) as u8;
    }
    out[0] &= 0x1f;
    Ok(out)
}
struct Yes;
impl SignatureScheme<[u8; 32]> for Yes {
    fn verify(_: &[u8; 32], _: &[u8], _: &[u8]) -> bool { true }
}
const GEN: [u8; 32] = [0x11; 32];

/// The squat has the victim's code and expiry (both public on chain) and a leaked k1 (signature checks pass): only the city in the sync check refuses it.
#[test]
fn award_identity_a_squat_with_the_victims_code_and_a_leaked_k1_cannot_sync() {
    let (code, k1) = ([0x0C; 32], [9u8; 32]);
    let c_victim = award_commitment(toy, &code, &k1, 18, 0).unwrap();
    let squat = AwardTerms { code, city: 1, total: COIN, schedule: vec![10_000], commitment: c_victim, expiry_epoch: 18 };
    let award = Award::new(COIN, 18);
    let e = check_sync::<(), Yes>(toy, &squat, &award, &ChainState::default(), &k1, &[5; 32], &[0; 64], 12, &GEN);
    assert!(matches!(e, Err(m) if m.contains("does not equal C")), "{e:?}");
}
