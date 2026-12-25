//! **Story 29.2: the first contacts are a file, not part of the program.**
//!
//! `seeds.toml`, beside the node's settings file, names peers to call first:
//!
//! ```toml
//! peer_seeds = ["<public key hex>::<multiaddr>"]
//! ```
//!
//! The program names none. The file is read once at each start and is added to `p2p.seeds.peer_seeds` of the settings.
//! Nothing writes or fetches it. A file that cannot be read or parsed stops the start, by name.
//!
//! The peer database outlives a start and remembers which peers were seeds, so a seed that is no longer named is
//! unmarked ([`retire_unnamed_seeds`]). Local policy: nothing consensus reads it.

use std::{
    collections::HashSet,
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    str::FromStr,
};

use log::*;
use serde::Deserialize;
use tari_comms::{
    PeerManager,
    peer_manager::{Peer, PeerFlags},
};
use tari_p2p::{PeerSeedsConfig, peer_seeds::SeedPeer};

const LOG_TARGET: &str = "c::bn::initialization";
pub const SEEDS_FILE_NAME: &str = "seeds.toml";

/// An unknown key is refused: a misspelt `peer_seeds` must not read as an empty list.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SeedsFile {
    #[serde(default)]
    peer_seeds: Vec<String>,
}

/// The seeds file that belongs to the settings file at `config_path`.
pub fn seeds_file_path(config_path: &Path) -> PathBuf {
    config_path.with_file_name(SEEDS_FILE_NAME)
}

/// The entries of the file at `path`; none if there is no file. Every entry is parsed here, so a wrong one is refused
/// with the file's name.
fn read(path: &Path) -> Result<Vec<String>, String> {
    let refuse = |why: String| format!("refused at start: {}: {why}", path.display());
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(refuse(e.to_string())),
    };
    let file: SeedsFile = toml::from_str(&text).map_err(|e| refuse(e.to_string()))?;
    for entry in &file.peer_seeds {
        SeedPeer::from_str(entry).map_err(|e| refuse(format!("peer_seeds entry {entry:?}: {e}")))?;
    }
    Ok(file.peer_seeds)
}

/// Adds what the seeds file beside `config_path` names to the seeds of the settings.
pub fn add_from_file(seeds: &mut PeerSeedsConfig, config_path: &Path) -> Result<(), String> {
    let path = seeds_file_path(config_path);
    let from_file = read(&path)?;
    info!(target: LOG_TARGET, "{} first contact(s) read from {}", from_file.len(), path.display());
    let mut all = std::mem::take(&mut seeds.peer_seeds).into_vec();
    all.extend(from_file);
    seeds.peer_seeds = all.into();
    Ok(())
}

/// Takes the seed mark off every stored peer that `seeds` no longer names. The peer itself stays.
///
/// With `dns_seeds` set nothing is done: the peers a name stood for are not known here when the name does not resolve.
pub async fn retire_unnamed_seeds(peer_manager: &PeerManager, seeds: &PeerSeedsConfig) -> Result<(), String> {
    if !seeds.dns_seeds.is_empty() {
        return Ok(());
    }
    let named = seeds
        .peer_seeds
        .iter()
        .map(|s| SeedPeer::from_str(s).map(|seed| Peer::from(seed).node_id))
        .collect::<Result<HashSet<_>, _>>()
        .map_err(|e| e.to_string())?;
    for mut peer in peer_manager.get_seed_peers().await.map_err(|e| e.to_string())? {
        if named.contains(&peer.node_id) {
            continue;
        }
        info!(target: LOG_TARGET, "{} is no longer named as a first contact", peer.node_id);
        peer.flags.remove(PeerFlags::SEED);
        peer_manager.add_or_update_peer(peer).await.map_err(|e| e.to_string())?;
    }
    Ok(())
}
