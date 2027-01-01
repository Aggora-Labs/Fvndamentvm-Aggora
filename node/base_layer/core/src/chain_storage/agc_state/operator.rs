// Copyright 2026. The AggoraCoin Project
//
// Story 2.6p (D-108): **the operator's repair / resync command, as a function of a store directory.** `agc_node` wraps it (it maps
// the errors to exit codes and prints the text); it lives here, beside the engine, so it can be tested against stores the engine's
// own test suite builds. It is generic over the payment validator for the same reason: the node passes `PaymentValidator`, a test
// passes its double. Nothing here is consensus, and nothing calls it but the offline command.
use std::path::Path;

use tari_common::configuration::Network;
use tari_storage::lmdb_store::LMDBConfig;

use super::{check_repair_allowed, AgcChainState, DiscardedBlock, PaymentCheck, RepairKind, RepairPlan};
use crate::{
    chain_storage::{agc_block_store::KeptBlockStore, atomic::LmdbAtomicStore},
    consensus::BaseNodeConsensusManager,
    proof_of_work::randomx_factory::RandomXFactory,
};

/// Why the command stopped; `agc_node` maps each to an exit code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RepairCommandError {
    /// The consensus rules could not be built.
    Config(String),
    /// A refusal that is a verdict on the request: nothing was written.
    Input(String),
    /// The store could not be opened or the repair failed.
    Database(String),
}

impl std::fmt::Display for RepairCommandError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RepairCommandError::Config(s) | RepairCommandError::Input(s) | RepairCommandError::Database(s) => f.write_str(s),
        }
    }
}

/// Renders a plan for a human: the range, the count, every hash up to a screenful, and what the marker said.
pub fn render_plan(plan: &RepairPlan) -> String {
    const ALL_UP_TO: usize = 100;
    const EDGE: usize = 10;
    let mut out = String::new();
    if plan.discards.is_empty() {
        out.push_str(&format!(
            "The chain state is at height {}. Rewinding to height {} would discard NO blocks.\n",
            plan.from_height, plan.to_height
        ));
    } else {
        out.push_str(&format!(
            "The chain state is at height {}. Rewinding to height {} would DISCARD {} block(s): heights {}..={}.\n",
            plan.from_height,
            plan.to_height,
            plan.discards.len(),
            plan.to_height + 1,
            plan.from_height
        ));
    }
    let line = |d: &DiscardedBlock| format!("  height {:>10}  {}\n", d.height, hex::encode(d.hash));
    if plan.discards.len() <= ALL_UP_TO {
        plan.discards.iter().for_each(|d| out.push_str(&line(d)));
    } else {
        plan.discards.iter().take(EDGE).for_each(|d| out.push_str(&line(d)));
        out.push_str(&format!("  ... {} more, every height in between ...\n", plan.discards.len() - 2 * EDGE));
        plan.discards.iter().rev().take(EDGE).rev().for_each(|d| out.push_str(&line(d)));
    }
    match &plan.marker {
        Some(m) => out.push_str(&format!("The poison marker says: {m}\n")),
        None => out.push_str("There is no poison marker: the store is not marked poisoned.\n"),
    }
    out
}

/// Opens the store at `dir`, which must exist (the command never creates one).
pub fn open_store(dir: &Path, config: LMDBConfig) -> Result<Box<LmdbAtomicStore>, RepairCommandError> {
    if !dir.exists() {
        return Err(RepairCommandError::Input(format!(
            "there is no AGC chain state at {}: nothing to repair",
            dir.display()
        )));
    }
    LmdbAtomicStore::open(dir, config)
        .map(Box::new)
        .map_err(|e| RepairCommandError::Database(format!("could not open the AGC chain state at {}: {e}", dir.display())))
}

/// `agc_node --repair-agc-state <height> [--confirm-repair <height>]`. Returns the text to print.
///
/// Without `confirm`, a dry run: it writes nothing. With it, the repair runs only if `confirm == height`, and the confirmation
/// is made from a fresh dry run so a chain that moved since it was read is refused. The node must be poisoned or stuck
/// ([`check_repair_allowed`]). After the engine's store has committed, the kept blocks above the new tip are forgotten; a failure
/// of THAT is a warning in the text, never an error, because the engine's store is authoritative and already consistent.
pub fn run_repair<V: PaymentCheck>(
    network: Network,
    dir: &Path,
    height: u64,
    confirm: Option<u64>,
    config: LMDBConfig,
    make_validator: &dyn Fn() -> Result<V, String>,
) -> Result<String, RepairCommandError> {
    let rules = || {
        BaseNodeConsensusManager::builder(network)
            .build()
            .map_err(|e| RepairCommandError::Config(e.to_string()))
    };
    let validator = || make_validator().map_err(|r| RepairCommandError::Database(format!("the payment validator could not be built: {r}")));
    let plan = AgcChainState::repair_plan(network, rules()?, open_store(dir, config.clone())?, validator()?, RandomXFactory::default(), height)
        .map_err(|e| RepairCommandError::Input(format!("the repair was refused, nothing was written: {e}")))?;
    let kind = check_repair_allowed(dir, &plan)
        .map_err(|e| RepairCommandError::Input(format!("the repair was refused, nothing was written: {e}")))?;
    let mut out = render_plan(&plan);
    if let RepairKind::Stuck(note) = &kind {
        out.push_str(&format!(
            "This node is STUCK: it was shown a heavier chain forking at height {} (its own tip was {}) that it will not switch to \
             because that is deeper than it follows. Rewinding to {}, at or below that fork point, lets it follow that chain again. \
             Nothing automatic does this: you are choosing to discard the blocks above.\n",
            note.fork_height, note.tip_height, plan.to_height
        ));
    }
    let Some(confirm) = confirm else {
        out.push_str(&format!(
            "\nThis was a DRY RUN: nothing was written. To do it, run the same command again with `--confirm-repair {height}`.\n"
        ));
        return Ok(out);
    };
    if confirm != height {
        return Err(RepairCommandError::Input(format!(
            "--confirm-repair names height {confirm} but --repair-agc-state names height {height}: nothing was discarded. \
             A mistyped height discards the wrong blocks irreversibly, so type the same number twice.\n{out}"
        )));
    }
    // DW-167: the confirmation is the DRY RUN'S, not a bare height. It carries the tip the plan saw, so a store whose chain
    // index moved between the plan and the repair is refused rather than rewound from somewhere else.
    let report = AgcChainState::repair_rewind(
        network,
        rules()?,
        open_store(dir, config)?,
        validator()?,
        RandomXFactory::default(),
        height,
        &plan.confirmation(),
    )
    .map_err(|e| RepairCommandError::Database(format!("the repair failed: {e}")))?;
    let cleared = match (&kind, report.cleared_marker.as_deref()) {
        (RepairKind::Stuck(_), None) => "its stuck note was removed".to_string(),
        (RepairKind::Stuck(_), Some(m)) => format!("its stuck note was removed and its poison marker was cleared (it said: {m})"),
        (RepairKind::Poisoned, m) => format!("its poison marker was cleared (it said: {})", m.unwrap_or("no marker")),
    };
    out.push_str(&format!(
        "\nREPAIRED: the chain state was rewound from height {} to {}, and {cleared}. Name peers on the chain you want in \
         `force_sync_peers` and restart the node: it syncs from them from there. Without that setting it may take the same blocks \
         back from a peer that still has them.\n",
        report.from_height, report.to_height
    ));
    out.push_str(&trim_kept_blocks(dir, report.to_height));
    Ok(out)
}

/// The two-store order (D-94 section 4): the engine's store has committed and is authoritative; the kept blocks a node serves to
/// peers are a derived copy, forgotten only now. A kill or a failure here leaves copies above the tip, which the host never serves
/// (it checks each against the chain index when it reads) and forgets at its next reorg, so the node is consistent either way.
fn trim_kept_blocks(dir: &Path, new_tip: u64) -> String {
    let Some(blocks_dir) = dir.parent().map(KeptBlockStore::dir_in).filter(|d| d.is_dir()) else {
        return "Kept blocks directory not found; nothing trimmed.\n".into();
    };
    match KeptBlockStore::in_directory(&blocks_dir).and_then(|mut kept| kept.truncate_above(new_tip)) {
        Ok(()) => format!("The kept blocks in {} above height {new_tip} were forgotten.\n", blocks_dir.display()),
        Err(e) => format!(
            "WARNING: the kept blocks in {} could not be trimmed above height {new_tip} ({e}). The chain state itself is repaired \
             and consistent: the kept blocks are a derived copy, served only when they match the chain index, and the next reorg \
             forgets them.\n",
            blocks_dir.display()
        ),
    }
}
