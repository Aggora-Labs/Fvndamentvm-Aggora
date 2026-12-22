// Copyright 2026. The AggoraCoin Project
//
// Story 12.30 (D-231): **`submit-checkpoint`, the node console's door for a signed founder checkpoint** (the CLI subcommand of `agc_node`;
// `--watch "submit-checkpoint <hex>"` runs it without a console). It calls the SAME driver verb the gRPC method calls, so the two cannot judge
// a checkpoint differently: the cheap chain checks first, then the signature checks (one hybrid check for each signature carried, at most
// `MAX_CHECKPOINT_SIGNATURES`; the cost is stated in `grpc/agc_checkpoint.rs`), then held / kept pending / refused, and the node's
// checkpoint file is written before this prints "accepted".
//
// The checkpoint is made by the signing tool (`agc_checkpoint sign`), which prints its wire form as hex. A checkpoint only chooses between
// branches; it cannot move a coin (I-8).
use anyhow::{Error, anyhow};
use async_trait::async_trait;
use clap::Parser;
use tari_core::chain_storage::chain_model_driver::{DrivenCheckpoint, DrivenCheckpointState};

use super::{CommandContext, HandleCommand};
use crate::commands::parser::FromHex;

/// Offer this node one signed founder checkpoint (hex, as `agc_checkpoint sign` prints it)
#[derive(Debug, Parser)]
pub struct Args {
    /// The checkpoint's wire form as hex: height (8 bytes LE) | block hash (32) | signature count (1, at most 4) | each signature's key (64) and signature (7,920)
    checkpoint: FromHex<Vec<u8>>,
}

#[async_trait]
impl HandleCommand<Args> for CommandContext {
    async fn handle_command(&mut self, args: Args) -> Result<(), Error> {
        let driver = self
            .chain_model
            .driver()
            .ok_or_else(|| anyhow!("this node runs no AGC chain model, so there is nothing to checkpoint"))?;
        let wire = args.checkpoint.0;
        // The verb waits on the chain-model thread, so it is not run on the console's own.
        let answer = tokio::task::spawn_blocking(move || driver.submit_checkpoint(wire))
            .await
            .map_err(|e| anyhow!("the checkpoint task failed: {e}"))?;
        match answer {
            Ok(answer) => {
                println!("{}", describe(&answer));
                Ok(())
            },
            Err(e) => Err(anyhow!("founder checkpoint refused: {e}")),
        }
    }
}

/// What the operator is told. The persistence line is never left out: a checkpoint that is held but not on disk does not survive a restart.
pub fn describe(answer: &DrivenCheckpoint) -> String {
    let what = match answer.state {
        DrivenCheckpointState::Accepted => "ACCEPTED: held. A reorg that would unwind this block is refused (subject to the work-parity guard).",
        DrivenCheckpointState::AlreadyHeld => "ALREADY HELD: this block was already a held checkpoint; nothing changed.",
        DrivenCheckpointState::Pending => {
            "PENDING: this node has not downloaded that block yet. Its signature verified on admission; it is kept and judged again on every new tip."
        },
        DrivenCheckpointState::AdvisoryAgrees => "ADVISORY: binding checkpoints have retired; it agrees with the chain this node follows and binds nothing.",
        DrivenCheckpointState::AdvisoryDisagrees => {
            "ADVISORY: binding checkpoints have retired; it DISAGREES with the chain this node follows, which the node keeps following."
        },
    };
    match (&answer.persist_error, answer.persisted) {
        (Some(why), _) => format!("{what}\nNOT SAVED: the checkpoint file could not be written ({why}). It is held in memory only and is lost if this node stops."),
        (None, true) => format!("{what}\nSaved: the checkpoint file is up to date, so a restart keeps it."),
        (None, false) => format!("{what}\nNOT SAVED: this node keeps no checkpoint file. It is held in memory only and is lost if this node stops."),
    }
}

#[cfg(test)]
mod tests {
    use std::str::FromStr;

    use super::*;
    use crate::commands::command::{Args as CommandArgs, Command};

    /// The command parses from the console's line, with the hex whole.
    #[test]
    fn story_12_30_the_console_command_parses_a_hex_checkpoint() {
        // One hybrid signature's checkpoint is 8,025 bytes (Story 23.5).
        let line = format!("submit-checkpoint {}", "ab".repeat(8_025));
        let parsed = CommandArgs::from_str(&line).expect("parses");
        match parsed.command {
            Command::SubmitCheckpoint(args) => assert_eq!(args.checkpoint.0, vec![0xab; 8_025]),
            other => panic!("{other:?}"),
        }
        assert!(CommandArgs::from_str("submit-checkpoint not-hex").is_err());
        assert!(Command::variants().contains(&"submit-checkpoint".to_string()));
    }

    /// The operator is always told whether the checkpoint reached the disk, in each of the three ways it can fail to or succeed in doing so.
    #[test]
    fn story_12_30_the_answer_always_says_whether_it_was_saved() {
        let mk = |state, persisted, persist_error: Option<&str>| DrivenCheckpoint { state, persisted, persist_error: persist_error.map(str::to_string) };
        assert!(describe(&mk(DrivenCheckpointState::Accepted, true, None)).contains("Saved"));
        let lost = describe(&mk(DrivenCheckpointState::Accepted, false, Some("disk full")));
        assert!(lost.contains("NOT SAVED") && lost.contains("disk full"), "{lost}");
        assert!(describe(&mk(DrivenCheckpointState::Pending, false, None)).contains("NOT SAVED"));
        for state in [
            DrivenCheckpointState::Accepted,
            DrivenCheckpointState::AlreadyHeld,
            DrivenCheckpointState::Pending,
            DrivenCheckpointState::AdvisoryAgrees,
            DrivenCheckpointState::AdvisoryDisagrees,
        ] {
            assert!(!describe(&mk(state, true, None)).is_empty());
        }
    }
}
