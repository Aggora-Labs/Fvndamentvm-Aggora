// Copyright 2026. The AggoraCoin Project
//
// Story 20.15a (D-834, N-4 first half, E14): **anchors.** The node keeps, on disk, the two to four peers it DIALLED that served it well, and
// after a restart `tari_comms_dht`'s connectivity actor dials them FIRST (`DhtConfig::anchor_peers`), so that a restart is not the moment
// an attacker who connects in takes the node's connections.
//
// ## What an anchor is
//
// A peer this node DIALLED (an outbound connection: never an inbound peer, never one that only claimed an address), whose connection has
// stayed up for [`MIN_UPTIME`], that is not banned (the comms ban or AGC's own), ranked first by the proven ledger (it delivered a block this
// node applied, Story 20.5) and then by the age of the connection. At most [`MAX_ANCHORS`] are kept. A peer already kept stays until a
// better one displaces it, it is banned, or [`FAILS_TO_DROP`] dials in a row fail with no connection between (so the loss of a network
// does not empty the list in one start, and a peer that is gone does not sit there for ever). So the last good ones are kept even while
// they are disconnected, up to the cap.
//
// ## The file (a file of its own, `agc_anchors.dat`)
//
// Not a section of `agc_standing.dat`: that file is version 1, bounded by its three tables and holds time-bounded rows; an anchor has no
// time, and a separate file means a damaged anchor file cannot cost the node its bans, and the standing file's format does not move.
// It reuses the SAME writer (`agc_standing::write_atomic`: temp file, fsync, rename, directory fsync, symlink refused) and the same
// checksum. `magic "AGC-ANCH" 8 | version 1 | network 1 | key length 1 | count 1 | keys | FNV-1a 8`. Strict: exact length, a count over
// [`MAX_ANCHORS`] refused before any key is read, no duplicate, and a file over [`MAX_FILE_BYTES`] refused unread. A corrupt, foreign or
// hostile file is refused BY NAME in the log (ERROR) and the node starts with no anchors, never by panic. A write that fails is a WARN and
// never stops the node.
//
// ## When it is written
//
// When the list changes (checked every [`CHECK_INTERVAL`], never every tick of the connection pool) and once more at shutdown, from the
// list as it last stood (not recomputed while connections close). The peer table (`peers` database) keeps each anchor's addresses; an
// anchor the table no longer knows costs nothing.
use std::{
    collections::HashMap,
    fs,
    io,
    path::{Path, PathBuf},
    time::Duration,
};

use log::*;
use tari_comms::{
    connection_manager::ConnectionDirection,
    connectivity::{ConnectivityEvent, ConnectivityRequester},
    peer_manager::{NodeId, PeerManager},
};
use tari_shutdown::ShutdownSignal;

use crate::agc_standing::{fnv1a, sweep_temp_files, write_atomic};

const LOG_TARGET: &str = "agc::anchors";

/// The file's name inside the node's data directory.
pub const FILE_NAME: &str = "agc_anchors.dat";
/// The most anchors kept (the story's "two to four").
pub const MAX_ANCHORS: usize = 4;
/// A dialled connection must have been up this long to count as having served the node.
pub const MIN_UPTIME: Duration = Duration::from_secs(10 * 60);
/// Failed dials in a row, with no connection between, after which an anchor is dropped.
pub const FAILS_TO_DROP: u8 = 3;
/// How often the list is recomputed (and written, if it changed).
pub const CHECK_INTERVAL: Duration = Duration::from_secs(60);

const MAGIC: &[u8; 8] = b"AGC-ANCH";
const VERSION: u8 = 1;
/// `magic 8 | version 1 | network 1 | key length 1 | count 1`.
const HEADER_BYTES: usize = 8 + 1 + 1 + 1 + 1;
const TRAILER_BYTES: usize = 8;
/// **The file's largest size** (listed in `testnet/results/story-16-36/inventory.md`): the header, [`MAX_ANCHORS`] node ids, the trailer.
pub const MAX_FILE_BYTES: u64 = (HEADER_BYTES + MAX_ANCHORS * NODE_ID_BYTES + TRAILER_BYTES) as u64;
const NODE_ID_BYTES: usize = NodeId::byte_size();

/// One connection the node holds, as the ranking reads it.
#[derive(Debug, Clone)]
pub struct Seen {
    pub node_id: NodeId,
    pub outbound: bool,
    pub connected: bool,
    pub age: Duration,
}

/// The peers that qualify now, best first: dialled, connected, up for [`MIN_UPTIME`], not banned; proven ones first, then the oldest.
pub fn qualified(seen: &[Seen], is_proven: impl Fn(&NodeId) -> bool, is_banned: impl Fn(&NodeId) -> bool) -> Vec<NodeId> {
    let mut good: Vec<&Seen> = seen
        .iter()
        .filter(|s| s.outbound && s.connected && s.age >= MIN_UPTIME && !is_banned(&s.node_id))
        .collect();
    good.sort_by(|a, b| is_proven(&b.node_id).cmp(&is_proven(&a.node_id)).then(b.age.cmp(&a.age)).then(a.node_id.cmp(&b.node_id)));
    let mut out: Vec<NodeId> = Vec::new();
    for s in good {
        if !out.contains(&s.node_id) {
            out.push(s.node_id.clone());
        }
    }
    out
}

/// Whether a failed dial of an anchor counts against it: only while the node holds at least one OTHER live dialled connection. With none, the node's
/// uplink is down (an outage at restart fails every dial) and no anchor is to blame.
pub fn failure_counts(other_live_outbound: usize) -> bool {
    other_live_outbound >= 1
}

/// The kept anchors, best first.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct AnchorSet {
    kept: Vec<NodeId>,
    fails: HashMap<NodeId, u8>,
}

impl AnchorSet {
    pub fn from_ids(ids: Vec<NodeId>) -> Self {
        let mut kept = Vec::new();
        for id in ids {
            if kept.len() < MAX_ANCHORS && !kept.contains(&id) {
                kept.push(id);
            }
        }
        Self { kept, fails: HashMap::new() }
    }

    pub fn ids(&self) -> &[NodeId] {
        &self.kept
    }

    /// Takes the peers that qualify now (best first). The new list is those, then the ones already kept that still stand (not banned), cut to
    /// [`MAX_ANCHORS`]. Returns whether the list changed.
    pub fn refresh(&mut self, qualified: &[NodeId], is_banned: impl Fn(&NodeId) -> bool) -> bool {
        let mut next: Vec<NodeId> = Vec::new();
        for id in qualified.iter().chain(self.kept.iter()) {
            if next.len() < MAX_ANCHORS && !next.contains(id) && !is_banned(id) {
                next.push(id.clone());
            }
        }
        for id in qualified {
            self.fails.remove(id);
        }
        self.fails.retain(|id, _| next.contains(id));
        let changed = next != self.kept;
        self.kept = next;
        changed
    }

    /// Drops every kept anchor `pred` holds for (the peer table no longer knows it: it would never be dialled, so never fail). Returns whether any went.
    pub fn drop_where(&mut self, pred: impl Fn(&NodeId) -> bool) -> bool {
        let before = self.kept.len();
        self.kept.retain(|id| !pred(id));
        let kept = &self.kept;
        self.fails.retain(|id, _| kept.contains(id));
        self.kept.len() != before
    }

    /// A dial of `id` failed. Returns whether it was dropped for it.
    pub fn failed(&mut self, id: &NodeId) -> bool {
        if !self.kept.contains(id) {
            return false;
        }
        let n = self.fails.entry(id.clone()).or_insert(0);
        *n = n.saturating_add(1);
        if *n >= FAILS_TO_DROP {
            self.fails.remove(id);
            self.kept.retain(|k| k != id);
            return true;
        }
        false
    }

    /// `id` connected: its failures in a row are forgotten.
    pub fn connected(&mut self, id: &NodeId) {
        self.fails.remove(id);
    }
}

fn stash() -> &'static std::sync::Mutex<HashMap<PathBuf, Vec<NodeId>>> {
    static STASH: std::sync::OnceLock<std::sync::Mutex<HashMap<PathBuf, Vec<NodeId>>>> = std::sync::OnceLock::new();
    STASH.get_or_init(Default::default)
}

/// The file of one node.
#[derive(Debug, Clone)]
pub struct AnchorFile {
    path: PathBuf,
    network: u8,
}

impl AnchorFile {
    pub fn in_data_dir(data_dir: &Path, network: tari_common::configuration::Network) -> Self {
        Self { path: data_dir.join(FILE_NAME), network: network.as_byte() }
    }

    #[cfg(test)]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Writes the anchors, whole.
    pub fn save(&self, anchors: &[NodeId]) -> io::Result<()> {
        let bytes = encode(self.network, anchors)?;
        write_atomic(&self.path, &bytes).map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", self.path.display())))
    }

    /// Reads the anchors. A file that is not there is `Ok(empty)`; anything wrong with it is `Err(why)` and the node has no anchors.
    pub fn load(&self) -> Result<Vec<NodeId>, String> {
        sweep_temp_files(&self.path);
        let meta = match fs::symlink_metadata(&self.path) {
            Ok(m) => m,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(format!("{} could not be inspected: {e}", self.path.display())),
        };
        if !meta.is_file() {
            return Err(format!("{} is not a plain file (a symlink or a directory is never followed)", self.path.display()));
        }
        if meta.len() > MAX_FILE_BYTES {
            return Err(format!("{} is {} bytes, over the {MAX_FILE_BYTES} this node reads", self.path.display(), meta.len()));
        }
        let bytes = fs::read(&self.path).map_err(|e| format!("{} could not be read: {e}", self.path.display()))?;
        decode(self.network, &bytes)
    }

    /// [`load`](Self::load), the outcome said in the log. Never fails the start: a refused file means no anchors.
    pub fn load_and_log(&self) -> Vec<NodeId> {
        let ids = self.load_and_log_once();
        stash().lock().expect("stash").insert(self.path.clone(), ids.clone());
        ids
    }

    /// What [`load_and_log`](Self::load_and_log) read at start-up, taken once, so the file is read (and a refusal logged) once.
    pub fn take_loaded(&self) -> Vec<NodeId> {
        stash().lock().expect("stash").remove(&self.path).unwrap_or_default()
    }

    fn load_and_log_once(&self) -> Vec<NodeId> {
        match self.load() {
            Ok(ids) => {
                if !ids.is_empty() {
                    info!(target: LOG_TARGET, "{} anchor peer(s) read from {}: they are dialled first", ids.len(), self.path.display());
                }
                ids
            },
            Err(why) => {
                error!(target: LOG_TARGET, "the anchors file was REFUSED and no anchor is used: this node starts with none: {why}");
                Vec::new()
            },
        }
    }
}

fn encode(network: u8, anchors: &[NodeId]) -> io::Result<Vec<u8>> {
    if anchors.len() > MAX_ANCHORS {
        return Err(io::Error::other("more anchors than the cap: not written"));
    }
    if anchors.iter().enumerate().any(|(i, a)| anchors[..i].contains(a)) {
        return Err(io::Error::other("an anchor is named twice: not written"));
    }
    let mut out = Vec::with_capacity(HEADER_BYTES + anchors.len() * NODE_ID_BYTES + TRAILER_BYTES);
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&[VERSION, network, NODE_ID_BYTES as u8, anchors.len() as u8]);
    for id in anchors {
        let key = tari_utilities::ByteArray::as_bytes(id);
        if key.len() != NODE_ID_BYTES {
            return Err(io::Error::other("an anchor is not a node id: not written"));
        }
        out.extend_from_slice(key);
    }
    let sum = fnv1a(&out);
    out.extend_from_slice(&sum.to_le_bytes());
    Ok(out)
}

fn decode(network: u8, bytes: &[u8]) -> Result<Vec<NodeId>, String> {
    if bytes.len() < HEADER_BYTES + TRAILER_BYTES {
        return Err(format!("the anchors file is {} bytes, fewer than the {} of an empty one", bytes.len(), HEADER_BYTES + TRAILER_BYTES));
    }
    if &bytes[..8] != MAGIC {
        return Err("the anchors file is not one (bad magic)".to_string());
    }
    if bytes[8] != VERSION {
        return Err(format!("the anchors file is version {} (this node reads version {VERSION})", bytes[8]));
    }
    if bytes[9] != network {
        return Err(format!("the anchors file was written for network byte {} but this node is on byte {network}", bytes[9]));
    }
    if usize::from(bytes[10]) != NODE_ID_BYTES {
        return Err(format!("the anchors file's keys are {} bytes, a node id is {NODE_ID_BYTES}", bytes[10]));
    }
    let count = usize::from(bytes[11]);
    if count > MAX_ANCHORS {
        return Err(format!("the anchors file names {count} anchors, over the cap of {MAX_ANCHORS}"));
    }
    let expected = HEADER_BYTES + count * NODE_ID_BYTES + TRAILER_BYTES;
    if bytes.len() != expected {
        return Err(format!("the anchors file is {} bytes but its header names rows that make {expected}", bytes.len()));
    }
    let (body, trailer) = bytes.split_at(bytes.len() - TRAILER_BYTES);
    if fnv1a(body) != u64::from_le_bytes(trailer.try_into().expect("8 bytes")) {
        return Err("the anchors file's checksum does not match (corrupt)".to_string());
    }
    let mut out: Vec<NodeId> = Vec::with_capacity(count);
    for chunk in body[HEADER_BYTES..].chunks_exact(NODE_ID_BYTES) {
        let id = NodeId::try_from(chunk).map_err(|e| format!("the anchors file holds a key that is not a node id: {e}"))?;
        if out.contains(&id) {
            return Err("the anchors file names a peer twice".to_string());
        }
        out.push(id);
    }
    Ok(out)
}

/// What the node knows of a peer by its id bytes, read from AGC's own tables. They are handed in (built in `agc_peer_sync.rs`, where the
/// node's AGC types already live), so this file names no `agc_service` type (the reachability guard of Story 2.6c).
#[derive(Clone)]
pub struct Probes {
    /// Has the peer delivered a block this node applied (the proven ledger)?
    pub is_proven: std::sync::Arc<dyn Fn(&[u8]) -> bool + Send + Sync>,
    /// Does AGC's own ban ledger hold the peer?
    pub is_banned: std::sync::Arc<dyn Fn(&[u8]) -> bool + Send + Sync>,
}

/// Keeps the anchors current: recomputed every [`CHECK_INTERVAL`], failed dials counted, written when the list changes and once more at
/// shutdown. `initial` is what the file held at start. Ends when `shutdown` fires.
pub fn start(
    file: AnchorFile,
    initial: Vec<NodeId>,
    mut connectivity: ConnectivityRequester,
    peer_manager: std::sync::Arc<PeerManager>,
    probes: Probes,
    mut shutdown: ShutdownSignal,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut set = AnchorSet::from_ids(initial);
        let mut events = connectivity.get_event_subscription();
        let mut interval = tokio::time::interval(CHECK_INTERVAL);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut dirty = false;
        let mut events_closed = false;
        loop {
            enum Woke {
                Tick,
                Event,
                Stop,
            }
            let woke = tokio::select! {
                _ = interval.tick() => Woke::Tick,
                event = async {
                    if events_closed {
                        std::future::pending().await
                    } else {
                        events.recv().await
                    }
                } => {
                    match &event {
                        Ok(ConnectivityEvent::PeerConnectFailed(id)) => {
                            // A failure counts only while the node still has another live dialled peer: with none, the uplink is the likelier fault
                            let others = match connectivity.get_active_connections().await {
                                Ok(conns) => conns
                                    .iter()
                                    .filter(|c| c.direction() == ConnectionDirection::Outbound && c.is_connected() && c.peer_node_id() != id)
                                    .count(),
                                Err(_) => 0,
                            };
                            if failure_counts(others) {
                                dirty |= set.failed(id);
                            }
                        },
                        Ok(ConnectivityEvent::PeerConnected(conn)) => set.connected(conn.peer_node_id()),
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => events_closed = true,
                        _ => {},
                    }
                    Woke::Event
                },
                _ = &mut shutdown => Woke::Stop,
            };
            let done = matches!(woke, Woke::Stop);
            if matches!(woke, Woke::Tick) {
                let seen: Vec<Seen> = match connectivity.get_active_connections().await {
                    Ok(conns) => conns
                        .iter()
                        .map(|c| Seen {
                            node_id: c.peer_node_id().clone(),
                            outbound: c.direction() == ConnectionDirection::Outbound,
                            connected: c.is_connected(),
                            age: c.age(),
                        })
                        .collect(),
                    Err(_) => Vec::new(),
                };
                let mut banned = std::collections::HashSet::new();
                for id in seen.iter().map(|s| &s.node_id).chain(set.ids()) {
                    let by_comms = peer_manager.is_peer_banned(id).await.unwrap_or(false);
                    let by_agc = (probes.is_banned)(tari_utilities::ByteArray::as_bytes(id));
                    if by_comms || by_agc {
                        banned.insert(id.clone());
                    }
                }
                let mut unknown = std::collections::HashSet::new();
                for id in set.ids() {
                    if !peer_manager.exists_node_id(id).await.unwrap_or(true) {
                        unknown.insert(id.clone());
                    }
                }
                dirty |= set.drop_where(|id| unknown.contains(id));
                let q = qualified(&seen, |id| (probes.is_proven)(tari_utilities::ByteArray::as_bytes(id)), |id| banned.contains(id));
                dirty |= set.refresh(&q, |id| banned.contains(id));
            }
            if dirty && !matches!(woke, Woke::Event) {
                let (f, ids) = (file.clone(), set.ids().to_vec());
                match tokio::task::spawn_blocking(move || f.save(&ids)).await {
                    Ok(Ok(())) => dirty = false,
                    Ok(Err(e)) => warn!(target: LOG_TARGET, "could not write the anchors file ({e}); the node carries on, and retries"),
                    Err(e) => warn!(target: LOG_TARGET, "the anchors file write did not finish ({e})"),
                }
            }
            if done {
                break;
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use tari_common::configuration::Network;

    use super::*;

    const NET: Network = Network::LocalNet;

    fn id(i: u32) -> NodeId {
        let mut v = vec![0u8; NODE_ID_BYTES];
        v[..4].copy_from_slice(&i.to_be_bytes());
        NodeId::try_from(v.as_slice()).unwrap()
    }

    fn seen(i: u32, outbound: bool, connected: bool, age_min: u64) -> Seen {
        Seen { node_id: id(i), outbound, connected, age: Duration::from_secs(age_min * 60) }
    }

    fn file(dir: &tempfile::TempDir) -> AnchorFile {
        AnchorFile::in_data_dir(dir.path(), NET)
    }

    #[test]
    fn story_20_15a_the_largest_file_is_the_stated_one() {
        assert_eq!(NODE_ID_BYTES, 13);
        assert_eq!(MAX_FILE_BYTES, 8 + 1 + 1 + 1 + 1 + 4 * 13 + 8);
        assert_eq!(MAX_FILE_BYTES, 72);
        let dir = tempfile::tempdir().unwrap();
        let f = file(&dir);
        f.save(&(0..4).map(id).collect::<Vec<_>>()).unwrap();
        assert_eq!(fs::metadata(f.path()).unwrap().len(), MAX_FILE_BYTES);
    }

    #[test]
    fn story_20_15a_an_anchor_is_a_dialled_peer_that_stayed_up_and_is_not_banned() {
        let conns = vec![
            seen(1, true, true, 30),   // dialled, up 30 min
            seen(2, false, true, 600), // inbound, however old: never
            seen(3, true, true, 5),    // dialled but not up long enough
            seen(4, true, false, 90),  // dialled but gone
            seen(5, true, true, 20),   // dialled, up 20 min, proven
            seen(6, true, true, 60),   // dialled, old, but banned
        ];
        let q = qualified(&conns, |p| *p == id(5), |p| *p == id(6));
        assert_eq!(q, vec![id(5), id(1)], "proven first, then by age; no inbound, young, gone or banned peer");
    }

    #[test]
    fn story_20_15a_the_list_is_capped_keeps_the_last_good_ones_and_drops_the_banned_and_the_failing() {
        let mut set = AnchorSet::default();
        assert!(set.refresh(&[id(1), id(2), id(3), id(4), id(5), id(6)], |_| false));
        assert_eq!(set.ids(), &[id(1), id(2), id(3), id(4)], "at most four");
        // the network is gone: nothing qualifies, and the last good ones are kept
        assert!(!set.refresh(&[], |_| false));
        assert_eq!(set.ids().len(), 4);
        // a new good peer takes the first place; the oldest kept one leaves the end
        assert!(set.refresh(&[id(9)], |_| false));
        assert_eq!(set.ids(), &[id(9), id(1), id(2), id(3)]);
        // a banned one is dropped at once
        assert!(set.refresh(&[], |p| *p == id(1)));
        assert_eq!(set.ids(), &[id(9), id(2), id(3)]);
        // failures in a row drop one; a connection in between starts the count again
        assert!(!set.failed(&id(2)));
        assert!(!set.failed(&id(2)));
        set.connected(&id(2));
        assert!(!set.failed(&id(2)));
        assert!(!set.failed(&id(2)));
        assert!(set.failed(&id(2)), "{FAILS_TO_DROP} in a row");
        assert_eq!(set.ids(), &[id(9), id(3)]);
        assert!(!set.failed(&id(77)), "a peer that is not an anchor costs nothing");
    }

    #[test]
    fn story_20_15a_the_round_trip_and_a_missing_file() {
        let dir = tempfile::tempdir().unwrap();
        let f = file(&dir);
        assert_eq!(f.load(), Ok(Vec::new()), "no file is not a refusal");
        f.save(&[id(3), id(1)]).unwrap();
        assert_eq!(f.load(), Ok(vec![id(3), id(1)]), "in order");
        f.save(&[]).unwrap();
        assert_eq!(f.load(), Ok(Vec::new()));
        assert!(f.save(&(0..5).map(id).collect::<Vec<_>>()).is_err(), "over the cap: not written");
        assert!(f.save(&[id(1), id(1)]).is_err(), "a duplicate: not written");
    }

    #[test]
    fn story_20_15a_each_corrupt_file_is_refused_by_name_and_the_node_starts_with_none() {
        let dir = tempfile::tempdir().unwrap();
        let f = file(&dir);
        f.save(&[id(1), id(2)]).unwrap();
        let good = fs::read(f.path()).unwrap();
        let flip = |at: usize, v: u8| {
            let mut c = good.clone();
            c[at] ^= v;
            c
        };
        let mut trailing = good.clone();
        trailing.push(0);
        let sealed = |mut b: Vec<u8>| {
            let sum = fnv1a(&b);
            b.extend_from_slice(&sum.to_le_bytes());
            b
        };
        let mut twice = good[..HEADER_BYTES].to_vec();
        twice[11] = 2;
        twice.extend_from_slice(&[7u8; NODE_ID_BYTES]);
        twice.extend_from_slice(&[7u8; NODE_ID_BYTES]);
        let mut over = good[..HEADER_BYTES].to_vec();
        over[11] = 200;
        let cases: Vec<(&str, Vec<u8>, &str)> = vec![
            ("truncated", good[..good.len() - 3].to_vec(), "bytes but its header"),
            ("too short", good[..5].to_vec(), "fewer than"),
            ("foreign", flip(0, 0xff), "bad magic"),
            ("version", flip(8, 0x08), "version 9"),
            ("network", flip(9, 0xff), "network byte"),
            ("key length", flip(10, 0x01), "keys are"),
            ("bit flip", flip(HEADER_BYTES + 2, 1), "checksum"),
            ("trailing", trailing, "bytes but its header"),
            ("a hostile count", sealed(over), "over the cap"),
            ("one peer twice", sealed(twice), "twice"),
        ];
        for (name, bytes, why) in cases {
            fs::write(f.path(), &bytes).unwrap();
            let refused = f.load().expect_err(name);
            assert!(refused.contains(why), "{name}: `{refused}` should name `{why}`");
            assert!(f.load_and_log().is_empty(), "{name}: starts with no anchors");
        }
        // over the largest size: refused unread
        fs::write(f.path(), vec![0u8; MAX_FILE_BYTES as usize + 1]).unwrap();
        assert!(f.load().unwrap_err().contains("over the"));
        // a symlink is never followed, and never written through
        #[cfg(unix)]
        {
            fs::remove_file(f.path()).unwrap();
            let other = dir.path().join("other");
            fs::write(&other, encode(NET.as_byte(), &[id(1)]).unwrap()).unwrap();
            std::os::unix::fs::symlink(&other, f.path()).unwrap();
            assert!(f.load().unwrap_err().contains("not a plain file"));
            assert!(f.save(&[id(2)]).is_err());
        }
    }

    #[test]
    fn story_20_15a_a_write_that_fails_is_an_error_and_leaves_the_old_file() {
        let dir = tempfile::tempdir().unwrap();
        let f = file(&dir);
        f.save(&[id(1)]).unwrap();
        let before = fs::read(f.path()).unwrap();
        let nowhere = AnchorFile { path: f.path().join("x").join(FILE_NAME), network: NET.as_byte() };
        assert!(nowhere.save(&[id(2)]).is_err());
        assert_eq!(fs::read(f.path()).unwrap(), before);
        // the standing file and this one are two files: a bad one costs the other nothing
        let standing = dir.path().join(crate::agc_standing::FILE_NAME);
        fs::write(&standing, b"junk").unwrap();
        assert_eq!(f.load(), Ok(vec![id(1)]));
    }

    #[test]
    fn story_20_15a_a_failed_dial_counts_only_while_another_dialled_peer_is_up() {
        assert!(!failure_counts(0), "no other live dialled peer: the uplink is down, nobody is to blame");
        assert!(failure_counts(1));
        assert!(failure_counts(7));
        // an outage at restart: every anchor fails, none is counted, none is dropped
        let mut set = AnchorSet::from_ids(vec![id(1), id(2)]);
        for _ in 0..10 {
            for a in [id(1), id(2)] {
                if failure_counts(0) {
                    set.failed(&a);
                }
            }
        }
        assert_eq!(set.ids(), &[id(1), id(2)]);
    }

    #[test]
    fn story_20_15a_an_anchor_the_peer_table_no_longer_knows_is_dropped() {
        let mut set = AnchorSet::from_ids(vec![id(1), id(2), id(3)]);
        set.failed(&id(2));
        assert!(set.drop_where(|p| *p == id(2)));
        assert_eq!(set.ids(), &[id(1), id(3)]);
        assert!(!set.drop_where(|_| false));
        // its count of failures went with it
        set.refresh(&[id(2)], |_| false);
        assert!(!set.failed(&id(2)), "one failure, not two");
    }

    #[test]
    fn story_20_15a_the_temp_files_carry_the_files_own_name_and_each_load_sweeps_only_its_own() {
        let dir = tempfile::tempdir().unwrap();
        let f = file(&dir);
        let tmp = crate::agc_standing::temp_path_for(f.path());
        assert!(tmp.file_name().unwrap().to_str().unwrap().starts_with(&format!(".{FILE_NAME}.")), "{tmp:?}");
        let mine = dir.path().join(format!(".{FILE_NAME}.1.1.tmp"));
        let theirs = dir.path().join(format!(".{}.1.1.tmp", crate::agc_standing::FILE_NAME));
        fs::write(&mine, b"junk").unwrap();
        fs::write(&theirs, b"junk").unwrap();
        assert_eq!(f.load(), Ok(Vec::new()));
        assert!(!mine.exists(), "its own stray temp file is swept");
        assert!(theirs.exists(), "the standing file's is left alone");
    }

    #[test]
    fn story_20_15a_the_anchors_read_at_start_up_are_taken_once() {
        let dir = tempfile::tempdir().unwrap();
        let f = file(&dir);
        f.save(&[id(5)]).unwrap();
        assert_eq!(f.load_and_log(), vec![id(5)]);
        assert_eq!(f.take_loaded(), vec![id(5)]);
        assert!(f.take_loaded().is_empty());
    }
}
