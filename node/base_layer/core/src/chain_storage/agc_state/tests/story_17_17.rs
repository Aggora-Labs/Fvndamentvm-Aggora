// Copyright 2026. The AggoraCoin Project
//
// Story 17.17 (DR-15, H1-H5): the template reserves a margin for the header and refuses, before it builds, a real header longer than the
// declared one plus that margin. Node-local policy: no validity rule is touched.
//   cd node && CARGO_BUILD_JOBS=4 cargo test --no-default-features -p tari_core --lib -- template_header_margin
use super::*;
use crate::agc_service::{
    build_template,
    build_template_checked,
    AgcMempool,
    TemplateError,
    MAX_DECLARED_HEADER_BYTES,
    TEMPLATE_HEADER_MARGIN_BYTES,
};

const DECLARED: usize = 1_000;

/// A pool with far more payments than one block carries, on a fresh chain.
fn full_pool() -> (AgcChainState<ModelCheck>, AgcMempool<ModelCheck>, CoinbaseOutput) {
    let (x, _y, _) = two_states_sharing(4);
    let root = root_now(&x);
    let mut pool = AgcMempool::new(ModelCheck::default());
    for i in 1..=120u64 {
        pool.submit(payment(i, root), &x).unwrap();
    }
    (x, pool, CoinbaseOutput::new(small(700), tag(700)).unwrap())
}

#[test]
fn template_header_margin() {
    let (mut x, pool, cb) = full_pool();
    let cap = x.max_block_bytes().unwrap();

    // H1: real == declared on a full template builds, as before.
    let t = build_template_checked(&pool, &mut x, &cb, DECLARED, DECLARED).expect("H1");
    assert!(!t.payments.is_empty());
    let cap_hit = (t.payments.len() as u128) < 120;
    assert!(cap_hit, "the template is FULL: the cap or the rational rule, not the pool, ended the selection");

    // H2: real longer than declared by the whole margin: builds, and the block fits: its fee weight under the cap (Story 17.18: no header is
    // in it), and the whole block, with that real header, under the absolute ceiling.
    let t = build_template_checked(&pool, &mut x, &cb, DECLARED, DECLARED + TEMPLATE_HEADER_MARGIN_BYTES).expect("H2");
    let body = AgcBlockBody { coinbase: Some(cb), payments: t.payments.clone(), ..Default::default() };
    let fee_weight = body.encoded_len(0).unwrap() as u128;
    assert!(fee_weight <= cap, "{fee_weight} B over the cap {cap} B");
    assert!((DECLARED + TEMPLATE_HEADER_MARGIN_BYTES) as u128 + fee_weight <= phase1_math::BLOCK_CEILING_BYTES);

    // Story 17.18: the declared header changes nothing below the ceiling: the same selection and the same coinbase whatever is declared.
    let declared_only = build_template(&pool, &mut x, &cb, DECLARED).unwrap();
    let longest = build_template(&pool, &mut x, &cb, MAX_DECLARED_HEADER_BYTES).unwrap();
    assert_eq!(declared_only.payments.len(), longest.payments.len());
    assert_eq!(declared_only.preview.coinbase_amount, longest.preview.coinbase_amount);

    // H3: one byte past the margin is refused BEFORE building, naming both lengths.
    let real = DECLARED + TEMPLATE_HEADER_MARGIN_BYTES + 1;
    match build_template_checked(&pool, &mut x, &cb, DECLARED, real) {
        Err(TemplateError::HeaderLongerThanDeclared { declared, real: r, margin }) => {
            assert_eq!((declared, r, margin), (DECLARED, real, TEMPLATE_HEADER_MARGIN_BYTES));
        },
        other => panic!("H3: {other:?}"),
    }

    // H4: zero, and above the largest header plus the margin, are refused in the same family, on both entry points.
    for bad in [0, MAX_DECLARED_HEADER_BYTES + 1] {
        assert!(matches!(build_template(&pool, &mut x, &cb, bad), Err(TemplateError::HeaderDeclarationRefused { declared, .. }) if declared == bad));
        assert!(matches!(build_template_checked(&pool, &mut x, &cb, bad, bad), Err(TemplateError::HeaderDeclarationRefused { .. })));
    }

    // Boundaries of the accepting side: a declaration of 1 and of exactly the largest are accepted by the check.
    assert!(crate::agc_service::check_header_lengths(1, None).is_ok());
    assert!(crate::agc_service::check_header_lengths(MAX_DECLARED_HEADER_BYTES, Some(MAX_DECLARED_HEADER_BYTES)).is_ok());
    assert!(crate::agc_service::check_header_lengths(usize::MAX, Some(usize::MAX)).is_err(), "no overflow on a huge declaration");

    // H5: an empty mempool is unchanged.
    let empty = AgcMempool::new(ModelCheck::default());
    assert!(build_template_checked(&empty, &mut x, &cb, DECLARED, DECLARED).unwrap().payments.is_empty());
}
