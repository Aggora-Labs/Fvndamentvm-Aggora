// Copyright 2026. The AggoraCoin Project
//
// Story 13.1 (D-217 §4 item 2; Jawad's F-2, DW-351, DW-156 hasher half): **a tooling failure is never the block's fault.** The node's one
// Poseidon2 hasher WAS a long-lived `bb` child that nothing respawned; the tests that killed it (and checked that an honest block was not
// listed, that the node stopped once with 102, that a restore did not poison) are GONE with the child: ⭐ Story 14.3 moved hashing into the
// node's own process (`poseidon2/`), where it cannot die, and the removed tests are in `14-3-deleted-tests-register.md` with their reasons.
// What stays is what still has a cause: a refused non-canonical input is the block's fault and never the machine's (D-61); a hasher fault
// cannot become a block error by `?` (the F-2 absence); a restore that fails still poisons (D-62). (Story 14.8: the verifier's `bb` child, which the
// node's signal reached, is gone too.)
//   cd node && cargo test --release -p tari_core --lib story_13_1 -- --test-threads=1
use std::sync::Arc;

use super::*;
use crate::chain_storage::{
    agc_state::sidecar::poison_note_in,
    chain_model_driver::ChainModelFatal,
};

/// **The stop rule's evidence (D-61): a stranger-supplied value is refused BEFORE hashing, and the node does not exit.** A non-canonical
/// payee in a first sync, and a non-canonical `pk` in a coinbase, reach the real entry points; neither fires the signal, both are refused
/// as the block's fault, and the hasher still works afterwards.
#[test]
fn a_stranger_supplied_non_canonical_value_is_refused_before_hashing_and_the_node_does_not_exit() {
    let key = &signer().0;
    let dir = tempfile::tempdir().unwrap();
    let fatal = Arc::new(ChainModelFatal::new());
    let mut s = awardable(dir.path());
    s.set_fatal_signal(fatal.clone());
    arm(&mut s);
    let (award, k, c) = chained_award(&mut s, 11, 10 * COIN, key, 6);
    let a = build(&mut s, Build::new(Vec::new(), 77).with_items(vec![award], vec![]));
    s.apply_block(&a).unwrap();
    for bad in [[0xff; 32], crate::validation::payment::BN254_FR_MODULUS_BE] {
        let sb = stage_block(&mut s, vec![signed_sync(&crate::chain_storage::chain_binding::test_genesis(), c, &k[1], bad)], 78, true);
        let e = s.apply_block(&sb).expect_err("a non-canonical payee");
        assert!(is_item(&e, "stage action", "canonical") && e.is_the_blocks_fault(), "{e:?}");
    }
    // The primitive itself, and a coinbase `pk`: refused by name, before the pipe.
    let e = s.hasher.sponge(&[crate::validation::payment::BN254_FR_MODULUS_BE]).expect_err("D-61");
    assert!(matches!(e, crate::chain_storage::poseidon2::Poseidon2Error::NonCanonical { .. }), "{e:?}");
    let tag_field = tag(5);
    let bpe = s.blocks_per_epoch();
    let e = crate::blocks::agc_block::derive_coinbase_note(
        &mut s.hasher,
        &crate::validation::payment::BN254_FR_MODULUS_BE,
        &tag_field,
        1,
        10,
        bpe,
    )
    .expect_err("a non-canonical pk");
    assert!(matches!(e, crate::blocks::agc_block::NoteDeriveError::Block(AgcBlockError::CoinbaseNonCanonicalPk)), "{e:?}");

    assert!(fatal.reason().is_none(), "no stranger-supplied value fires the signal: {:?}", fatal.reason());
    assert!(s.hasher.sponge(&[from_u64(7)]).is_ok(), "the hasher is well");
    let ok = stage_block(&mut s, vec![signed_sync(&crate::chain_storage::chain_binding::test_genesis(), c, &k[1], [9; 32])], 78, false);
    s.apply_block(&ok).expect("a canonical payee binds");
    assert!(fatal.reason().is_none());
}

/// **Story 13.1 (F-2, DW-351), the compile-time half.** A hasher failure has a type of its own (`HasherFault`) and there is NO
/// `From<HasherFault> for AgcBlockError`, so a bare `?` from a hashing failure into a block error does not compile: every call site must
/// choose. This probes the absence of the impl (a `compile_fail` doctest would need the whole crate as a doctest dependency), with a
/// positive control so the probe cannot pass for the wrong reason: it sees the impls that DO exist.
#[test]
fn a_hasher_fault_cannot_become_a_block_error() {
    use std::marker::PhantomData;

    use crate::{blocks::agc_block::NoteDeriveError, chain_storage::poseidon2::{HasherFault, Poseidon2Error}};

    struct Probe<A, B>(PhantomData<(A, B)>);
    trait ConvertsByFrom {
        fn converts(&self) -> bool;
    }
    impl<A, B: From<A>> ConvertsByFrom for Probe<A, B> {
        fn converts(&self) -> bool {
            true
        }
    }
    trait Fallback {
        fn converts(&self) -> bool;
    }
    impl<T> Fallback for &T {
        fn converts(&self) -> bool {
            false
        }
    }
    macro_rules! converts {
        ($a:ty => $b:ty) => {
            (&Probe::<$a, $b>(PhantomData)).converts()
        };
    }

    // Controls: the probe sees an impl that exists.
    assert!(converts!(HasherFault => AgcStateError), "a hasher fault CAN become a machine fault");
    assert!(converts!(AgcBlockError => NoteDeriveError), "a block error CAN become a derivation error");
    assert!(converts!(HasherFault => NoteDeriveError));
    // The point: it cannot become a block error, from either of its spellings.
    assert!(!converts!(HasherFault => AgcBlockError), "F-2: a hasher fault must never convert into a block error");
    assert!(!converts!(Poseidon2Error => AgcBlockError), "F-2: nor must the hasher's raw error");
    assert!(!converts!(NoteDeriveError => AgcBlockError));
}

// Story 14.8: `the_state_gives_its_fatal_signal_to_the_payment_check` and `the_mempool_gives_its_fatal_signal_to_its_payment_check` (and their
// `SignalSpy`) are gone with their subject: the payment check's verifier is in-process, has no `bb` child to die and needs no node signal
// (deleted-tests register, `14-8-deleted-tests-register.md`).
/// **Review patch: a refused non-canonical input is a verdict on whoever supplied it, never this node's fault.** A release note whose payee
/// or `C` is not a field element is refused by the sponge's D-61 guard before hashing; it must stay the BLOCK's fault (RED before the patch:
/// every `Poseidon2Error` became `Hasher`, a machine fault). (Story 14.3: a refusal is now the only error a hasher has.)
#[test]
fn a_non_canonical_note_input_is_the_blocks_fault() {
    use crate::{
        blocks::agc_block::{derive_release_note, NoteDeriveError},
        chain_storage::poseidon2::{HasherFault, Poseidon2Error},
        validation::payment::BN254_FR_MODULUS_BE,
    };
    let dir = tempfile::tempdir().unwrap();
    let mut s = reopen(dir.path());
    let fatal = Arc::new(ChainModelFatal::new());
    s.set_fatal_signal(fatal.clone());
    for (c, payee) in [([1u8; 32], BN254_FR_MODULUS_BE), (BN254_FR_MODULUS_BE, from_u64(5)), ([0xff; 32], from_u64(5))] {
        let e = derive_release_note(&mut s.hasher, &c, 2500, &payee, 1_000, 3).expect_err("not canonical");
        assert!(matches!(e, NoteDeriveError::Block(_)), "a stranger's value is a verdict on the block: {e:?}");
        let st = AgcStateError::from(e);
        assert!(st.is_the_blocks_fault() && !st.is_this_nodes_fault(), "{st:?}");
    }
    // The same through the other door: a HasherFault that wraps a refusal.
    let st = AgcStateError::from(HasherFault(Poseidon2Error::NonCanonical { index: 1 }));
    assert!(st.is_the_blocks_fault() && !st.is_this_nodes_fault(), "{st:?}");
    assert!(fatal.reason().is_none(), "and none of it fired the signal");
    assert!(s.hasher.sponge(&[from_u64(7)]).is_ok());
}

// ---- Story 13.10 (D-226; Jawad's J13.1-1 and J13.1-2), what survives of it: the shared fork fixture -----------------------------------------------------------
//   cd node && cargo test --release -p tari_core --lib story_13_1 -- --test-threads=1

/// A durable state `x` and an independent builder `y`, sharing 6 blocks; `x` then holds an old 3-block branch and `y` a new one.
fn durable_fork(dir: &std::path::Path, fatal: &Arc<ChainModelFatal>) -> (AgcChainState<ModelCheck>, Vec<AgcBlock>, Vec<AgcBlock>) {
    let mut x = reopen(dir);
    x.set_fatal_signal(fatal.clone());
    x.apply_genesis().unwrap();
    let shared = extend(&mut x, 6, 10);
    let mut y = started(ModelCheck::default());
    for b in &shared {
        y.apply_block(b).unwrap();
    }
    let old = extend(&mut x, 3, 100);
    let new = extend(&mut y, 3, 200);
    (x, new, old)
}

/// **The control:** a restore that fails (here a storage fault in the restore's first batch) poisons, durably (D-62), and fires 115.
/// (Story 14.3: it used to say "only a dead hasher is exempt"; the exemption left with the dead hasher.)
#[test]
fn a_restore_that_fails_for_any_other_reason_still_poisons() {
    let dir = tempfile::tempdir().unwrap();
    let fatal = Arc::new(ChainModelFatal::new());
    let mut x = reopen(dir.path());
    x.set_fatal_signal(fatal.clone());
    x.apply_genesis().unwrap();
    let shared = extend(&mut x, 6, 10);
    let mut y = started(ModelCheck::default());
    for b in &shared {
        y.apply_block(b).unwrap();
    }
    let old = extend(&mut x, 3, 100);
    // The new branch's third block carries a payment `x` refuses, so the reorg is refused after it rewound and needs the restore.
    let mut new = extend(&mut y, 2, 200);
    let bad = payment(5, root_now(&y));
    new.push(build(&mut y, Build::new(vec![bad.clone()], 202)));
    x.validator.refuse = Some(bad.nullifier);
    // The reorg's own batches: 3 rewinds and 2 applies; the 6th batch is the restore's first rewind.
    x.inject_fault_in_batch(5, Some(0));
    x.hooks.skip_fork_choice = true;
    let e = x.reorg_or_restore(6, &new, &old).expect_err("the restore fails");
    x.hooks.skip_fork_choice = false;
    assert!(matches!(e, AgcStateError::RestoreFailed { .. }), "{e:?}");
    assert!(poison_note_in(dir.path()).unwrap().is_some(), "a failed restore still writes the durable marker");
    assert!(matches!(x.tip(), Err(AgcStateError::Poisoned(_))));
}

/// **Rule 3, the honest path:** with a live hasher the same reorg switches, fires no signal and writes no marker.
#[test]
fn an_honest_payment_still_verifies_after_the_fix() {
    let dir = tempfile::tempdir().unwrap();
    let fatal = Arc::new(ChainModelFatal::new());
    let (mut x, new, old) = durable_fork(dir.path(), &fatal);
    x.hooks.skip_fork_choice = true;
    let out = x.reorg_or_restore(6, &new, &old).expect("an honest reorg");
    x.hooks.skip_fork_choice = false;
    assert!(matches!(out, ReorgOutcome::Switched(_)), "the new branch is the chain");
    assert_eq!(x.tip_height().unwrap(), Some(9));
    assert!(fatal.exit_code().is_none(), "a live hasher fires nothing");
    assert!(poison_note_in(dir.path()).unwrap().is_none());
}

// ---- Story 13.13 (D-229; Jawad's J13.10-1), what survives of it: a failed restore still poisons --------------------------------

/// **Every variant a failed restore can wear still poisons, durably (D-62).** (Story 13.13's version of this test also proved that a DEAD
/// hasher was skipped, whatever its variant; the dead hasher is gone, so only the poisoning half remains: the name of the variant never
/// exempts a restore failure.)
#[test]
fn every_restore_error_variant_still_poisons() {
    use crate::chain_storage::{
        foundation::{FoundationPaymentError, FoundationStoreError},
        notes::NoteTreeError,
        poseidon2::Poseidon2Error,
    };
    let refused = || Poseidon2Error::NonCanonical { index: 0 };
    let variants = || -> Vec<(&'static str, AgcStateError)> {
        vec![
            ("Hash", AgcStateError::Hash(refused())),
            ("NoteTree(Hash)", AgcStateError::NoteTree(NoteTreeError::Hash(refused()))),
            ("Payment(Internal)", AgcStateError::Payment { index: 0, reason: RejectReason::Internal("bb returned an error: x".into()) }),
            (
                "Foundation(Payment(Hash))",
                AgcStateError::Foundation(FoundationStoreError::Payment(FoundationPaymentError::Hash("x".into()))),
            ),
            ("a storage-like variant", AgcStateError::RestoreFailed { cause: "c".into(), restore: "r".into() }),
        ]
    };
    let cause = || AgcStateError::ForkAboveTip { fork: 1, tip: 0 };
    for (name, restore) in variants() {
        let dir = tempfile::tempdir().unwrap();
        let mut x = reopen(dir.path());
        x.apply_genesis().unwrap();
        extend(&mut x, 2, 10);
        let out = x.fail_restore(cause(), restore.to_string());
        assert!(matches!(out, AgcStateError::RestoreFailed { .. }), "{name}: {out:?}");
        assert!(poison_note_in(dir.path()).unwrap().is_some(), "{name}: the failure poisons (D-62)");
        assert!(matches!(x.tip(), Err(AgcStateError::Poisoned(_))), "{name}");
    }
}

// ---- the honest restore, kept from Story 13.13 ------------------------------------------------------------------------------------------

/// A fork like `durable_fork`, but the old branch's FIRST block carries a payment (so the check runs again during the restore) and the new
/// branch's last block carries a payment `x` refuses (so the reorg is refused after it rewound and the restore must run).
fn fork_with_a_payment_in_the_old_branch(
    dir: &std::path::Path,
    check: ModelCheck,
    fatal: &Arc<ChainModelFatal>,
) -> (AgcChainState<ModelCheck>, Vec<AgcBlock>, Vec<AgcBlock>) {
    let mut x = AgcChainState::open_with(
        NET,
        rules(),
        Box::new(LmdbAtomicStore::open(dir, LMDBConfig::default()).unwrap()),
        check,
        randomx(),
    )
    .unwrap();
    x.set_fatal_signal(fatal.clone());
    x.apply_genesis().unwrap();
    let shared = extend(&mut x, 6, 10);
    let mut y = started(ModelCheck::default());
    for b in &shared {
        y.apply_block(b).unwrap();
    }
    let p = payment(7, root_now(&x));
    let b1 = build(&mut x, Build::new(vec![p], 100));
    x.apply_block(&b1).unwrap();
    let mut old = vec![b1];
    old.extend(extend(&mut x, 2, 101));
    let mut new = extend(&mut y, 2, 200);
    let bad = payment(5, root_now(&y));
    new.push(build(&mut y, Build::new(vec![bad.clone()], 299)));
    x.validator.refuse = Some(bad.nullifier);
    (x, new, old)
}

/// **Rule 3, the honest path:** a restore succeeds, fires nothing and writes no marker.
#[test]
fn an_honest_restore_still_succeeds() {
    let dir = tempfile::tempdir().unwrap();
    let fatal = Arc::new(ChainModelFatal::new());
    let (mut x, new, old) = fork_with_a_payment_in_the_old_branch(dir.path(), ModelCheck::default(), &fatal);
    x.hooks.skip_fork_choice = true;
    let out = x.reorg_or_restore(6, &new, &old).expect("a refused reorg restores");
    x.hooks.skip_fork_choice = false;
    assert!(matches!(out, ReorgOutcome::Refused { restored: true, .. }), "{out:?}");
    assert_eq!(x.tip_height().unwrap(), Some(9), "the old tip is back");
    assert!(fatal.exit_code().is_none());
    assert!(poison_note_in(dir.path()).unwrap().is_none());
}

/// **Rule 4/8, static (Story 14.8): every `PaymentValidator::new()` in non-test code is listed here.** A new construction site fails this test until it
/// is listed. (Until Story 14.8 each had to be handed the node's fatal signal, for the `bb` verifier child that could die; the verifier is in-process now
/// and has nothing to signal.) Every site builds the REAL verifier: the stand-in constructors are `#[cfg(test)]` and are not found in non-test code.
#[test]
fn every_payment_validator_in_non_test_code_is_listed() {
    fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                walk(&p, out);
            } else if p.extension().is_some_and(|x| x == "rs") {
                out.push(p);
            }
        }
    }
    let core = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    walk(&core.join("src"), &mut files);
    walk(&core.join("../../applications/agc_node/src"), &mut files);
    let mut found: Vec<(String, usize)> = Vec::new();
    for f in files {
        let name = f.file_name().unwrap().to_string_lossy().to_string();
        let path = f.to_string_lossy().to_string();
        if name == "tests.rs" || path.contains("/tests/") || name.starts_with("story_") {
            continue;
        }
        let text = std::fs::read_to_string(&f).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        // Non-test code ends at the first `#[cfg(test)]` that opens an inline module (`mod tests;` in another file is skipped).
        let end = (0..lines.len())
            .find(|&i| lines[i].trim() == "#[cfg(test)]" && lines.get(i + 1).is_some_and(|n| n.trim_start().starts_with("mod ") && n.trim_end().ends_with('{')))
            .unwrap_or(lines.len());
        for i in 0..end {
            let l = lines[i].trim_start();
            if l.starts_with("//") || !l.contains("PaymentValidator::new()") {
                continue;
            }
            let rel = path.rsplit("/src/").next().unwrap().to_string();
            found.push((rel.clone(), i + 1));
        }
    }
    let mut got: Vec<String> = found.iter().map(|(f, _)| f.clone()).collect();
    got.sort();
    // agc_state/mod.rs x3: `open` and the two repair constructors. agc_selector.rs x2: `open_agc` (the state's) and the host's mempool.
    // agc_state_ops.rs x1: the operator's repair command (one-shot).
    // agc_state/kats.rs x1 (Story 26.10): the genesis manifest's scripted chain, on an in-memory state no node opens, with the real compiled-in keys.
    // validation/payment/mod.rs x1 (Story 26.9): the manifest's fee floor line asks the real checks about the committed payments; it applies nothing.
    let expected = [
        "chain_storage/agc_selector.rs",
        "chain_storage/agc_selector.rs",
        "chain_storage/agc_state/kats.rs",
        "chain_storage/agc_state/mod.rs",
        "chain_storage/agc_state/mod.rs",
        "chain_storage/agc_state/mod.rs",
        "agc_state_ops.rs",
        "validation/payment/mod.rs",
    ];
    let mut want: Vec<String> = expected.iter().map(|s| s.to_string()).collect();
    want.sort();
    assert_eq!(got, want, "a PaymentValidator::new() site was added or removed: list it above: {found:?}");
}
