// Copyright 2026. The AggoraCoin Project
//
// Story 12.30 (D-231): **a founder checkpoint is submitted, held and survives a restart.** The six must-pass tests of the spec, plus the
// edges they stand on:
//
//   a_submitted_checkpoint_refuses_the_reorg_it_names                       (DW-310's proving test, through the submit method, on LocalNet)
//   a_held_checkpoint_survives_a_restart_and_is_reverified                  (a tampered signature is refused on load; a pre-R checkpoint is HELD)
//   a_checkpoint_for_an_undownloaded_block_is_retried_on_each_new_tip       (closes DW-213)
//   junk_checkpoints_cost_no_signature_verification                         (unknown block, wrong height, off-chain: no verify runs)
//   the_localnet_checkpoint_key_is_absent_from_every_release_build          (the shape of the Foundation signer's feature test)
//   the_signing_tool_uses_checkpoint_digest                                 (in `agc_node`: `checkpoint_tool.rs`)
//
// Hosts are the real `ChainModelHost` over LMDB in a temp directory, its blocks built by a twin engine (coinbase-only), the way
// `story_2_6f.rs` does. Localnet difficulty is 1, so a branch's work is its length. The LocalNet founder key of these tests is a TEST key
// (seed `[7; 32]`) given to the rules by `with_checkpoint_policy`, which LocalNet alone allows; the published key has its own tests, under its feature.
use std::{path::Path, sync::Arc};

// Story 23.5: a founder key is hybrid; `TestKey` has the shape the Ed25519 `SigningKey` had.
use crate::chain_storage::authority_sig::{test_keys::TestKey as SigningKey, HybridSecret};

use super::*;
use crate::{
    blocks::genesis_block::agc_genesis_id,
    chain_storage::{
        agc_selector::{ChainModel, ChainModelHost},
        chain_model_driver::{
            CheckpointSubmitError,
            ChainModelDriver,
            DrivenCheckpoint,
            DrivenCheckpointState,
            DrivenReorg,
            DriverError,
        },
    },
    consensus::{
        checkpoint_file::{self, CheckpointFile},
        checkpoints::{
            self,
            evaluate_reorg,
            receive_checkpoint,
            retry_pending,
            sign_checkpoint,
            submit_checkpoint,
            Checkpoint,
            CheckpointChainView,
            CheckpointError,
            CheckpointOutcome,
            CheckpointPolicy,
            CheckpointSignature,
            CheckpointStore,
            CheckpointWireError,
            PendingRetry,
            ReorgVerdict,
            MAX_CHECKPOINT_SIGNATURES,
            MAX_CHECKPOINT_WIRE_BYTES,
            MAX_PENDING_CHECKPOINTS,
        },
    },
};

const FOUNDER_SEED: [u8; 32] = [7u8; 32];

fn founder() -> SigningKey {
    SigningKey::from_bytes(&FOUNDER_SEED)
}

fn policy() -> CheckpointPolicy {
    CheckpointPolicy::new(NET, vec![founder().verifying_key().to_bytes()], 1).expect("policy")
}

/// A checkpoint signed the way the tool signs it: through `sign_checkpoint`, which calls `checkpoint_digest`.
fn signed(height: u64, hash: FixedHash) -> Checkpoint {
    Checkpoint { height, block_hash: hash, signatures: vec![sign_checkpoint(NET, &agc_genesis_id(NET), &founder().0, height, &hash)] }
}

fn hash_at(x: &AgcChainState<ModelCheck>, h: u64) -> FixedHash {
    FixedHash::from(x.record(h).unwrap().unwrap().hash)
}

fn bytes_of(blocks: &[AgcBlock]) -> Vec<Vec<u8>> {
    blocks.iter().map(|b| b.to_bytes().expect("bytes")).collect()
}

fn rules_with(policy: CheckpointPolicy) -> BaseNodeConsensusManager {
    BaseNodeConsensusManager::builder(NET)
        .add_consensus_constants(ConsensusConstantsBuilder::new(NET).build())
        .with_checkpoint_policy(policy)
        .build()
        .expect("rules")
}

/// A twin engine with the host's rules, genesis applied: it builds the blocks the host is fed.
fn twin() -> AgcChainState<ModelCheck> {
    let mut s = AgcChainState::open_with(NET, rules_with(policy()), Box::new(MemAtomicStore::new()), ModelCheck::default(), randomx()).expect("open");
    s.apply_genesis().expect("genesis");
    s
}

/// Two twins sharing `common` blocks, then `a_len` blocks on the first and `b_len` on the second; returns the common blocks, A, B.
fn fork_of_blocks(common: u64, a_len: u64, b_len: u64) -> (Vec<AgcBlock>, Vec<AgcBlock>, Vec<AgcBlock>) {
    let mut x = twin();
    let shared = extend(&mut x, common, 10);
    let mut y = twin();
    for b in &shared {
        y.apply_block(b).unwrap();
    }
    let a = extend(&mut x, a_len, 100);
    let b = extend(&mut y, b_len, 200);
    (shared, a, b)
}

/// A host on `dir` (genesis applied if the directory is new), its rules (to read the store the host shares), over the test founder key.
fn host_on(dir: &Path, fresh: bool) -> (Arc<ChainModelHost>, BaseNodeConsensusManager) {
    let rules = rules_with(policy());
    let host = ChainModelHost::start(NET, rules.clone(), dir, LMDBConfig::default(), crate::proof_of_work::randomx_factory::RandomXFactory::default())
        .expect("start");
    // `start` returns once the model is OPEN; the host thread then puts the checkpoint file back before it serves its first command. Any command
    // is therefore a barrier: ask one, so a test reads the store only after the load (the node's own commands queue behind it the same way).
    let _ = host.tip();
    if fresh {
        host.apply_genesis().expect("genesis");
    }
    (Arc::new(host), rules)
}

fn apply_all(host: &ChainModelHost, blocks: &[AgcBlock]) {
    for b in blocks {
        host.apply_block_bytes(b.to_bytes().unwrap()).expect("a valid block");
    }
}

fn submit(host: &ChainModelHost, cp: &Checkpoint) -> Result<DrivenCheckpoint, CheckpointSubmitError> {
    host.submit_checkpoint(cp.to_wire().unwrap())
}

fn refused_by_checkpoint(cause: &DriverError, height: u64) -> bool {
    cause
        .model_error()
        .and_then(|m| m.downcast_ref::<AgcStateError>())
        .is_some_and(|e| matches!(e, AgcStateError::CheckpointRefused { height: h, .. } if *h == height))
}

// ---- 1. DW-310: a submitted checkpoint refuses the reorg it names ----------------------------------------------------

/// **`a_submitted_checkpoint_refuses_the_reorg_it_names`.** The end-to-end test DW-310 asked for: no store is poked, no pair is inserted. A
/// checkpoint made by the signing step is offered through the driver's submit method (the one the gRPC method and the console command call), and
/// the reorg it names is refused through the live door (`reorg_or_restore_bytes`) with the chain unchanged. The control (the same reorg with no
/// checkpoint) switches; the D-42 work-parity guard still applies (a branch with more than twice the work is let through).
#[test]
fn a_submitted_checkpoint_refuses_the_reorg_it_names() {
    // The node's chain: 4,5 on top of 3 shared blocks. The rival: 4,5,6,7,8; its first three blocks are strictly more work than the node's two.
    let (shared, a, b) = fork_of_blocks(3, 2, 5);
    let b3 = &b[..3];
    // Control: without a checkpoint the heavier branch is followed.
    {
        let dir = tempfile::tempdir().unwrap();
        let (host, _) = host_on(dir.path(), true);
        apply_all(&host, &shared);
        apply_all(&host, &a);
        match host.reorg_or_restore_bytes(3, bytes_of(b3), bytes_of(&a)).expect("an outcome") {
            DrivenReorg::Switched(applied) => assert_eq!(applied.len(), 3),
            other => panic!("control: with no checkpoint the heavier branch is followed: {other:?}"),
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let (host, rules) = host_on(dir.path(), true);
    apply_all(&host, &shared);
    apply_all(&host, &a);
    let before = host.tip().unwrap().unwrap();
    assert_eq!(before.height, 5);

    // The operator submits a checkpoint for block 5 of the node's own chain.
    let h5 = FixedHash::from(a[1].header.hash_for_network(NET));
    let answer = submit(&host, &signed(5, h5)).expect("taken");
    assert_eq!(answer, DrivenCheckpoint { state: DrivenCheckpointState::Accepted, persisted: true, persist_error: None });
    assert_eq!(rules.checkpoint_store().get(5), Some(h5), "held");
    assert!(checkpoint_file::path_in(dir.path()).is_file(), "and written before the answer");

    // The reorg it names is refused through the live door, and nothing changed.
    match host.reorg_or_restore_bytes(3, bytes_of(b3), bytes_of(&a)).expect("an outcome") {
        DrivenReorg::Refused { cause, restored } => {
            assert!(refused_by_checkpoint(&cause, 5), "{cause:?}");
            assert!(!restored, "judged before the first write: nothing was rewound, so nothing needed restoring");
        },
        other => panic!("the checkpoint must refuse the reorg it names: {other:?}"),
    }
    assert_eq!(host.tip().unwrap().unwrap(), before, "the chain is exactly as it was");
    let e = host.choose_fork_bytes(3, bytes_of(b3)).expect_err("fork choice refuses it too");
    assert!(refused_by_checkpoint(&e, 5), "{e:?}");

    // The D-42 guard still applies: the whole rival (5 blocks) carries more than twice the work of the 2 blocks the checkpoint names, so the
    // checkpoint is ignored and the heavier chain is followed.
    match host.reorg_or_restore_bytes(3, bytes_of(&b), bytes_of(&a)).expect("an outcome") {
        DrivenReorg::Switched(applied) => assert_eq!(applied.len(), 5),
        other => panic!("2 of 5 is under the work-parity share: the checkpoint is ignored and the heavier chain is followed: {other:?}"),
    }
}

/// **Story 23.5 (malleability): a checkpoint submitted twice with two different valid signatures is held once**, and the stored signed form stays
/// the first.
#[test]
fn story_23_5_a_second_valid_signature_holds_a_checkpoint_once() {
    let (shared, a, _b) = fork_of_blocks(3, 2, 3);
    let dir = tempfile::tempdir().unwrap();
    let (host, rules) = host_on(dir.path(), true);
    apply_all(&host, &shared);
    apply_all(&host, &a);
    let h5 = FixedHash::from(a[1].header.hash_for_network(NET));
    let first = signed(5, h5);
    // `HybridSecret::sign` is memoised in this crate's test builds: sign again through `hybrid_sign`, which draws fresh randomness.
    let secret = founder().0;
    let digest = crate::consensus::checkpoints::checkpoint_digest(NET, &agc_genesis_id(NET), 5, &h5);
    let mut second = first.clone();
    second.signatures[0].signature = crate::chain_storage::authority_sig::hybrid_sign(&secret.ed_seed, &secret.slh_seed_material, &digest);
    assert_ne!(second.signatures[0].signature[..], first.signatures[0].signature[..]);
    assert_eq!(policy().verify(&second), Ok(()), "the second signing is valid on its own");
    assert_eq!(submit(&host, &first).expect("taken").state, DrivenCheckpointState::Accepted);
    assert_eq!(submit(&host, &second).expect("answered").state, DrivenCheckpointState::AlreadyHeld);
    assert_eq!(rules.checkpoint_store().len(), 1, "held once");
    assert_eq!(rules.checkpoint_store().stored().held, vec![first], "and the first signed form is the one kept");
}

/// **Story 23.5: the pending set and a hybrid signature.** A checkpoint whose Ed25519 half verifies and whose SLH-DSA half does not takes no slot; a
/// second valid signature of one that is WAITING (its block not yet downloaded) is the same wait: one slot, the first signed form.
#[test]
fn story_23_5_a_pending_checkpoint_is_held_once_and_a_bad_slh_dsa_half_takes_no_slot() {
    let (x, _, _) = two_states_sharing(6);
    let store = CheckpointStore::default();
    let p = policy();
    let hash = FixedHash::from([0x55; 32]);
    let first = signed(9, hash);
    let mut bad = first.clone();
    *bad.signatures[0].signature.last_mut().expect("a signature") ^= 1;
    assert_eq!(submit_checkpoint(&x, &p, &store, &bad).unwrap(), CheckpointOutcome::Ignored(CheckpointError::BadSignature));
    assert!(store.pending().is_empty(), "a bad SLH-DSA half takes no pending slot");

    let secret = founder().0;
    let digest = crate::consensus::checkpoints::checkpoint_digest(NET, &agc_genesis_id(NET), 9, &hash);
    let mut second = first.clone();
    second.signatures[0].signature = crate::chain_storage::authority_sig::hybrid_sign(&secret.ed_seed, &secret.slh_seed_material, &digest);
    assert_ne!(second.signatures[0].signature[..], first.signatures[0].signature[..]);
    assert_eq!(p.verify(&second), Ok(()), "the second signing is valid on its own");
    assert_eq!(submit_checkpoint(&x, &p, &store, &first).unwrap(), CheckpointOutcome::Pending);
    assert_eq!(submit_checkpoint(&x, &p, &store, &second).unwrap(), CheckpointOutcome::Pending);
    assert_eq!(store.stored().pending, vec![first], "one wait, and the first signed form is the one kept");
}

/// **Story 23.5: a real version-1 file** (an Ed25519 record of 137 bytes, as a node before this story wrote it) is refused whole, by its version,
/// and nothing in it is restored.
#[test]
fn story_23_5_a_version_1_checkpoint_file_is_refused_whole() {
    let mut record = Vec::new();
    record.extend_from_slice(&5u64.to_le_bytes());
    record.extend_from_slice(&[0x66; 32]);
    record.push(1);
    record.extend_from_slice(&[0x11; 32]);
    record.extend_from_slice(&[0x22; 64]);
    assert_eq!(record.len(), 137);
    let mut file = b"AGC-CKPT".to_vec();
    file.push(1);
    file.push(NET.as_byte());
    file.extend_from_slice(&1u32.to_le_bytes());
    file.extend_from_slice(&0u32.to_le_bytes());
    file.extend_from_slice(&137u16.to_le_bytes());
    file.extend_from_slice(&record);
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(checkpoint_file::path_in(dir.path()), &file).unwrap();
    let store = CheckpointStore::default();
    let report = CheckpointFile::in_data_dir(dir.path(), NET).load(&policy(), &store).unwrap();
    assert!(report.file_refused.as_deref().is_some_and(|why| why.contains("version 1")), "{report:?}");
    assert_eq!((report.restored_held, report.restored_pending, report.refused.len()), (0, 0, 0));
    assert!(store.is_empty() && store.pending().is_empty(), "nothing is restored");
}

// ---- 2. persistence and the restart -------------------------------------------------------------------------------------

/// **`a_held_checkpoint_survives_a_restart_and_is_reverified`.** Through a real host stopped and started again on the same directory the
/// checkpoint is still held and still refuses its reorg; a stored signature that was changed is refused on load; and a checkpoint accepted
/// BEFORE `R` comes back HELD after `R`, where a checkpoint received then would be advisory (condition 2, closing DW-514).
#[test]
fn a_held_checkpoint_survives_a_restart_and_is_reverified() {
    let (shared, a, b) = fork_of_blocks(3, 2, 3);
    let dir = tempfile::tempdir().unwrap();
    let h5 = FixedHash::from(a[1].header.hash_for_network(NET));
    {
        let (host, _) = host_on(dir.path(), true);
        apply_all(&host, &shared);
        apply_all(&host, &a);
        assert_eq!(submit(&host, &signed(5, h5)).unwrap().state, DrivenCheckpointState::Accepted);
    }
    // The node is stopped. A new host (new rules, so an EMPTY store) opens the same directory.
    let (host, rules) = host_on(dir.path(), false);
    assert_eq!(rules.checkpoint_store().get(5), Some(h5), "put back at start-up, after the chain opened");
    match host.reorg_or_restore_bytes(3, bytes_of(&b), bytes_of(&a)).expect("an outcome") {
        DrivenReorg::Refused { cause, .. } => assert!(refused_by_checkpoint(&cause, 5), "{cause:?}"),
        other => panic!("the restored checkpoint still refuses the reorg it names: {other:?}"),
    }
    drop(host);

    // A signature that was changed on disk is refused on load, and the checkpoint is NOT held.
    let path = checkpoint_file::path_in(dir.path());
    let mut bytes = std::fs::read(&path).unwrap();
    let at = bytes.len() - 5; // inside the one signature
    bytes[at] ^= 0x01;
    std::fs::write(&path, &bytes).unwrap();
    let (host, rules) = host_on(dir.path(), false);
    assert_eq!(rules.checkpoint_store().get(5), None, "a tampered signature is refused on load");
    match host.reorg_or_restore_bytes(3, bytes_of(&b), bytes_of(&a)).expect("an outcome") {
        DrivenReorg::Switched(_) => {},
        other => panic!("with the tampered checkpoint refused, nothing stands in the way: {other:?}"),
    }
}

/// The file-level half: the report names what was refused and why; a pre-R checkpoint is HELD after the restart, not advisory.
#[test]
fn a_held_checkpoint_survives_a_restart_and_is_reverified_before_and_after_r() {
    // x runs 232 -> 238 (below R = 240) and a checkpoint is accepted at 234, as in Story 4.4.
    let mk = || {
        let (x, _y, _a, b) = {
            let (mut x, mut y, _) = two_states_sharing(232);
            x.set_retirement_h(1);
            y.set_retirement_h(1);
            let a = extend(&mut x, 6, 100_000);
            let b = extend(&mut y, 12, 200_000);
            (x, y, a, b)
        };
        let h234 = hash_at(&x, 234);
        assert_eq!(receive_checkpoint(&x, &policy(), x.rules.checkpoint_store(), &signed(234, h234)).unwrap(), CheckpointOutcome::Accepted);
        (x, b, h234)
    };
    let (mut x, b, h234) = mk();
    let dir = tempfile::tempdir().unwrap();
    let file = CheckpointFile::in_data_dir(dir.path(), NET);
    assert!(!file.path().exists(), "nothing is written until something is held");
    assert!(x.rules.checkpoint_store().take_changed(), "accepting a checkpoint marks the store changed");
    file.save(x.rules.checkpoint_store()).unwrap();
    assert!(file.path().is_file());

    // The chain grows past R = 240.
    extend(&mut x, 4, 300_000); // tip 242
    assert!(x.checkpoints_retired().unwrap());

    // THE RESTART: a store that holds nothing. Re-RECEIVING the checkpoint now would make it a new, advisory one that binds nothing...
    let received = CheckpointStore::default();
    assert_eq!(
        receive_checkpoint(&x, &policy(), &received, &signed(234, h234)).unwrap(),
        CheckpointOutcome::Advisory { agrees_with_followed_chain: true }
    );
    assert_eq!(received.get(234), None, "this is DW-514: received after R, it is advisory and held nowhere");
    // ...but the file puts it back HELD.
    let restored = CheckpointStore::default();
    let report = file.load(&policy(), &restored).unwrap();
    assert!(report.is_clean(), "{report:?}");
    assert_eq!((report.restored_held, report.restored_pending), (1, 0));
    assert_eq!(restored.get(234), Some(h234), "HELD, not advisory");
    // And held means binding: y's heavier fork over block 234 is refused, with the restored store, after R.
    let verdict = evaluate_reorg(&x, &restored, 233, || Ok(primitive_types::U512::from(b.len() as u64))).unwrap();
    assert!(matches!(verdict, ReorgVerdict::Refused { height: 234, .. }), "{verdict:?}");
    assert!(!restored.take_changed(), "what a load puts back is not a change to write");

    // A tampered signature is refused ON LOAD (re-verified), and reported with its height; the store holds nothing of it.
    let path = file.path().to_path_buf();
    let good = std::fs::read(&path).unwrap();
    let mut bad = good.clone();
    let n = bad.len();
    bad[n - 3] ^= 0x80;
    std::fs::write(&path, &bad).unwrap();
    let refused = CheckpointStore::default();
    let report = file.load(&policy(), &refused).unwrap();
    assert!(!report.is_clean());
    assert_eq!((report.restored_held, report.refused.len()), (0, 1));
    assert_eq!(report.refused[0].0, 234);
    assert_eq!(refused.get(234), None);

    // A key outside the founder set is refused the same way (the file is bytes anybody with the disk can write).
    let stranger = Checkpoint {
        height: 234,
        block_hash: h234,
        signatures: vec![sign_checkpoint(NET, &agc_genesis_id(NET), &SigningKey::from_bytes(&[9u8; 32]).0, 234, &h234)],
    };
    let planted = CheckpointStore::default();
    planted.restore_held(&stranger);
    file.save(&planted).unwrap();
    let outsider = CheckpointStore::default();
    let report = file.load(&policy(), &outsider).unwrap();
    assert_eq!((report.restored_held, outsider.get(234)), (0, None), "{report:?}");
    // The signature of ANOTHER chain's checkpoint (the same key, the same block, TestNet's genesis) is refused too.
    let other_chain = Checkpoint {
        height: 234,
        block_hash: h234,
        signatures: vec![sign_checkpoint(NET, &agc_genesis_id(tari_common::configuration::Network::TestNet), &founder().0, 234, &h234)],
    };
    let planted = CheckpointStore::default();
    planted.restore_held(&other_chain);
    file.save(&planted).unwrap();
    let foreign = CheckpointStore::default();
    assert_eq!(file.load(&policy(), &foreign).unwrap().restored_held, 0);

    // Structural refusals refuse the WHOLE file, and the store stays empty: not parseable, wrong network, wrong magic, trailing bytes, too large.
    for (what, mutate) in [
        ("truncated", Box::new(|b: &mut Vec<u8>| b.truncate(b.len() - 1)) as Box<dyn Fn(&mut Vec<u8>)>),
        ("trailing bytes", Box::new(|b: &mut Vec<u8>| b.push(0))),
        ("bad magic", Box::new(|b: &mut Vec<u8>| b[0] ^= 1)),
        ("another network", Box::new(|b: &mut Vec<u8>| b[9] ^= 1)),
        ("another version", Box::new(|b: &mut Vec<u8>| b[8] = 9)),
        ("a count the bytes cannot hold", Box::new(|b: &mut Vec<u8>| b[10] = 0xff)),
        ("empty", Box::new(|b: &mut Vec<u8>| b.clear())),
    ] {
        let mut mutated = good.clone();
        mutate(&mut mutated);
        std::fs::write(&path, &mutated).unwrap();
        let s = CheckpointStore::default();
        let report = file.load(&policy(), &s).unwrap();
        assert!(report.file_refused.is_some(), "{what}: {report:?}");
        assert!(s.is_empty() && s.pending().is_empty(), "{what}: nothing is restored from a file that does not parse");
    }
    // One past the size bound is refused without being read (a sparse file costs nothing to make).
    let huge = std::fs::File::create(&path).unwrap();
    huge.set_len(checkpoint_file::MAX_FILE_BYTES + 1).unwrap();
    drop(huge);
    let s = CheckpointStore::default();
    assert!(file.load(&policy(), &s).unwrap().file_refused.unwrap().contains("over the"));
    // A symlink at the path is never followed, on load or on save; a directory is not a file.
    #[cfg(unix)]
    {
        std::fs::remove_file(&path).unwrap();
        let target = dir.path().join("elsewhere");
        std::fs::write(&target, &good).unwrap();
        std::os::unix::fs::symlink(&target, &path).unwrap();
        let s = CheckpointStore::default();
        assert!(file.load(&policy(), &s).unwrap().file_refused.is_some());
        assert!(file.save(x.rules.checkpoint_store()).is_err(), "a symlink at the target is refused, not written through");
        assert_eq!(std::fs::read(&target).unwrap(), good, "and the file it pointed at is untouched");
    }
}

/// The write is atomic, in the Story 12.25 shape: a failure at any step before the rename leaves the old file whole; a leftover temp file
/// (a crash) is swept by the next load; the file is 0600 and no temp file survives a good write.
#[test]
fn story_12_30_the_checkpoint_file_is_written_atomically() {
    let (x, _, _) = {
        let (mut x, y, shared) = two_states_sharing(6);
        extend(&mut x, 3, 100);
        (x, y, shared)
    };
    let store = CheckpointStore::default();
    assert_eq!(receive_checkpoint(&x, &policy(), &store, &signed(8, hash_at(&x, 8))).unwrap(), CheckpointOutcome::Accepted);
    let dir = tempfile::tempdir().unwrap();
    let file = CheckpointFile::in_data_dir(dir.path(), NET);
    file.save(&store).unwrap();
    let first = std::fs::read(file.path()).unwrap();
    let names = || {
        let mut v: Vec<String> = std::fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        v.sort();
        v
    };
    assert_eq!(names(), vec![checkpoint_file::FILE_NAME.to_string()], "no temp file survives a good write");
    #[cfg(unix)]
    assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(file.path()).unwrap().permissions()) & 0o777, 0o600);

    // A second checkpoint changes the file; a crash during that write leaves the FIRST whole.
    assert_eq!(receive_checkpoint(&x, &policy(), &store, &signed(7, hash_at(&x, 7))).unwrap(), CheckpointOutcome::Accepted);
    for step in ["TempCreated", "Written", "Synced"] {
        checkpoint_file::fail_at_for_test(Some(step));
        assert!(file.save(&store).is_err(), "{step}: the simulated crash is an error");
        checkpoint_file::fail_at_for_test(None);
        assert_eq!(std::fs::read(file.path()).unwrap(), first, "{step}: the old file is whole, never truncated or half new");
    }
    // The crash left its temp file (a real crash would); the next load sweeps it, and loads the old file.
    assert!(names().len() > 1, "the simulated crash left a temp file behind");
    let restored = CheckpointStore::default();
    let report = file.load(&policy(), &restored).unwrap();
    assert_eq!((report.restored_held, restored.get(8).is_some(), restored.get(7)), (1, true, None));
    assert_eq!(names(), vec![checkpoint_file::FILE_NAME.to_string()], "stale temp files are swept");
    // And a write that is not interrupted replaces it.
    file.save(&store).unwrap();
    let again = CheckpointStore::default();
    assert_eq!(file.load(&policy(), &again).unwrap().restored_held, 2);
}

// ---- 3. a checkpoint for a block the node has not downloaded --------------------------------------------------------------

/// **`a_checkpoint_for_an_undownloaded_block_is_retried_on_each_new_tip`** (closes DW-213). A founder checkpoint for block 5 reaches a node whose
/// tip is 3. It is not thrown away: it waits, written to the file (so a restart keeps the wait), is judged again on every new tip, and when
/// the tip reaches 5 it is verified once and HELD. Through a real host, so the hook on the host's apply is what is under test.
#[test]
fn a_checkpoint_for_an_undownloaded_block_is_retried_on_each_new_tip() {
    let (shared, a, b) = fork_of_blocks(3, 2, 3);
    let dir = tempfile::tempdir().unwrap();
    let h5 = FixedHash::from(a[1].header.hash_for_network(NET));
    let cp = signed(5, h5);
    let file_state = |dir: &Path, rules_policy: &CheckpointPolicy| {
        let s = CheckpointStore::default();
        let report = CheckpointFile::in_data_dir(dir, NET).load(rules_policy, &s).unwrap();
        (report, s)
    };
    {
        let (host, rules) = host_on(dir.path(), true);
        apply_all(&host, &shared); // tip 3
        let answer = submit(&host, &cp).expect("taken");
        assert_eq!((answer.state, answer.persisted), (DrivenCheckpointState::Pending, true));
        assert_eq!((rules.checkpoint_store().get(5), rules.checkpoint_store().pending().len()), (None, 1), "waiting, not held");
        // Submitting it again is the same wait, not a second one.
        assert_eq!(submit(&host, &cp).unwrap().state, DrivenCheckpointState::Pending);
        assert_eq!(rules.checkpoint_store().pending().len(), 1);
        // The wait is on disk.
        let (report, from_file) = file_state(dir.path(), &policy());
        assert_eq!((report.restored_held, report.restored_pending, from_file.pending().len()), (0, 1, 1));

        // Tip 4: judged again, still waiting.
        host.apply_block_bytes(a[0].to_bytes().unwrap()).unwrap();
        assert_eq!((rules.checkpoint_store().get(5), rules.checkpoint_store().pending().len()), (None, 1), "tip 4: still waiting");
        // The node restarts WHILE it waits: the wait survives.
    }
    let (host, rules) = host_on(dir.path(), false);
    assert_eq!((rules.checkpoint_store().get(5), rules.checkpoint_store().pending().len()), (None, 1), "the wait survived the restart");
    // Tip 5 is the block it names: verified now, once, and held.
    host.apply_block_bytes(a[1].to_bytes().unwrap()).unwrap();
    assert_eq!(rules.checkpoint_store().get(5), Some(h5), "tip 5: held");
    assert!(rules.checkpoint_store().pending().is_empty(), "and no longer waiting");
    let (report, from_file) = file_state(dir.path(), &policy());
    assert_eq!((report.restored_held, report.restored_pending, from_file.get(5)), (1, 0, Some(h5)), "the file follows: held, nothing pending");
    // It refuses the reorg it names.
    match host.reorg_or_restore_bytes(3, bytes_of(&b), bytes_of(&a)).unwrap() {
        DrivenReorg::Refused { cause, .. } => assert!(refused_by_checkpoint(&cause, 5), "{cause:?}"),
        other => panic!("{other:?}"),
    }

    // A pending checkpoint whose block never comes (the node follows another block at that height) is dropped on that tip, not held.
    let dir = tempfile::tempdir().unwrap();
    let (host, rules) = host_on(dir.path(), true);
    apply_all(&host, &shared);
    let rival5 = FixedHash::from(b[1].header.hash_for_network(NET));
    assert_eq!(submit(&host, &signed(5, rival5)).unwrap().state, DrivenCheckpointState::Pending);
    apply_all(&host, &a); // the node's block 5 is A's, not the rival's
    assert_eq!((rules.checkpoint_store().get(5), rules.checkpoint_store().pending().len()), (None, 0), "judged on tip 5: off the followed chain, dropped");
    let (report, from_file) = file_state(dir.path(), &policy());
    assert_eq!((report.restored_pending, from_file.pending().len()), (0, 0), "and dropped from the file");
}

/// The state-level half: the retry is free when nothing waits, bounded when something does, judges a waiting entry cheap-first (a block that is not
/// on the chain costs no verify), and the set is bounded by `MAX_PENDING_CHECKPOINTS`, exactly.
#[test]
fn story_12_30_the_pending_set_is_bounded_and_the_retry_runs_no_verify_for_a_block_that_is_not_there() {
    let (mut x, mut y, _) = two_states_sharing(6);
    extend(&mut x, 3, 100); // 7,8,9
    let b = extend(&mut y, 6, 200); // 7'..12'
    let store = CheckpointStore::default();
    let p = policy();
    // Nothing waits: the retry reads nothing and says so.
    assert_eq!(retry_pending(&x, &p, &store).unwrap(), PendingRetry::default());

    // Exactly MAX_PENDING_CHECKPOINTS wait; the next is refused loudly, the same one again is a duplicate, and nothing was evicted.
    let future = |n: u64| FixedHash::from([n as u8; 32]);
    for i in 0..MAX_PENDING_CHECKPOINTS as u64 {
        assert_eq!(submit_checkpoint(&x, &p, &store, &signed(10 + i, future(i))).unwrap(), CheckpointOutcome::Pending, "slot {i}");
    }
    assert_eq!(store.pending().len(), MAX_PENDING_CHECKPOINTS);
    assert_eq!(
        submit_checkpoint(&x, &p, &store, &signed(18, future(200))).unwrap(),
        CheckpointOutcome::Ignored(CheckpointError::PendingFull { max: MAX_PENDING_CHECKPOINTS }),
        "one past the bound"
    );
    assert_eq!(submit_checkpoint(&x, &p, &store, &signed(10, future(0))).unwrap(), CheckpointOutcome::Pending, "a duplicate is the same wait");
    assert_eq!(store.pending().len(), MAX_PENDING_CHECKPOINTS, "no entry was evicted for it");
    // A set that cannot possibly verify takes no slot at all: no signatures, a stranger's key, a repeated key.
    store.drop_pending(&signed(10, future(0)));
    let unsigned = Checkpoint { height: 18, block_hash: future(9), signatures: vec![] };
    assert!(matches!(submit_checkpoint(&x, &p, &store, &unsigned).unwrap(), CheckpointOutcome::Ignored(CheckpointError::TooFewSignatures { .. })));
    let stranger = Checkpoint { height: 18, block_hash: future(9), signatures: vec![sign_checkpoint(NET, &agc_genesis_id(NET), &SigningKey::from_bytes(&[9u8; 32]).0, 18, &future(9))] };
    assert_eq!(submit_checkpoint(&x, &p, &store, &stranger).unwrap(), CheckpointOutcome::Ignored(CheckpointError::UnknownKey));
    assert_eq!(store.pending().len(), MAX_PENDING_CHECKPOINTS - 1, "and took no slot");
    // Heights above the tip are left alone without being judged: the retry costs nothing for them.
    let verifies = checkpoints::verify_calls();
    assert_eq!(retry_pending(&x, &p, &store).unwrap(), PendingRetry { resolved: 0, dropped: 0, waiting: MAX_PENDING_CHECKPOINTS - 1 });
    assert_eq!(checkpoints::verify_calls(), verifies);

    // Two entries whose heights the tip reaches: one names the followed block (verified once, held), one names another branch's block (dropped, no verify).
    let store = CheckpointStore::default();
    let on_chain = hash_at(&x, 8);
    let off_chain = FixedHash::from(b[2].header.hash_for_network(NET)); // y's block 9
    // Submitted when the node's tip was below them (a twin of x that is still at 6).
    let (behind, _, _) = two_states_sharing(6);
    assert_eq!(submit_checkpoint(&behind, &p, &store, &signed(8, on_chain)).unwrap(), CheckpointOutcome::Pending);
    assert_eq!(submit_checkpoint(&behind, &p, &store, &signed(9, off_chain)).unwrap(), CheckpointOutcome::Pending);
    let verifies = checkpoints::verify_calls();
    let done = retry_pending(&x, &p, &store).unwrap();
    assert_eq!(done, PendingRetry { resolved: 1, dropped: 1, waiting: 0 });
    assert_eq!(checkpoints::verify_calls(), verifies + 1, "one verify: the entry whose block is on the chain. The other costs none");
    assert_eq!((store.get(8), store.get(9)), (Some(on_chain), None));
    assert!(store.pending().is_empty());
    assert_eq!(retry_pending(&x, &p, &store).unwrap(), PendingRetry::default(), "a second pass has nothing to do");
}

// ---- 4. junk ------------------------------------------------------------------------------------------------------------

/// A view that says whatever a test scripts, to reach the answers the AGC chain index never gives (it holds only the followed chain, so it cannot
/// say a block is at a different height than the one named).
struct Scripted {
    tip: Option<u64>,
    located: Option<u64>,
    followed: Option<FixedHash>,
}

impl CheckpointChainView for Scripted {
    fn followed_hash_at(&self, _height: u64) -> Result<Option<FixedHash>, crate::chain_storage::ChainStorageError> {
        Ok(self.followed)
    }

    fn locate(&self, _hash: &FixedHash, _hint: u64) -> Result<Option<u64>, crate::chain_storage::ChainStorageError> {
        Ok(self.located)
    }

    fn tip_height(&self) -> Result<Option<u64>, crate::chain_storage::ChainStorageError> {
        Ok(self.tip)
    }

    fn followed_work_above(&self, _height: u64) -> Result<Option<primitive_types::U512>, crate::chain_storage::ChainStorageError> {
        Ok(Some(primitive_types::U512::zero()))
    }
}

/// **`junk_checkpoints_cost_no_signature_verification`** (D-231 §2 (6)). The verifies are COUNTED. A flood of checkpoints with a genesis height,
/// an unknown block, a wrong height or an off-chain block runs no signature verification at all, through `receive_checkpoint` and through the
/// operator's `submit_checkpoint`; a checkpoint that passes the cheap checks costs exactly one.
#[test]
fn junk_checkpoints_cost_no_signature_verification() {
    let (x, b7) = {
        let (x, _a, b, _) = forked(3, 3);
        (x, FixedHash::from(b[0].header.hash_for_network(NET)))
    };
    let p = policy();
    let store = CheckpointStore::default();
    let garbage = |height: u64, hash: FixedHash| Checkpoint {
        height,
        block_hash: hash,
        // A founder key and a signature that does not verify: if anything ran the verify it would say `BadSignature`, and the counter would move.
        signatures: vec![CheckpointSignature { key: founder().verifying_key().to_bytes(), signature: [0xAB; 7_920] }],
    };
    let unknown = FixedHash::from([9u8; 32]);
    let before = checkpoints::verify_calls();

    // Genesis can never bind.
    assert_eq!(receive_checkpoint(&x, &p, &store, &garbage(0, hash_at(&x, 0))).unwrap(), CheckpointOutcome::Ignored(CheckpointError::GenesisCannotBind));
    // An unknown block (above the tip: the node has never seen it).
    assert_eq!(receive_checkpoint(&x, &p, &store, &garbage(50, unknown)).unwrap(), CheckpointOutcome::Ignored(CheckpointError::UnknownBlock(unknown)));
    // An off-chain block: a height the chain has, a hash it does not follow (the other branch's block 7).
    assert_eq!(receive_checkpoint(&x, &p, &store, &garbage(7, b7)).unwrap(), CheckpointOutcome::Ignored(CheckpointError::NotOnFollowedChain(b7)));
    // A wrong height: the view finds the block, at a different height than the one the checkpoint names.
    let elsewhere = Scripted { tip: Some(20), located: Some(11), followed: None };
    assert_eq!(
        receive_checkpoint(&elsewhere, &p, &store, &garbage(12, unknown)).unwrap(),
        CheckpointOutcome::Ignored(CheckpointError::HeightMismatch { hash: unknown, named: 12, actual: 11 })
    );
    assert_eq!(checkpoints::verify_calls(), before, "none of the four ran a signature verification");

    // The operator's door judges the same way: junk never reaches a verify. An unknown block waits (its shape is plausible) without one; a
    // shape that cannot verify is refused without one; the off-chain block is refused without one.
    assert_eq!(submit_checkpoint(&x, &p, &store, &garbage(0, hash_at(&x, 0))).unwrap(), CheckpointOutcome::Ignored(CheckpointError::GenesisCannotBind));
    assert_eq!(submit_checkpoint(&x, &p, &store, &garbage(7, b7)).unwrap(), CheckpointOutcome::Ignored(CheckpointError::NotOnFollowedChain(b7)));
    // Story 16.17 (D-814 §3): a height more than an epoch above the tip is refused, still with no verify; a junk entry INSIDE the window now costs one
    // verify and takes no slot (it used to wait unverified).
    assert!(matches!(
        submit_checkpoint(&x, &p, &store, &garbage(50, unknown)).unwrap(),
        CheckpointOutcome::Ignored(CheckpointError::TooFarAhead { .. })
    ));
    let no_key = Checkpoint { height: 51, block_hash: unknown, signatures: vec![] };
    assert!(matches!(submit_checkpoint(&x, &p, &store, &no_key).unwrap(), CheckpointOutcome::Ignored(CheckpointError::TooFewSignatures { .. })));
    assert_eq!(checkpoints::verify_calls(), before, "and neither did the submit door");
    assert_eq!(submit_checkpoint(&x, &p, &store, &garbage(10, unknown)).unwrap(), CheckpointOutcome::Ignored(CheckpointError::BadSignature));
    assert_eq!(checkpoints::verify_calls(), before + 1, "an in-window junk entry costs its one verify on admission");
    let before = checkpoints::verify_calls();
    // ...and a junk flood of 500 does the same.
    for i in 0..500u64 {
        let h = FixedHash::from([i as u8; 32]);
        let _ = receive_checkpoint(&x, &p, &store, &garbage(1 + (i % 9), h)).unwrap();
        let _ = submit_checkpoint(&x, &p, &store, &garbage(1_000 + i, h)).unwrap();
    }
    assert_eq!(checkpoints::verify_calls(), before, "500 junk checkpoints, no verifies");
    assert!(store.get(5).is_none() && store.at_or_above(0).is_empty(), "and none was held");

    // A checkpoint that passes the cheap checks costs exactly one verify, and a bad signature on a real block is then refused by it.
    assert_eq!(
        receive_checkpoint(&x, &p, &store, &garbage(8, hash_at(&x, 8))).unwrap(),
        CheckpointOutcome::Ignored(CheckpointError::BadSignature)
    );
    assert_eq!(checkpoints::verify_calls(), before + 1);
    assert_eq!(receive_checkpoint(&x, &p, &store, &signed(8, hash_at(&x, 8))).unwrap(), CheckpointOutcome::Accepted);
    assert_eq!(checkpoints::verify_calls(), before + 2);
    // Re-sent once held: judged against the chain, verified, and found held.
    assert_eq!(receive_checkpoint(&x, &p, &store, &signed(8, hash_at(&x, 8))).unwrap(), CheckpointOutcome::AlreadyHeld);
}

// ---- the wire form ------------------------------------------------------------------------------------------------------

/// The wire form is exact, bounded before it is read, and round-trips; the edges: zero signatures, exactly the most, one past, a short body, a
/// body one byte long, a count that does not match the length, `height` 0 and `u64::MAX`.
#[test]
fn story_12_30_the_wire_form_is_exact_and_bounded() {
    let h = FixedHash::from([5u8; 32]);
    let one = signed(77, h);
    let wire = one.to_wire().unwrap();
    assert_eq!(wire.len(), 8_025);
    assert_eq!(Checkpoint::from_wire(&wire).unwrap(), one);
    for height in [0u64, 1, u64::MAX] {
        let c = signed(height, h);
        assert_eq!(Checkpoint::from_wire(&c.to_wire().unwrap()).unwrap(), c, "height {height}");
    }
    let many = |n: usize| Checkpoint {
        height: 9,
        block_hash: h,
        signatures: (0..n).map(|i| CheckpointSignature { key: [i as u8; 64], signature: [i as u8; 7_920] }).collect(),
    };
    for n in [0, 1, MAX_CHECKPOINT_SIGNATURES] {
        let c = many(n);
        let w = c.to_wire().unwrap();
        assert_eq!(Checkpoint::from_wire(&w).unwrap(), c, "{n} signatures");
    }
    assert_eq!(many(MAX_CHECKPOINT_SIGNATURES).to_wire().unwrap().len(), MAX_CHECKPOINT_WIRE_BYTES);
    assert_eq!(
        many(MAX_CHECKPOINT_SIGNATURES + 1).to_wire(),
        Err(CheckpointWireError::TooManySignatures { count: MAX_CHECKPOINT_SIGNATURES + 1, max: MAX_CHECKPOINT_SIGNATURES })
    );
    // From the bytes: one too many, too short, a count that disagrees with the length.
    assert!(matches!(Checkpoint::from_wire(&vec![0; MAX_CHECKPOINT_WIRE_BYTES + 1]), Err(CheckpointWireError::TooLong { .. })));
    assert!(matches!(Checkpoint::from_wire(&[]), Err(CheckpointWireError::TooShort { .. })));
    assert!(matches!(Checkpoint::from_wire(&wire[..40]), Err(CheckpointWireError::TooShort { .. })));
    assert!(matches!(Checkpoint::from_wire(&wire[..8_024]), Err(CheckpointWireError::LengthMismatch { count: 1, have: 8_024, want: 8_025 })));
    let mut long = wire.clone();
    long.push(0);
    assert!(matches!(Checkpoint::from_wire(&long), Err(CheckpointWireError::LengthMismatch { .. })));
    let mut lying = wire.clone();
    lying[40] = 17;
    assert!(matches!(Checkpoint::from_wire(&lying), Err(CheckpointWireError::TooManySignatures { count: 17, .. })));
    // The host refuses the bytes of a non-checkpoint as malformed, before it judges anything.
    let dir = tempfile::tempdir().unwrap();
    let (host, rules) = host_on(dir.path(), true);
    assert!(matches!(host.submit_checkpoint(vec![1, 2, 3]), Err(CheckpointSubmitError::Malformed(_))));
    assert!(rules.checkpoint_store().is_empty() && !checkpoint_file::path_in(dir.path()).exists());
}

// ---- the host's honesty about the disk -----------------------------------------------------------------------------------

/// A checkpoint that cannot be written is still held (it binds until the node stops), but the answer says `persisted: false` with the reason, the
/// next submission tries the write again, and a good write then says so. A host with no file says it keeps nothing.
#[test]
fn story_12_30_an_answer_never_claims_a_save_that_did_not_happen() {
    let (shared, a, _b) = fork_of_blocks(3, 2, 3);
    let dir = tempfile::tempdir().unwrap();
    let (host, rules) = host_on(dir.path(), true);
    apply_all(&host, &shared);
    apply_all(&host, &a);
    // A directory sits where the file should go: the write is refused.
    std::fs::create_dir(checkpoint_file::path_in(dir.path())).unwrap();
    let h5 = FixedHash::from(a[1].header.hash_for_network(NET));
    let answer = submit(&host, &signed(5, h5)).expect("taken, though not saved");
    assert_eq!((answer.state, answer.persisted), (DrivenCheckpointState::Accepted, false));
    assert!(answer.persist_error.as_deref().is_some_and(|e| e.contains("not a plain file")), "{answer:?}");
    assert_eq!(rules.checkpoint_store().get(5), Some(h5), "held in memory, so it still binds");
    // A later submission that changes nothing must not claim the earlier one was saved.
    let again = submit(&host, &signed(5, h5)).unwrap();
    assert_eq!((again.state, again.persisted), (DrivenCheckpointState::AlreadyHeld, false), "{again:?}");
    // The operator clears the obstacle; the next call writes the file and says so.
    std::fs::remove_dir(checkpoint_file::path_in(dir.path())).unwrap();
    let h4 = FixedHash::from(a[0].header.hash_for_network(NET));
    let fixed = submit(&host, &signed(4, h4)).unwrap();
    assert_eq!((fixed.state, fixed.persisted, fixed.persist_error), (DrivenCheckpointState::Accepted, true, None));
    let s = CheckpointStore::default();
    assert_eq!(CheckpointFile::in_data_dir(dir.path(), NET).load(&policy(), &s).unwrap().restored_held, 2, "both are on disk now");

    // A host with no file (a test host without a data directory) keeps checkpoints in memory and says `persisted: false`, no error.
    let dir2 = tempfile::tempdir().unwrap();
    let rules2 = rules_with(policy());
    let (r, d) = (rules2.clone(), dir2.path().to_path_buf());
    let nofile = ChainModelHost::start_with(dir2.path().join("agc_state"), move || {
        ChainModel::select(NET, r, &d, LMDBConfig::default(), crate::proof_of_work::randomx_factory::RandomXFactory::default())
    })
    .unwrap();
    nofile.apply_genesis().unwrap();
    apply_all(&nofile, &shared);
    apply_all(&nofile, &a);
    let ans = submit(&nofile, &signed(5, h5)).unwrap();
    assert_eq!((ans.state, ans.persisted, ans.persist_error), (DrivenCheckpointState::Accepted, false, None));
    assert!(!checkpoint_file::path_in(dir2.path()).exists());
}

// ---- 6. the LocalNet key is absent from every release build -----------------------------------------------------------------

/// ⭐ **`the_localnet_checkpoint_key_is_absent_from_every_release_build`** (D-231 §2 (5)), the shape of
/// `foundation_localnet_seed_is_unreachable_in_a_default_features_build`. A default-features build cannot resolve the LocalNet checkpoint key's
/// seed: its module is compiled only under the `localnet-checkpoint-signer` feature, no default or release profile enables it, and without it
/// no network's founder key set holds the key it derives. Fails by name if any of these stops being true.
#[cfg(not(feature = "localnet-checkpoint-signer"))]
#[test]
fn the_localnet_checkpoint_key_is_absent_from_every_release_build() {
    use tari_common::configuration::Network;
    assert!(!cfg!(feature = "localnet-checkpoint-signer"));
    // The seed is repeated here, in a TEST, so the check is by value: no policy on any network holds the key it derives.
    let seed: [u8; 32] = *b"AGC-LOCALNET-WORTHLESS-CKP-KEY-1";
    // Story 23.5: the published key is hybrid. Its SLH-DSA material is repeated here by value too.
    let mut slh_seed_material = [0u8; 48];
    slh_seed_material.copy_from_slice(&<sha2::Sha512 as sha2::Digest>::digest(b"AGC/v1/localnet-founder-slh")[..48]);
    let secret = HybridSecret { ed_seed: seed, slh_seed_material };
    let published = secret.public();
    for network in [Network::LocalNet, Network::TestNet, Network::MainNet] {
        let policy = CheckpointPolicy::for_network(network).expect("a default build has a founder policy on every network");
        let signed_by_it = Checkpoint { height: 1, block_hash: FixedHash::from([1; 32]), signatures: vec![sign_checkpoint(network, &agc_genesis_id(network), &secret, 1, &FixedHash::from([1; 32]))] };
        assert!(
            !matches!(policy.verify(&signed_by_it), Ok(())),
            "{network:?}: a default-features build accepts a checkpoint signed by the LocalNet seed's key"
        );
        assert_eq!(policy.precheck(&signed_by_it), Err(CheckpointError::UnknownKey), "{network:?}: and the published key is not in its set");
        let compiled = tari_transaction_components::consensus::ConsensusConstants::founder_checkpoint_keys(network);
        assert!(!compiled.contains(&published), "{network:?}: the compiled founder keys hold the LocalNet seed's key");
        assert!(compiled.iter().all(|k| k[..32] != published[..32] && k[32..] != published[32..]), "{network:?}: a compiled founder key holds a half of it");
        checkpoints::check_checkpoint_feature_network(network).expect("without the feature no network is refused");
        crate::chain_storage::agc_selector::check_start_network(network).expect("and the start gate passes");
    }
    // LocalNet's compiled set is exactly empty (inert) without the feature.
    assert!(tari_transaction_components::consensus::ConsensusConstants::founder_checkpoint_keys(Network::LocalNet).is_empty());
    // By source: the module is declared behind the feature, no default feature enables it, and only that module holds the seed.
    let declaration = include_str!("../../../consensus/mod.rs");
    let at = declaration.find("pub mod localnet_checkpoint_signer;").expect("the module declaration");
    assert!(
        declaration[..at].trim_end().ends_with("#[cfg(feature = \"localnet-checkpoint-signer\")]"),
        "the seed's module must be gated by the feature, on the line before its declaration"
    );
    let manifest = include_str!("../../../../Cargo.toml");
    let default_line = manifest.lines().find(|l| l.starts_with("default = ")).expect("the default features");
    assert!(!default_line.contains("localnet-checkpoint-signer"), "{default_line}");
    let node_manifest = include_str!("../../../../../../applications/agc_node/Cargo.toml");
    let node_default = node_manifest.lines().find(|l| l.starts_with("default = ")).expect("agc_node's default features");
    assert!(!node_default.contains("localnet-checkpoint-signer"), "{node_default}");
    // The seed's bytes are in `localnet_checkpoint_signer.rs` and nowhere else in the library's source, and the Foundation's seed is a different one.
    for (name, source) in [
        ("consensus/mod.rs", declaration),
        ("consensus/checkpoints.rs", include_str!("../../../consensus/checkpoints.rs")),
        ("consensus/checkpoint_file.rs", include_str!("../../../consensus/checkpoint_file.rs")),
        ("chain_storage/agc_selector.rs", include_str!("../../agc_selector.rs")),
    ] {
        assert!(!source.contains("AGC-LOCALNET-WORTHLESS-CKP"), "{name} holds the LocalNet checkpoint seed: it belongs in `localnet_checkpoint_signer.rs` only");
        assert!(!source.contains("AGC/v1/localnet-founder-slh"), "{name} holds the label of the LocalNet founder key's SLH-DSA half: it belongs in `localnet_checkpoint_signer.rs` only");
    }
    assert_ne!(b"AGC-LOCALNET-WORTHLESS-CKP-KEY-1".as_slice(), b"AGC-LOCALNET-WORTHLESS-FDN-KEY-1".as_slice());
    // The CI step that greps the release binary names this seed too.
    let script = include_str!("../../../../../../../testnet/scripts/check_no_localnet_seed.sh");
    let lib = include_str!("../../../../../../../testnet/scripts/lib.sh");
    assert!(lib.contains("CHECKPOINT_SEED=\"AGC-LOCALNET-WORTHLESS-CKP-KEY-1\""), "lib.sh names the seed the CI grep looks for");
    assert!(script.contains("$CHECKPOINT_SEED"), "and the script greps for it");
    assert!(lib.contains("CHECKPOINT_SLH_LABEL=\"AGC/v1/localnet-founder-slh\""), "lib.sh names the label the CI grep looks for");
    assert!(script.contains("$CHECKPOINT_SLH_LABEL"), "and the script greps for it too");
}

/// Under the feature: the published key IS LocalNet's founder key (1-of-1); a checkpoint it signs is taken by a LocalNet node through the submit
/// method; the key is in no other network's set; and every other network is refused, by name, before a database opens.
#[cfg(feature = "localnet-checkpoint-signer")]
#[test]
fn the_localnet_checkpoint_key_is_the_localnet_founder_key_under_its_feature_and_refuses_every_other_network() {
    use tari_common::configuration::Network;
    use crate::consensus::localnet_checkpoint_signer;
    let policy = CheckpointPolicy::for_network(Network::LocalNet).unwrap();
    assert_eq!(policy.threshold(), 1);
    // The published key's checkpoint verifies under LocalNet's own policy, over LocalNet's genesis.
    let hash = FixedHash::from([3; 32]);
    let cp = localnet_checkpoint_signer::sign(12, &hash);
    assert_eq!(policy.verify(&cp), Ok(()));
    assert_eq!(cp.signatures[0].key, localnet_checkpoint_signer::public_key());
    // ...and the same bytes verify under no other network's policy.
    for network in [Network::TestNet, Network::MainNet] {
        let other = CheckpointPolicy::for_network(network).unwrap();
        assert_ne!(other.verify(&cp), Ok(()), "{network:?}");
        assert!(!tari_transaction_components::consensus::ConsensusConstants::founder_checkpoint_keys(network).contains(&localnet_checkpoint_signer::public_key()));
        assert!(matches!(
            checkpoints::check_checkpoint_feature_network(network),
            Err(checkpoints::CheckpointPolicyError::LocalnetKeyOffLocalnet(_))
        ));
        let e = crate::chain_storage::agc_selector::check_start_network(network).unwrap_err();
        assert!(matches!(e, crate::chain_storage::agc_selector::ChainModelError::CheckpointKey(_)), "{network:?}: {e:?}");
        assert!(e.to_string().contains("LocalNet"), "{e}");
    }
    checkpoints::check_checkpoint_feature_network(Network::LocalNet).expect("LocalNet honours it");
    // A node started on LocalNet with the SHIPPED rules (no test policy) takes the published key's checkpoint, end to end.
    let (shared, a, _b) = fork_of_blocks(3, 2, 3);
    let dir = tempfile::tempdir().unwrap();
    let rules = BaseNodeConsensusManager::builder(NET).add_consensus_constants(ConsensusConstantsBuilder::new(NET).build()).build().unwrap();
    let host = ChainModelHost::start(NET, rules.clone(), dir.path(), LMDBConfig::default(), crate::proof_of_work::randomx_factory::RandomXFactory::default()).unwrap();
    host.apply_genesis().unwrap();
    apply_all(&host, &shared);
    apply_all(&host, &a);
    let h5 = FixedHash::from(a[1].header.hash_for_network(NET));
    let answer = host.submit_checkpoint(localnet_checkpoint_signer::sign(5, &h5).to_wire().unwrap()).unwrap();
    assert_eq!((answer.state, answer.persisted), (DrivenCheckpointState::Accepted, true));
    assert_eq!(rules.checkpoint_store().get(5), Some(h5));
}
