//  Copyright 2022. The Tari Project
//
//  Redistribution and use in source and binary forms, with or without modification, are permitted provided that the
//  following conditions are met:
//
//  1. Redistributions of source code must retain the above copyright notice, this list of conditions and the following
//  disclaimer.
//
//  2. Redistributions in binary form must reproduce the above copyright notice, this list of conditions and the
//  following disclaimer in the documentation and/or other materials provided with the distribution.
//
//  3. Neither the name of the copyright holder nor the names of its contributors may be used to endorse or promote
//  products derived from this software without specific prior written permission.
//
//  THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES,
//  INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
//  DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
//  SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR
//  SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY,
//  WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE
//  USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.

use std::path::PathBuf;

use clap::Parser;
use minotari_app_utilities::common_cli_args::CommonCliArgs;
use tari_common::configuration::{ConfigOverrideProvider, Network};

#[derive(Parser, Debug)]
// Story 28.7: the version names the commit, so a problem report does (`agc_report.sh` reads it).
#[clap(author, version = minotari_app_utilities::consts::APP_VERSION, about, long_about = None)]
#[clap(propagate_version = true)]
#[allow(clippy::struct_excessive_bools)]
pub struct Cli {
    #[clap(flatten)]
    pub common: CommonCliArgs,
    /// Create a default configuration file if it doesn't exist
    #[clap(long)]
    pub init: bool,
    /// Run in non-interactive mode, with no UI.
    #[clap(short, long, alias = "non-interactive", env = "TARI_NON_INTERACTIVE")]
    pub non_interactive_mode: bool,
    /// Watch a command in the non-interactive mode.
    #[clap(long)]
    pub watch: Option<String>,
    /// Run in test profile mode
    #[clap(long, alias = "profile")]
    pub profile_with_tokio_console: bool,
    /// Enable mining
    #[clap(long, env = "MINOTARI_NODE_ENABLE_MINING", alias = "enable-mining")]
    pub mining_enabled: bool,
    /// Keep a pruned record (no proofs) of every block below the rewind floor and drop the undo journals below it (Story 6.4, D-224). OFF by
    /// default. Local policy: this node then answers a request for a block below its floor `not_found("pruned below F")`.
    #[clap(long, env = "AGC_NODE_PRUNE_PROOFS")]
    pub prune_proofs: bool,
    /// Enable the gRPC server
    #[clap(long, env = "MINOTARI_NODE_ENABLE_GRPC", alias = "enable-grpc")]
    pub grpc_enabled: bool,
    /// GRPC address of base node
    #[clap(long, env = "MINOTARI_NODE_GRPC_ADDRESS")]
    pub grpc_address: Option<String>,
    /// Enable the second layer gRPC server
    #[clap(long, env = "MINOTARI_NODE_SECOND_LAYER_GRPC_ENABLED", alias = "enable-second-layer")]
    pub second_layer_grpc_enabled: bool,
    /// Disable the splash screen
    #[clap(long)]
    pub disable_splash_screen: bool,
    /// Print all TARI_* and MINOTARI_* environment variables and exit.
    /// Useful for verifying which environment variables are set before starting the node.
    #[clap(long)]
    pub print_env: bool,
    /// Story 16.31 (D-823): print the constants the node owns (for `--network`) as one JSON object and exit 0, before any database, socket, key or log
    /// file is opened. The ten-node harness reads its numbers from here.
    #[clap(long)]
    pub print_constants: bool,
    /// Story 28.7: print the genesis id of `--network` (64 hex characters) and exit 0, before any database, socket, key or log file is opened.
    /// The problem report reads it, so it has it when the node does not start.
    #[clap(long)]
    pub print_genesis_id: bool,
    /// Path to the libtor data directory. Only a node built with the opt-in `libtor` feature takes it (D-853); the default build refuses it.
    #[clap(short = 'z', long)]
    pub libtor_data_dir: Option<PathBuf>,
    /// Repair the AGC chain state by rewinding it to this height, then exit (Story 2.6d, DW-165). **Without
    /// `--confirm-repair` this is a dry run**: it prints exactly which blocks would be discarded and writes nothing.
    #[clap(long, value_name = "HEIGHT")]
    pub repair_agc_state: Option<u64>,
    /// Confirm a repair: must be the same height as `--repair-agc-state` (a mistyped height discards the wrong blocks, and
    /// that is irreversible).
    #[clap(long, value_name = "HEIGHT", requires = "repair_agc_state")]
    pub confirm_repair: Option<u64>,
    /// Story 2.6h (D-106 section 4 item 5), a switch since D-119: on a network that runs the AGC note model, start a FRESH AGC chain
    /// even though an unretired legacy database directory is present. Without it such a node refuses to start. Confirming abandons
    /// the legacy database: the next healthy start retires (deletes) it.
    #[clap(long)]
    pub confirm_fresh_genesis: bool,
}

impl ConfigOverrideProvider for Cli {
    /// Get the configuration property overrides for the given network. In case of duplicates, the final override
    /// added to the list will have preference.
    fn get_config_property_overrides(&self, network: &Network) -> Vec<(String, String)> {
        // Config file overrides
        let mut overrides = vec![("base_node.network".to_string(), network.to_string())];
        overrides.push(("base_node.override_from".to_string(), network.to_string()));
        overrides.push(("p2p.seeds.override_from".to_string(), network.to_string()));
        overrides.push(("auto_update.override_from".to_string(), network.to_string()));
        overrides.push(("metrics.override_from".to_string(), network.to_string()));
        // Command-line overrides
        let command_line_overrides = self.common.get_config_property_overrides(network);
        command_line_overrides.iter().for_each(|(k, v)| {
            replace_or_add_override(&mut overrides, k, v);
        });
        // Logical overrides based on command-line flags
        if self.mining_enabled {
            replace_or_add_override(&mut overrides, "base_node.mining_enabled", "true");
        }
        if self.prune_proofs {
            replace_or_add_override(&mut overrides, "base_node.prune_proofs", "true");
        }
        if let Some(ref addr) = self.grpc_address {
            replace_or_add_override(&mut overrides, "base_node.grpc_enabled", "true");
            replace_or_add_override(&mut overrides, "base_node.grpc_address", addr);
        } else if self.grpc_enabled {
            replace_or_add_override(&mut overrides, "base_node.grpc_enabled", "true");
        } else {
            // clippy
        }
        if self.second_layer_grpc_enabled {
            replace_or_add_override(&mut overrides, "base_node.grpc_enabled", "true");
            replace_or_add_override(&mut overrides, "base_node.second_layer_grpc_enabled", "true");
        }
        overrides
    }
}

fn replace_or_add_override(overrides: &mut Vec<(String, String)>, key: &str, value: &str) {
    if let Some(index) = overrides.iter().position(|(k, _)| k == key) {
        overrides.remove(index);
    }
    overrides.push((key.to_string(), value.to_string()));
}

#[cfg(test)]
mod story_12_23_tests {
    use clap::Parser;
    use tari_common::configuration::Network;

    use super::*;

    #[test]
    fn network_is_explicit_in_a_release() {
        let err = Network::resolve_unset(true, None).unwrap_err();
        assert!(err.contains("--network") && err.contains("AGC_NETWORK") && err.contains("config"), "{err}");
        assert_eq!(Network::resolve_unset(true, Some("localnet")).unwrap(), Network::LocalNet);
        // A development build keeps its convenient default.
        assert_eq!(Network::resolve_unset(false, None).unwrap(), Network::default());
    }

    #[test]
    fn presets_name_no_third_party() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../common/config/presets");
        let mut seen = 0;
        for entry in std::fs::read_dir(&dir).expect("presets dir") {
            let path = entry.unwrap().path();
            if path.extension().and_then(|e| e.to_str()) != Some("toml") {
                continue;
            }
            seen += 1;
            let text = std::fs::read_to_string(&path).unwrap();
            let live: Vec<&str> = text.lines().filter(|l| !l.trim_start().starts_with('#')).collect();
            let joined = live.join("\n");
            let mut rest = joined.as_str();
            while let Some(i) = rest.find("update_uris") {
                let after = &rest[i + "update_uris".len()..];
                let eq = after.find('=').expect("update_uris without =");
                let value_start = &after[eq + 1..];
                // Collect through the closing bracket, so a multi-line array is read whole.
                let end = value_start.find(']').expect("update_uris array not closed");
                let value: String = value_start[..=end].chars().filter(|c| !c.is_whitespace()).collect();
                assert_eq!(value, "[]", "{} names an update host: {value}", path.display());
                rest = &value_start[end..];
            }
            assert!(!text.to_lowercase().contains("taripulse"), "{} names taripulse", path.display());
        }
        assert!(seen >= 5, "found only {seen} presets");
    }

    /// **Story 21.32 (DW-14): no placeholder domain is in the node's defaults.** AGC does not own the domain the old RPC defaults named, and nothing dialled it;
    /// the one function that held it (and its one caller, in the Tari wallet crate the workspace excludes) is gone. The string and the function's name are built
    /// from two halves so this test does not contain what it forbids. `[CANDIDATE]` evidence about the files read, not a proof about a binary.
    #[test]
    fn story_21_32_no_placeholder_domain_is_in_the_defaults() {
        fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            for entry in std::fs::read_dir(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display())) {
                let entry = entry.unwrap();
                let path = entry.path();
                // `DirEntry::file_type` does not follow a symbolic link, so a linked directory cannot loop the walk.
                if entry.file_type().unwrap().is_dir() {
                    walk(&path, out);
                } else if matches!(path.extension().and_then(|e| e.to_str()), Some("rs") | Some("toml")) {
                    out.push(path);
                }
            }
        }
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        // Tari's wallet crate, which held the one caller, is not in this repository. If it ever returns, its `src` belongs in the list below.
        assert!(!root.join("../../base_layer/wallet").exists(), "base_layer/wallet is back: add its src to the directories this test reads");
        let mut files = Vec::new();
        for rel in [
            "../../common/src",
            "../../common/config/presets",
            "../../base_layer/p2p/src",
            "src",
        ] {
            let before = files.len();
            walk(&root.join(rel), &mut files);
            assert!(files.len() > before, "{rel}: read no file, so a moved directory cannot pass by reading none");
        }
        assert!(files.len() >= 50, "read only {} files: a moved directory must not pass by reading none", files.len());
        let domain = ["aggora", "coin.org"].concat();
        let function = ["wallet_get_default_", "seed_https_address"].concat();
        for path in &files {
            let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display())).to_lowercase();
            assert!(!text.contains(&domain), "{} names the placeholder domain", path.display());
            assert!(!text.contains(&function), "{} names the removed function", path.display());
        }
    }

    /// **Story 16.17 (DW-509, D-814 §5): the flag is GONE.** Its two routes (flag, environment variable) are unknown to the parser, and `--help` does not list it.
    /// It reached nothing (the chain state's setter is called by tests alone), so the node refused to start with it; a flag that is refused every time is
    /// removed, and the story that gives a retirement rule a way to be enforced (the retirement `H` is `u64::MAX` on every network today, so only the fixed
    /// block `R_b` retires) re-adds it with its wiring.
    #[test]
    fn enforce_retired_checkpoints_is_gone() {
        let err = Cli::try_parse_from(["agc_node", "--enforce-retired-checkpoints"]).unwrap_err();
        assert_eq!(err.kind(), clap::error::ErrorKind::UnknownArgument, "{err}");
        let help = <Cli as clap::CommandFactory>::command().render_long_help().to_string();
        assert!(!help.contains("enforce-retired-checkpoints"), "help still lists the flag");
        assert!(!help.contains("ENFORCE_RETIRED"), "help still names the environment variable");
    }
}
