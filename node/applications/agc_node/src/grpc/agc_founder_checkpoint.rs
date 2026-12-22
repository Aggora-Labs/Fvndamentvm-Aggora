// Copyright 2026. The AggoraCoin Project
//
// Story 21.31 (D-835, D-915): **`GetAgcFounderCheckpoint`, the founder checkpoint this node holds at the highest height**, as the signed wire bytes the
// operator's door (`SubmitAgcCheckpoint`, `agc_checkpoint.rs`) takes, so a wallet can verify it under its own copy of the founder keys. ADDITIVE and
// READ-ONLY: it reads the node's checkpoint store (`stored().held`, the SIGNED runtime entries, lowest first) and the tip, changes no state and no stored
// format, takes no lock but the store's read locks, and does not share the door's concurrency bound. It sits in the reachable-surface table (`surface.rs`).
// It is kept out of the server's trait impl so it is tested without building a node.
//
// ⛔ **Only a signed checkpoint is served.** The compiled-in list (`FOUNDER_COMPILED_CHECKPOINTS_*`) carries no signature, so a wallet could not check it,
// and is never served; a pending checkpoint (its block not downloaded yet) is not held, and is never served either. A node that holds none answers empty
// bytes. The request is empty and names nothing: every wallet sends the same bytes.
//
// ⛔ **I-10 (D-26).** The answer is at most `MAX_CHECKPOINT_WIRE_BYTES` (31,977 B; 8,025 B for one signer, the 1-of-1 set every network has), and it is
// the same bytes for every caller: no request can make it larger or make the node read more. Reads draw on the same concurrent-read bound as status reads.
//
// ⚠️ **`retired` is R_b alone.** The node retires binding checkpoints at `R = min(R_a, R_b)` (`docs/security/launch-security.md` A.1). The node's own
// `checkpoints_retired()` is reached only through the chain storage, so this route says `tip >= R_B_HEIGHT`. That equals the node's rule ONLY while `R_a`
// cannot fire, i.e. while `ConsensusConstants::agc_checkpoint_retirement_h` is `u64::MAX` on every network (no hashrate reaches it). The test
// `story_21_31_retired_is_r_b_alone_while_no_retirement_threshold_is_set` fails by name the day a real `H` ships. `[CANDIDATE]`; nothing clears I-9.
use std::sync::Arc;

use minotari_app_grpc::tari_rpc;
use tari_core::{
    chain_storage::chain_model_driver::ChainModelDriver,
    consensus::checkpoints::{Checkpoint, CheckpointStore},
};
use tonic::Status;

use super::agc_payments::{busy_reading, status_of, unimplemented, MAX_CONCURRENT_STATUS_CALLS, STATUS_CALLS};

/// `R_b`: the first block at which 90 % of the main curve is minted, block 7,650,100 on every network (`chain_storage/agc_state/retirement.rs`;
/// `story_4_4_r_b_is_block_7_650_100_and_agrees_with_the_replay` pins it, and this file's test replays it again).
pub const R_B_HEIGHT: u64 = 7_650_100;

/// Has a chain whose tip is `tip_height` reached `R_b`? A chain with no tip has not. Valid as the node's own rule only while no `R_a` can fire (the
/// module's header).
pub fn retired_at(tip_height: Option<u64>) -> bool {
    tip_height.is_some_and(|t| t >= R_B_HEIGHT)
}

/// The highest SIGNED checkpoint `store` holds, if any. The compiled-in entries and the pending set are not in `held`.
pub fn latest_signed(store: &CheckpointStore) -> Option<Checkpoint> {
    store.stored().held.into_iter().max_by_key(|c| c.height)
}

/// The answer, from what the store holds and the tip: a pure function, so it is tested with no node.
pub fn answer_of(store: &CheckpointStore, tip_height: Option<u64>) -> Result<tari_rpc::GetAgcFounderCheckpointResponse, Status> {
    let checkpoint = match latest_signed(store) {
        // A held checkpoint was decoded from, or checked against, this same form: a failure here is the node's own fault.
        Some(c) => c.to_wire().map_err(|e| Status::internal(format!("a held founder checkpoint has no wire form: {e}")))?,
        None => Vec::new(),
    };
    Ok(tari_rpc::GetAgcFounderCheckpointResponse { checkpoint, retired: retired_at(tip_height) })
}

/// `GetAgcFounderCheckpoint`: `store` is the node's own (`BaseNodeConsensusManager::checkpoint_store`), `driver` the AGC engine in the slot (`None`:
/// `UNIMPLEMENTED`, as every sibling).
pub async fn respond(
    driver: Option<Arc<dyn ChainModelDriver>>,
    store: &CheckpointStore,
) -> Result<tari_rpc::GetAgcFounderCheckpointResponse, Status> {
    respond_bounded(&STATUS_CALLS, MAX_CONCURRENT_STATUS_CALLS, driver, store).await
}

async fn respond_bounded(
    calls: &'static tokio::sync::Semaphore,
    bound: usize,
    driver: Option<Arc<dyn ChainModelDriver>>,
    store: &CheckpointStore,
) -> Result<tari_rpc::GetAgcFounderCheckpointResponse, Status> {
    let driver = driver.ok_or_else(unimplemented)?;
    let permit = calls.try_acquire().map_err(|_| busy_reading(bound))?;
    let tip = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        driver.tip()
    })
    .await
    .map_err(|e| Status::internal(format!("the founder-checkpoint task failed: {e}")))?
    .map_err(status_of)?;
    answer_of(store, tip.map(|t| t.height))
}

/// Story 21.31 (Story 21.13's pattern): what a lying node, or the rewriter on the wire, says on this route. Each takes the true answer and bends it.
#[cfg(feature = "localnet-lying-node")]
pub mod lies {
    use minotari_app_grpc::tari_rpc::GetAgcFounderCheckpointResponse;
    use tari_core::{
        chain_storage::authority_sig::HYBRID_KEY_BYTES,
        consensus::checkpoints::{CHECKPOINT_WIRE_HEADER_BYTES, MAX_CHECKPOINT_WIRE_BYTES},
    };

    /// The bytes of the wire form that hold the block hash (`height 8 | block_hash 32 | ...`).
    const BLOCK_HASH: std::ops::Range<usize> = 8..40;

    /// A checkpoint for another block: the hash flipped, the signatures kept, so they no longer verify over it. Nothing to bend in an empty answer.
    pub fn other_block(mut r: GetAgcFounderCheckpointResponse) -> GetAgcFounderCheckpointResponse {
        if let Some(hash) = r.checkpoint.get_mut(BLOCK_HASH) {
            hash.iter_mut().for_each(|b| *b ^= 0xFF);
        }
        r
    }

    /// A bad signature: one byte of the first signature's Ed25519 half flipped (the signature follows its 64-byte hybrid key; its Ed25519 half is first).
    pub fn bad_signature(mut r: GetAgcFounderCheckpointResponse) -> GetAgcFounderCheckpointResponse {
        if let Some(b) = r.checkpoint.get_mut(CHECKPOINT_WIRE_HEADER_BYTES + HYBRID_KEY_BYTES) {
            *b ^= 1;
        }
        r
    }

    /// An over-long field: zero bytes appended until it is one byte over the longest a checkpoint can be (an empty answer becomes 31,978 zero bytes).
    pub fn over_long(mut r: GetAgcFounderCheckpointResponse) -> GetAgcFounderCheckpointResponse {
        let len = r.checkpoint.len().max(MAX_CHECKPOINT_WIRE_BYTES) + 1;
        r.checkpoint.resize(len, 0);
        r
    }

    /// The field dropped: the node says it holds none.
    pub fn drop_checkpoint(mut r: GetAgcFounderCheckpointResponse) -> GetAgcFounderCheckpointResponse {
        r.checkpoint.clear();
        r
    }
}

#[cfg(test)]
mod tests {
    use tari_common::configuration::Network;
    use tari_core::{
        chain_storage::{agc_state::retirement::r_b_holds, authority_sig::HybridSecret},
        consensus::{
            checkpoint_file::CheckpointFile,
            checkpoints::{sign_checkpoint, CheckpointPolicy},
            BaseNodeConsensusManager,
        },
    };
    use tari_rpc::base_node_server::BaseNode;
    use tari_transaction_components::consensus::{ConsensusConstants, ConsensusConstantsBuilder};
    use tonic::Request;

    use super::*;
    use crate::{
        grpc::base_node_grpc_server::tests::{fixture, fixture_with_rules},
        grpc_method::GrpcMethod,
    };

    const NET: Network = Network::LocalNet;

    /// A throwaway founder key (Story 23.5: hybrid; the Ed25519 seed and SLH-DSA material made from its first byte, as `story_12_30`'s).
    fn secret() -> HybridSecret {
        HybridSecret { ed_seed: [7u8; 32], slh_seed_material: [7u8 ^ 0x40; 48] }
    }

    fn policy() -> CheckpointPolicy {
        CheckpointPolicy::new(NET, vec![secret().public()], 1).expect("a 1-of-1 LocalNet policy")
    }

    fn signed(policy: &CheckpointPolicy, height: u64, hash: u8) -> Checkpoint {
        let block_hash = tari_common_types::types::FixedHash::from([hash; 32]);
        let signature = sign_checkpoint(NET, policy.genesis(), &secret(), height, &block_hash);
        Checkpoint { height, block_hash, signatures: vec![signature] }
    }

    /// Puts `checkpoints` into `store` as HELD, signed, the way a node's restart does (`CheckpointFile::load`, which verifies each one): the store's
    /// own insert verbs are the crate's. The file is written in `checkpoint_file.rs`'s format (`magic | version | network | held | pending | records`); a
    /// change of that format fails the `restored_held` assertion below, by name.
    fn hold(dir: &std::path::Path, policy: &CheckpointPolicy, store: &CheckpointStore, checkpoints: &[Checkpoint]) {
        let mut file = b"AGC-CKPT".to_vec();
        file.push(2);
        file.push(NET.as_byte());
        file.extend_from_slice(&u32::try_from(checkpoints.len()).unwrap().to_le_bytes());
        file.extend_from_slice(&0u32.to_le_bytes());
        for c in checkpoints {
            let wire = c.to_wire().unwrap();
            file.extend_from_slice(&u16::try_from(wire.len()).unwrap().to_le_bytes());
            file.extend_from_slice(&wire);
        }
        let at = CheckpointFile::in_data_dir(dir, NET);
        std::fs::write(at.path(), file).unwrap();
        let report = at.load(policy, store).expect("the file reads");
        assert_eq!((report.restored_held, report.file_refused.as_deref()), (checkpoints.len(), None), "{report:?}: the checkpoint file's format moved");
    }

    fn rules_with(policy: CheckpointPolicy) -> BaseNodeConsensusManager {
        BaseNodeConsensusManager::builder(NET)
            .add_consensus_constants(ConsensusConstantsBuilder::new(NET).build())
            .with_checkpoint_policy(policy)
            .build()
            .expect("rules")
    }

    /// **T1 (spec item 15).** With none held the answer is empty; with two held it is the higher, whole, and its bytes decode (`Checkpoint::from_wire`)
    /// to the checkpoint that was held and verify under the node's policy; a compiled-in entry (no signature), even one higher than every signed one, is
    /// never served; a pending checkpoint is never served; the route is closed unless allowed; a node with no AGC state answers `UNIMPLEMENTED`; and the
    /// route's own code reaches neither the submit door nor its bound. Wrong behaviour each would let through: a route serving the compiled list (an
    /// unsigned claim a wallet cannot check), the lowest checkpoint (an older one), a pending one (not yet judged by the node), or a write path.
    #[tokio::test]
    async fn story_21_31_the_route_serves_the_latest_signed_checkpoint_and_nothing_else() {
        let policy = policy();
        let dir = tempfile::tempdir().unwrap();

        // The pure answer: none held, then a compiled entry alone, then two signed under a higher compiled one.
        let store = CheckpointStore::with_compiled(&[(9, [9u8; 32])]);
        assert_eq!(store.latest(), Some((9, tari_common_types::types::FixedHash::from([9u8; 32]))), "the control: the compiled entry is held");
        let r = answer_of(&store, Some(3)).unwrap();
        assert!(r.checkpoint.is_empty() && !r.retired, "a compiled-in entry carries no signature and is never served: {} bytes", r.checkpoint.len());
        assert!(answer_of(&CheckpointStore::default(), None).unwrap().checkpoint.is_empty(), "none held: empty");
        let (low, high) = (signed(&policy, 2, 2), signed(&policy, 4, 4));
        hold(dir.path(), &policy, &store, &[low.clone(), high.clone()]);
        let r = answer_of(&store, Some(4)).unwrap();
        assert_eq!(r.checkpoint.len(), 8_025, "one signer's checkpoint on the wire");
        let served = Checkpoint::from_wire(&r.checkpoint).expect("the served bytes are a checkpoint's wire form");
        assert_eq!(served, high, "the higher of the two signed ones, whole (never the compiled entry at 9)");
        policy.verify(&served).expect("it verifies under the node's own policy");

        // Through the server: the real host in the slot, the allow list, the node's own store.
        let rules = rules_with(policy.clone());
        let allow = vec![GrpcMethod::GetAgcFounderCheckpoint, GrpcMethod::SubmitAgcCheckpoint];
        let f = fixture_with_rules(true, false, allow, rules.clone());
        let ask = || Request::new(tari_rpc::GetAgcFounderCheckpointRequest {});
        let r = f.server.get_agc_founder_checkpoint(ask()).await.expect("served").into_inner();
        assert_eq!((r.checkpoint.len(), r.retired), (0, false), "a genesis-only node holds none and has not retired");
        // A checkpoint for a block not downloaded yet waits (pending), and is not served.
        let pending = signed(&policy, 3, 3).to_wire().unwrap();
        let taken = f
            .server
            .submit_agc_checkpoint(Request::new(tari_rpc::SubmitAgcCheckpointRequest { checkpoint: pending }))
            .await
            .expect("taken")
            .into_inner();
        assert_eq!(taken.state, tari_rpc::AgcCheckpointState::AgcCheckpointPending as i32);
        assert_eq!(rules.checkpoint_store().pending().len(), 1);
        assert!(f.server.get_agc_founder_checkpoint(ask()).await.unwrap().into_inner().checkpoint.is_empty(), "a pending checkpoint is not served");
        let other = tempfile::tempdir().unwrap();
        hold(other.path(), &policy, rules.checkpoint_store(), &[high.clone(), low]);
        let r = f.server.get_agc_founder_checkpoint(ask()).await.unwrap().into_inner();
        assert_eq!((Checkpoint::from_wire(&r.checkpoint).unwrap(), r.retired), (high, false), "the node's highest held, signed");
        // The same bytes for every caller.
        assert_eq!(f.server.get_agc_founder_checkpoint(ask()).await.unwrap().into_inner().checkpoint, r.checkpoint);

        // Closed unless allowed; a node with no AGC state is UNIMPLEMENTED, as its siblings.
        let closed = fixture(true, false, vec![GrpcMethod::GetVersion]);
        assert_eq!(closed.server.get_agc_founder_checkpoint(ask()).await.unwrap_err().code(), tonic::Code::PermissionDenied);
        let legacy = fixture(false, false, vec![GrpcMethod::GetAgcFounderCheckpoint]);
        assert_eq!(legacy.server.get_agc_founder_checkpoint(ask()).await.unwrap_err().code(), tonic::Code::Unimplemented);
        assert_eq!(respond(None, &store).await.unwrap_err().code(), tonic::Code::Unimplemented);

        // Read-only: the route's own code names neither the door, its bound, nor a write.
        let src = include_str!("agc_founder_checkpoint.rs");
        let live = &src[..src.find("\n#[cfg(feature = \"localnet-lying-node\")]").expect("the lies follow the route")];
        for token in ["submit_checkpoint", "CHECKPOINT_CALLS", ".write(", "note_signed", "mark_changed"] {
            assert!(!live.contains(token), "the read route reaches `{token}`");
        }
    }

    /// **Review P11 (Story 21.13's pattern of `node.arm(&[Lie::X])`).** With one signed checkpoint held, each of the four checkpoint lies, armed alone through the
    /// server's `Liar`, serves exactly the matching `lies::*` of the true answer, and disarming gives the true answer back. Wrong behaviour it would let through: a
    /// lie wired to the wrong bend, to no bend, or one that changes the node's own store.
    #[cfg(feature = "localnet-lying-node")]
    #[tokio::test]
    async fn story_21_31_each_checkpoint_lie_serves_its_bend_of_the_true_answer() {
        use crate::lying_node::{Liar, Lie};
        let policy = policy();
        let rules = rules_with(policy.clone());
        let allow = vec![GrpcMethod::GetAgcFounderCheckpoint];
        let mut f = fixture_with_rules(true, false, allow, rules.clone());
        let dir = tempfile::tempdir().unwrap();
        hold(dir.path(), &policy, rules.checkpoint_store(), &[signed(&policy, 2, 2)]);
        let ask = || Request::new(tari_rpc::GetAgcFounderCheckpointRequest {});
        let honest = f.server.get_agc_founder_checkpoint(ask()).await.expect("served").into_inner();
        assert_eq!(honest.checkpoint.len(), 8_025, "the control: one signed checkpoint is served");
        type Bend = fn(tari_rpc::GetAgcFounderCheckpointResponse) -> tari_rpc::GetAgcFounderCheckpointResponse;
        let cases: [(Lie, Bend); 4] = [
            (Lie::CheckpointOtherBlock, lies::other_block),
            (Lie::CheckpointBadSignature, lies::bad_signature),
            (Lie::CheckpointOverLong, lies::over_long),
            (Lie::DropCheckpoint, lies::drop_checkpoint),
        ];
        for (lie, bend) in cases {
            f.server.liar = Liar::new([lie], None);
            let bent = f.server.get_agc_founder_checkpoint(ask()).await.expect("served").into_inner();
            assert_eq!(bent, bend(honest.clone()), "{lie:?}");
            assert_ne!(bent, honest, "{lie:?} changed the answer");
        }
        assert_eq!(lies::over_long(honest.clone()).checkpoint.len(), 31_978);
        assert!(lies::drop_checkpoint(honest.clone()).checkpoint.is_empty());
        f.server.liar = Liar::new([], None);
        assert_eq!(f.server.get_agc_founder_checkpoint(ask()).await.unwrap().into_inner(), honest, "the lies changed nothing in the node");
    }

    /// The route's `retired` is `tip >= R_b`, which is the node's own rule ONLY while no `R_a` can fire: this fails, by name, the day a network's
    /// retirement threshold `H` is no longer `u64::MAX`, and the route must then read the node's own `checkpoints_retired`. It also replays the emission
    /// to show `R_B_HEIGHT` is where the node's `r_b_holds` first holds. Wrong behaviour it would let through: a wallet told "not retired" by a node that has
    /// retired at `R_a`, or an `R_B_HEIGHT` off by one.
    #[test]
    fn story_21_31_retired_is_r_b_alone_while_no_retirement_threshold_is_set() {
        for network in [Network::MainNet, Network::TestNet, Network::LocalNet] {
            assert_eq!(
                ConsensusConstants::agc_checkpoint_retirement_h(network),
                u64::MAX,
                "{network:?} has a retirement threshold H: R_a can fire, so `retired` must read the node's own checkpoints_retired()"
            );
        }
        assert!(!retired_at(None) && !retired_at(Some(0)) && !retired_at(Some(R_B_HEIGHT - 1)));
        assert!(retired_at(Some(R_B_HEIGHT)) && retired_at(Some(u64::MAX)));
        let mut generated = 0u128;
        for _ in 1..R_B_HEIGHT {
            generated += phase1_math::block_reward(generated);
        }
        assert!(!r_b_holds(generated), "R_b is not below block {R_B_HEIGHT}");
        assert!(r_b_holds(generated + phase1_math::block_reward(generated)), "R_b is block {R_B_HEIGHT}");
    }
}
