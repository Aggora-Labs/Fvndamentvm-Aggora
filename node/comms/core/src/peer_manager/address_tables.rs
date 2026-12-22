// Story 20.15b (D-834): a "tried" and a "new" table for the peers the outbound pool draws from.
//
// The design is the first section of the Spec Change Log of `spec-20-15b-a-tried-and-a-new-table.md`. In short:
//
// * "tried" holds peers this node dialled and that answered; "new" holds every other row. A row moves from new to tried
//   only when a feeler dial (a short dial this node makes, one at a time) is answered. The peer database is the only
//   store: this module is a node-local, in-memory view over it, rebuilt from the database after a restart, so it has no
//   file format and no migration.
// * A row's place is a bucket and a slot, both chosen by a hash keyed with a secret this node draws at start. An
//   attacker cannot aim a row at a bucket, and one address range reaches at most [`TRIED_BUCKETS_PER_GROUP`] buckets of
//   tried and one source range at most [`NEW_BUCKETS_PER_SOURCE`] buckets of new, so it can hold at most
//   [`MAX_TRIED_SLOTS_PER_GROUP`] slots of tried and [`MAX_NEW_SLOTS_PER_SOURCE`] of new, however many rows or node ids it
//   announces. A slot that is taken is kept: a new row never displaces a row that has not failed.
// * The pool draws by address range, not by row: a range is as likely to be drawn as any other with a row in the table, and
//   only then one of its rows. So the share of draws an attacker holding R ranges can take does not depend on how many
//   rows or identities it announces.
//
// * Story 20.15c (D-927): a row the operator configured (a seed, `add-peer`, `pinned_peers`, `force_sync_peers`) is filed under the source `seed`, and, when
//   its address is not external, under the range `seed` too. Both have buckets of their own, apart from the hashed ones,
//   so that no flood of `local` rows can hold a configured seed's slot.
//
// Everything here is local policy: no wire format, no validity rule.

use std::{
    collections::{HashMap, HashSet},
    str::FromStr,
};

use blake2::{Blake2s256, Digest};
use multiaddr::{Multiaddr, Protocol};
use rand::{Rng, RngExt};
use tari_utilities::ByteArray;

use crate::{
    net_address::{address_netgroup, is_external_address},
    peer_manager::NodeId,
};

/// Buckets of the tried table. 32 buckets of 8 slots is 256 slots, twenty times the default outbound pool (12) and
/// four times a node's `min_desired_peers` (50) over five.
pub const TRIED_BUCKETS: usize = 32;
/// Slots in one tried bucket.
pub const TRIED_SLOTS_PER_BUCKET: usize = 8;
/// How many tried buckets one address range can reach (Bitcoin's address manager uses 8 of 256; 2 of 32 is the same 1/16
/// of the table). It bounds one range to `TRIED_BUCKETS_PER_GROUP * TRIED_SLOTS_PER_BUCKET` = 16 slots.
pub const TRIED_BUCKETS_PER_GROUP: usize = 2;
/// The most slots of the tried table one address range can ever hold: 16 of 256, one sixteenth.
pub const MAX_TRIED_SLOTS_PER_GROUP: usize = TRIED_BUCKETS_PER_GROUP * TRIED_SLOTS_PER_BUCKET;

/// Buckets of the new table: 64 of 16 slots is 1,024, four times tried (a node learns many more addresses than it
/// reaches, and a new row costs nothing but a slot).
pub const NEW_BUCKETS: usize = 64;
/// Slots in one new bucket.
pub const NEW_SLOTS_PER_BUCKET: usize = 16;
/// How many new buckets one source range can reach (Bitcoin: 64 of 1,024; here 8 of 64, one eighth of the table).
pub const NEW_BUCKETS_PER_SOURCE: usize = 8;
/// The most slots of the new table that rows taken from one source range can ever hold: 128 of 1,024, one eighth.
pub const MAX_NEW_SLOTS_PER_SOURCE: usize = NEW_BUCKETS_PER_SOURCE * NEW_SLOTS_PER_BUCKET;

/// A pool fill takes this share (numerator over [`TRIED_SHARE_DENOMINATOR`]) of its slots from tried, rounded up: "mostly
/// from tried". A shortage on either side is made up from the other.
pub const TRIED_SHARE_NUMERATOR: usize = 3;
/// See [`TRIED_SHARE_NUMERATOR`].
pub const TRIED_SHARE_DENOMINATOR: usize = 4;

/// A row that has failed this many dials or feelers in a row since it last answered is "terrible": its slot may be taken by
/// a new row, and it is never drawn. Three is Bitcoin's `ADDRMAN_RETRIES` for a row never reached.
pub const MAX_FAILURES: u32 = 3;

/// The most rows one load from the peer database puts in the tables (the database orders them reached rows first, then the rest
/// by their random row id, so which unreached rows are left out of an over-full load says nothing about their age). About four
/// times the capacity of the hashed buckets of both tables.
pub const MAX_ROWS_PER_SYNC: usize = 5_000;

/// The shared source of rows this node did not learn from a range: configured peers, seeds, and rows taken over a local
/// or onion connection (which says nothing about who is behind it, DW-1127, DW-1328). One source, so one bound.
pub const LOCAL_SOURCE: &str = "local";
/// The source of rows with no recorded source (configured by the operator or added by this node itself).
pub const CONFIG_SOURCE: &str = "config";

/// The range of a configured row whose address is not external, and the source of every configured row (Story 20.15c).
/// Only the node's own configuration reaches it: [`table_group`] never returns it and [`table_source`] maps no recorded
/// source to it.
pub const SEED_GROUP: &str = "seed";
/// See [`SEED_GROUP`].
pub const SEED_SOURCE: &str = "seed";

/// The slots of tried kept for the range [`SEED_GROUP`], after the hashed buckets: what one range can hold (16).
pub const SEED_TRIED_SLOTS: usize = MAX_TRIED_SLOTS_PER_GROUP;
/// The slots of new kept for the source [`SEED_SOURCE`], after the hashed buckets: what one source can hold (128).
pub const SEED_NEW_SLOTS: usize = MAX_NEW_SLOTS_PER_SOURCE;

/// The address range of a row, for the tables.
///
/// An IP address is its /16 (IPv6 /32), a DNS name its last two labels (both as [`address_netgroup`]); every onion address
/// is ONE range, as an onion address costs nothing to mint (the same rule as Story 20.3's pool group); an address that is not
/// external (loopback, a LAN, a test network) is `local`, and any other kind of address is `other`. Non-IP kinds therefore
/// get a bucket and one bound each (DW-1127).
pub fn table_group(address: &Multiaddr) -> String {
    if !is_external_address(address) {
        return LOCAL_SOURCE.to_string();
    }
    match address.iter().next() {
        Some(Protocol::Ip4(_)) | Some(Protocol::Ip6(_)) | Some(Protocol::Dns4(_)) | Some(Protocol::Dns6(_)) |
        Some(Protocol::Dnsaddr(_)) => address_netgroup(address),
        Some(Protocol::Onion3(_)) => "onion".to_string(),
        _ => "other".to_string(),
    }
}

/// The source range of a row, for the new table, from the `taken_from` the peer database records (`range:<group>` for a row
/// a peer in that address range gave us, `peer:<id>` for one taken over a local or onion connection, nothing for a row this
/// node configured).
pub fn table_source(taken_from: &str) -> String {
    if taken_from.is_empty() {
        CONFIG_SOURCE.to_string()
    } else if taken_from.starts_with("range:") {
        taken_from.to_string()
    } else {
        LOCAL_SOURCE.to_string()
    }
}

/// One row of the peer database as the tables see it.
#[derive(Debug, Clone)]
pub struct TableRow {
    pub node_id: NodeId,
    /// The row's address, as stored: its configured one if it has one, else its best admitted one
    pub address: String,
    /// This node has dialled the row and it answered (the database marks an address seen only then, Story 20.2)
    pub seen: bool,
    /// The `taken_from` column ("" when none)
    pub taken_from: String,
    /// The operator configured `address` (its source is `Config`): a seed, `add-peer` or a pinned peer, never anything a peer
    /// sent
    pub configured: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Entry {
    node_id: NodeId,
    group: String,
    source: String,
    failures: u32,
}

impl Entry {
    fn is_terrible(&self) -> bool {
        self.failures >= MAX_FAILURES
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Which {
    Tried,
    New,
}

/// What putting a row in a table did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Insert {
    /// The row has a slot now
    Added,
    /// The row was in a table already
    Known,
    /// The row's slot is held by a row that has not failed: the new row is not kept
    Dropped,
    /// The row took the slot of a row that had failed
    Replaced,
}

/// What a feeler's answer did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Promotion {
    /// The row is in tried now
    Moved,
    /// The row was not in new
    NotNew,
    /// Its tried slot is held by a row that has not failed: the row stays in new
    SlotTaken,
}

/// The tried and new tables. See the module documentation.
pub struct AddressTables {
    secret: [u8; 32],
    tried: Vec<Option<Entry>>,
    new: Vec<Option<Entry>>,
    index: HashMap<NodeId, (Which, usize)>,
    /// The first load classifies a row the database says this node reached as tried; later loads put every unknown row in new
    loaded_once: bool,
}

impl AddressTables {
    /// Tables keyed with a fresh random secret
    pub fn new() -> Self {
        let mut secret = [0u8; 32];
        rand::rng().fill(&mut secret);
        Self::with_secret(secret)
    }

    /// Tables keyed with `secret` (tests; a node always draws its own)
    pub fn with_secret(secret: [u8; 32]) -> Self {
        Self {
            secret,
            tried: vec![None; TRIED_BUCKETS * TRIED_SLOTS_PER_BUCKET + SEED_TRIED_SLOTS],
            new: vec![None; NEW_BUCKETS * NEW_SLOTS_PER_BUCKET + SEED_NEW_SLOTS],
            index: HashMap::new(),
            loaded_once: false,
        }
    }

    pub fn tried_len(&self) -> usize {
        self.tried.iter().flatten().count()
    }

    pub fn new_len(&self) -> usize {
        self.new.iter().flatten().count()
    }

    pub fn is_tried(&self, node_id: &NodeId) -> bool {
        matches!(self.index.get(node_id), Some((Which::Tried, _)))
    }

    pub fn is_new(&self, node_id: &NodeId) -> bool {
        matches!(self.index.get(node_id), Some((Which::New, _)))
    }

    pub fn contains(&self, node_id: &NodeId) -> bool {
        self.index.contains_key(node_id)
    }

    /// How many slots of tried the rows of `group` hold
    pub fn tried_slots_of_group(&self, group: &str) -> usize {
        self.tried.iter().flatten().filter(|e| e.group == group).count()
    }

    /// How many slots of new the rows taken from `source` hold
    pub fn new_slots_of_source(&self, source: &str) -> usize {
        self.new.iter().flatten().filter(|e| e.source == source).count()
    }

    fn hash(&self, tag: &str, parts: &[&[u8]]) -> u64 {
        let mut hasher = Blake2s256::new();
        hasher.update(self.secret);
        hasher.update((tag.len() as u64).to_le_bytes());
        hasher.update(tag.as_bytes());
        for part in parts {
            hasher.update((part.len() as u64).to_le_bytes());
            hasher.update(part);
        }
        let digest = hasher.finalize();
        let mut bytes = [0u8; 8];
        bytes.copy_from_slice(&digest[..8]);
        u64::from_le_bytes(bytes)
    }

    fn modulo(value: u64, modulus: usize) -> usize {
        usize::try_from(value % modulus as u64).unwrap_or(0)
    }

    /// A slot in the part of `table` kept for configured rows, `len` slots from `base`. Configured rows are few and chosen by
    /// the operator, so two of them must not contend for one slot: from a slot chosen by the node id, the row's own slot or
    /// the first free one, then the first whose row has failed. With none, the chosen slot (held: the row is not kept).
    fn seed_position(&self, table: &[Option<Entry>], base: usize, len: usize, node_id: &NodeId) -> usize {
        let start = Self::modulo(self.hash("seed-slot", &[node_id.as_bytes()]), len);
        let positions = || (0..len).map(move |i| base + (start + i) % len);
        let occupant = |position: usize| table.get(position).and_then(Option::as_ref);
        positions()
            .find(|p| occupant(*p).is_none_or(|e| &e.node_id == node_id))
            .or_else(|| positions().find(|p| occupant(*p).is_some_and(Entry::is_terrible)))
            .unwrap_or(base + start)
    }

    /// The tried slot of a row: one of the range's [`TRIED_BUCKETS_PER_GROUP`] buckets, then a slot chosen by the node id
    /// (the range [`SEED_GROUP`]: its own slots, see [`Self::seed_position`])
    fn tried_position(&self, group: &str, node_id: &NodeId) -> usize {
        if group == SEED_GROUP {
            let base = TRIED_BUCKETS * TRIED_SLOTS_PER_BUCKET;
            return self.seed_position(&self.tried, base, SEED_TRIED_SLOTS, node_id);
        }
        let which = Self::modulo(
            self.hash("tried-which", &[group.as_bytes(), node_id.as_bytes()]),
            TRIED_BUCKETS_PER_GROUP,
        );
        let bucket = Self::modulo(
            self.hash("tried-bucket", &[group.as_bytes(), &(which as u64).to_le_bytes()]),
            TRIED_BUCKETS,
        );
        let slot = Self::modulo(
            self.hash("tried-slot", &[&(bucket as u64).to_le_bytes(), node_id.as_bytes()]),
            TRIED_SLOTS_PER_BUCKET,
        );
        bucket * TRIED_SLOTS_PER_BUCKET + slot
    }

    /// The new slot of a row: one of the source's [`NEW_BUCKETS_PER_SOURCE`] buckets (chosen by the row's range), then a slot
    /// chosen by the node id
    fn new_position(&self, group: &str, source: &str, node_id: &NodeId) -> usize {
        if source == SEED_SOURCE {
            let base = NEW_BUCKETS * NEW_SLOTS_PER_BUCKET;
            return self.seed_position(&self.new, base, SEED_NEW_SLOTS, node_id);
        }
        let which = Self::modulo(
            self.hash("new-which", &[group.as_bytes(), source.as_bytes()]),
            NEW_BUCKETS_PER_SOURCE,
        );
        let bucket = Self::modulo(
            self.hash("new-bucket", &[source.as_bytes(), &(which as u64).to_le_bytes()]),
            NEW_BUCKETS,
        );
        let slot = Self::modulo(
            self.hash("new-slot", &[&(bucket as u64).to_le_bytes(), node_id.as_bytes()]),
            NEW_SLOTS_PER_BUCKET,
        );
        bucket * NEW_SLOTS_PER_BUCKET + slot
    }

    fn table(&self, which: Which) -> &Vec<Option<Entry>> {
        match which {
            Which::Tried => &self.tried,
            Which::New => &self.new,
        }
    }

    fn table_mut(&mut self, which: Which) -> &mut Vec<Option<Entry>> {
        match which {
            Which::Tried => &mut self.tried,
            Which::New => &mut self.new,
        }
    }

    fn place(&mut self, which: Which, entry: Entry) -> Insert {
        if self.index.contains_key(&entry.node_id) {
            return Insert::Known;
        }
        let position = match which {
            Which::Tried => self.tried_position(&entry.group, &entry.node_id),
            Which::New => self.new_position(&entry.group, &entry.source, &entry.node_id),
        };
        let occupant = self.table(which).get(position).cloned().flatten();
        let outcome = match &occupant {
            None => Insert::Added,
            Some(old) if old.is_terrible() => Insert::Replaced,
            Some(_) => return Insert::Dropped,
        };
        if let Some(old) = occupant {
            self.index.remove(&old.node_id);
        }
        self.index.insert(entry.node_id.clone(), (which, position));
        if let Some(slot) = self.table_mut(which).get_mut(position) {
            *slot = Some(entry);
        }
        outcome
    }

    /// Puts a row this node has not reached in the new table, in the bucket of its source's range
    pub fn insert_new(&mut self, node_id: NodeId, group: String, source: String) -> Insert {
        self.place(Which::New, Entry {
            node_id,
            group,
            source,
            failures: 0,
        })
    }

    /// Puts a row this node has reached (a database row marked seen, at the first load after a start) in the tried table. A
    /// row whose tried slot is held goes to new instead.
    pub fn insert_tried(&mut self, node_id: NodeId, group: String, source: String) -> Insert {
        let entry = Entry {
            node_id,
            group,
            source,
            failures: 0,
        };
        match self.place(Which::Tried, entry.clone()) {
            Insert::Dropped => self.place(Which::New, entry),
            outcome => outcome,
        }
    }

    fn remove_entry(&mut self, node_id: &NodeId) -> Option<Entry> {
        let (which, position) = self.index.remove(node_id)?;
        self.table_mut(which).get_mut(position).and_then(Option::take)
    }

    /// Removes a row (it left the peer database, or was banned)
    pub fn remove(&mut self, node_id: &NodeId) -> bool {
        self.remove_entry(node_id).is_some()
    }

    fn entry(&self, node_id: &NodeId) -> Option<&Entry> {
        let (which, position) = self.index.get(node_id)?;
        self.table(*which).get(*position).and_then(Option::as_ref)
    }

    /// Whether a feeler that is answered would move the row: it is in new, and its tried slot is free or held by a row that
    /// has failed. A feeler is never spent on a row that could not move (a range already at its tried cap).
    pub fn can_promote(&self, node_id: &NodeId) -> bool {
        let Some(entry) = self.entry(node_id) else {
            return false;
        };
        if !self.is_new(node_id) || entry.is_terrible() {
            return false;
        }
        let position = self.tried_position(&entry.group, node_id);
        match self.tried.get(position).and_then(Option::as_ref) {
            None => true,
            Some(old) => old.is_terrible(),
        }
    }

    /// A feeler dial to `node_id` was answered: the row moves from new to tried. The only way a row reaches tried while the node
    /// runs. `answered_group` is the range of the address that ANSWERED (Vikram's finding 1): the row is filed under it, not under
    /// the range the row claimed, so that an attacker holding one real range cannot spread its rows over claimed ranges and take a
    /// slot in each. `None` keeps the row's own range (tests).
    pub fn promote(&mut self, node_id: &NodeId, answered_group: Option<&str>) -> Promotion {
        if !self.is_new(node_id) {
            return Promotion::NotNew;
        }
        let Some(mut entry) = self.remove_entry(node_id) else {
            return Promotion::NotNew;
        };
        let claimed = entry.group.clone();
        if let Some(group) = answered_group {
            // A configured row that answered on a local address stays in `seed`, out of the `local` range's reach
            entry.group = if entry.source == SEED_SOURCE && group == LOCAL_SOURCE {
                SEED_GROUP.to_string()
            } else {
                group.to_string()
            };
        }
        let position = self.tried_position(&entry.group, node_id);
        let free = match self.tried.get(position).and_then(Option::as_ref) {
            None => true,
            Some(old) => old.is_terrible(),
        };
        if !free || entry.is_terrible() {
            // It stays in new, under the range it claimed, unmarked
            // An answering peer is not marked: its real range being full is not a failure of the peer
            entry.group = claimed;
            self.place(Which::New, entry);
            return Promotion::SlotTaken;
        }
        entry.failures = 0;
        match self.place(Which::Tried, entry.clone()) {
            Insert::Added | Insert::Replaced => Promotion::Moved,
            _ => {
                entry.group = claimed;
                self.place(Which::New, entry);
                Promotion::SlotTaken
            },
        }
    }

    /// A dial or feeler to the row failed: it is marked, and costs nothing else
    pub fn record_failure(&mut self, node_id: &NodeId) {
        if let Some((which, position)) = self.index.get(node_id).copied() &&
            let Some(Some(entry)) = self.table_mut(which).get_mut(position)
        {
            entry.failures = entry.failures.saturating_add(1);
        }
    }

    /// A dial to the row was answered: its failures are forgotten. It does not move (only a feeler moves a row).
    pub fn record_success(&mut self, node_id: &NodeId) {
        if let Some((which, position)) = self.index.get(node_id).copied() &&
            let Some(Some(entry)) = self.table_mut(which).get_mut(position)
        {
            entry.failures = 0;
        }
    }

    /// Takes the rows of a peer database load into the tables. Rows already known are left where they are, so a flood of
    /// later rows cannot displace what is there. The first load puts a row this node has reached in tried.
    pub fn sync(&mut self, rows: impl IntoIterator<Item = TableRow>) {
        let first = !self.loaded_once;
        self.loaded_once = true;
        for row in rows {
            if self.index.contains_key(&row.node_id) {
                continue;
            }
            let Ok(address) = Multiaddr::from_str(&row.address) else {
                continue;
            };
            // Story 20.15c: only the marker on the address says "configured", never an empty `taken_from`
            let (group, source) = if row.configured {
                let group = if is_external_address(&address) {
                    table_group(&address)
                } else {
                    SEED_GROUP.to_string()
                };
                (group, SEED_SOURCE.to_string())
            } else {
                (table_group(&address), table_source(&row.taken_from))
            };
            if first && row.seen {
                self.insert_tried(row.node_id, group, source);
            } else {
                self.insert_new(row.node_id, group, source);
            }
        }
    }

    /// Whether any load has happened yet
    pub fn has_loaded(&self) -> bool {
        self.loaded_once
    }

    /// Draws up to `n` rows for the outbound pool, none in `exclude`: three quarters (rounded up) from tried, the rest from new,
    /// each side making up the other's shortage. With `tried_first` all `n` come from tried first. Never a row that has failed
    /// [`MAX_FAILURES`] times.
    pub fn draw(&self, n: usize, exclude: &HashSet<NodeId>, tried_first: bool, rng: &mut impl Rng) -> Vec<NodeId> {
        let mut taken: HashSet<NodeId> = exclude.clone();
        let mut out = Vec::new();
        let tried_want = if tried_first {
            n
        } else {
            n.saturating_mul(TRIED_SHARE_NUMERATOR).div_ceil(TRIED_SHARE_DENOMINATOR)
        };
        for (which, want) in [
            (Which::Tried, tried_want),
            (Which::New, n),
            (Which::Tried, n),
            (Which::New, n),
        ] {
            let want = want.min(n.saturating_sub(out.len()));
            if want == 0 {
                continue;
            }
            let drawn = self.draw_from(which, want, &taken, rng);
            taken.extend(drawn.iter().cloned());
            out.extend(drawn);
        }
        out
    }

    /// Draws up to `k` rows of one table by range: a range with an eligible row is as likely to be drawn as any other, then
    /// one of its rows at random; a drawn row is not drawn twice.
    fn draw_from(&self, which: Which, k: usize, taken: &HashSet<NodeId>, rng: &mut impl Rng) -> Vec<NodeId> {
        let mut groups: HashMap<&str, Vec<&NodeId>> = HashMap::new();
        for entry in self.table(which).iter().flatten() {
            if !entry.is_terrible() && !taken.contains(&entry.node_id) {
                groups.entry(entry.group.as_str()).or_default().push(&entry.node_id);
            }
        }
        // A stable order, so that a seeded generator makes the same draw
        let mut groups: Vec<(&str, Vec<&NodeId>)> = groups.into_iter().collect();
        groups.sort_by(|a, b| a.0.cmp(b.0));
        for (_, ids) in &mut groups {
            ids.sort();
        }
        let mut out = Vec::new();
        while out.len() < k && !groups.is_empty() {
            let g = rng.random_range(0..groups.len());
            let Some((_, ids)) = groups.get_mut(g) else {
                break;
            };
            let i = rng.random_range(0..ids.len());
            out.push(ids.swap_remove(i).clone());
            if ids.is_empty() {
                groups.swap_remove(g);
            }
        }
        out
    }

    /// One row of new for a feeler dial: not in `exclude`, one that could move to tried if answered. The range is drawn first,
    /// as for the pool.
    pub fn pick_feeler(&self, exclude: &HashSet<NodeId>, rng: &mut impl Rng) -> Option<NodeId> {
        let mut groups: HashMap<&str, Vec<&NodeId>> = HashMap::new();
        for entry in self.new.iter().flatten() {
            if !exclude.contains(&entry.node_id) && self.can_promote(&entry.node_id) {
                groups.entry(entry.group.as_str()).or_default().push(&entry.node_id);
            }
        }
        let mut groups: Vec<(&str, Vec<&NodeId>)> = groups.into_iter().collect();
        groups.sort_by(|a, b| a.0.cmp(b.0));
        if groups.is_empty() {
            return None;
        }
        let g = rng.random_range(0..groups.len());
        let (_, ids) = groups.get_mut(g)?;
        ids.sort();
        let i = rng.random_range(0..ids.len());
        ids.get(i).map(|id| (*id).clone())
    }
}

impl Default for AddressTables {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod test {
    use rand::{SeedableRng, rngs::StdRng};

    use super::*;

    fn id(n: u64) -> NodeId {
        let mut bytes = [0u8; NodeId::byte_size()];
        bytes[..8].copy_from_slice(&n.to_le_bytes());
        NodeId::try_from(&bytes[..]).unwrap()
    }

    fn range(i: usize) -> String {
        format!("ip4:{}.{}", 10 + i / 200, i % 200)
    }

    fn tables() -> AddressTables {
        AddressTables::with_secret([7u8; 32])
    }

    #[test]
    fn story_20_15b_non_ip_sources_and_addresses_have_a_range() {
        let g = |s: &str| table_group(&s.parse::<Multiaddr>().unwrap());
        assert_eq!(g("/ip4/23.45.1.1/tcp/1"), g("/ip4/23.45.9.9/tcp/2"));
        assert_ne!(g("/ip4/23.45.1.1/tcp/1"), g("/ip4/23.46.1.1/tcp/1"));
        // Every onion address is one range, every address that is not external is one range
        let onion = |n: u8| Multiaddr::empty().with(Protocol::Onion3((([n; 35]), 1234u16).into()));
        assert_eq!(table_group(&onion(1)), "onion");
        assert_eq!(table_group(&onion(1)), table_group(&onion(2)));
        assert_eq!(g("/ip4/127.0.0.1/tcp/1"), LOCAL_SOURCE);
        assert_eq!(g("/ip4/127.0.0.1/tcp/1"), g("/ip4/10.0.0.2/tcp/9"));
        // A source that is a peer (a local or onion connection) shares ONE source with every such peer
        assert_eq!(table_source("peer:aa"), table_source("peer:bb"));
        assert_eq!(table_source("range:ip4:1.2"), "range:ip4:1.2");
        assert_eq!(table_source(""), CONFIG_SOURCE);
    }

    #[test]
    fn story_20_15b_one_range_holds_at_most_its_slots_of_tried_however_many_identities() {
        let mut t = tables();
        let group = range(1);
        for n in 0..10_000u64 {
            t.insert_tried(id(n), group.clone(), "range:ip4:9.9".into());
        }
        // A tried row that does not fit goes to new: the range holds at most MAX_TRIED_SLOTS_PER_GROUP of tried
        assert!(t.tried_slots_of_group(&group) <= MAX_TRIED_SLOTS_PER_GROUP);
        assert!(t.tried_slots_of_group(&group) > 0);
        assert!(t.new_slots_of_source("range:ip4:9.9") <= MAX_NEW_SLOTS_PER_SOURCE);
    }

    #[test]
    fn story_20_15b_one_source_holds_at_most_its_slots_of_new_however_many_rows_and_ranges() {
        let mut t = tables();
        let mut n = 0u64;
        for r in 0..300 {
            for _ in 0..40 {
                n += 1;
                t.insert_new(id(n), range(r), "range:ip4:9.9".into());
            }
        }
        assert!(t.new_slots_of_source("range:ip4:9.9") <= MAX_NEW_SLOTS_PER_SOURCE);
        assert!(t.new_len() <= MAX_NEW_SLOTS_PER_SOURCE);
    }

    #[test]
    fn story_20_15b_a_row_moves_to_tried_only_through_a_feeler_and_a_taken_slot_is_kept() {
        let mut t = tables();
        t.insert_new(id(1), range(1), "config".into());
        assert!(t.is_new(&id(1)) && !t.is_tried(&id(1)));
        // Being learned again, answering a dial, nothing else moves it
        t.insert_new(id(1), range(1), "config".into());
        t.record_success(&id(1));
        assert!(t.is_new(&id(1)));
        assert_eq!(t.promote(&id(1), None), Promotion::Moved);
        assert!(t.is_tried(&id(1)) && !t.is_new(&id(1)));
        assert_eq!(t.promote(&id(1), None), Promotion::NotNew);
        assert_eq!(t.promote(&id(2), None), Promotion::NotNew);
    }

    #[test]
    fn story_20_15b_a_row_that_has_not_failed_is_never_displaced_and_a_failed_one_is() {
        let mut t = tables();
        let group = range(3);
        // Find two ids that share a tried slot
        let first = id(1);
        let position = t.tried_position(&group, &first);
        let second = (2..100_000u64)
            .map(id)
            .find(|candidate| t.tried_position(&group, candidate) == position)
            .unwrap();
        assert_eq!(t.insert_tried(first.clone(), group.clone(), "config".into()), Insert::Added);
        assert!(t.is_tried(&first));
        // The second row does not displace the first: it goes to new instead
        assert_ne!(t.insert_tried(second.clone(), group.clone(), "config".into()), Insert::Replaced);
        assert!(t.is_tried(&first) && t.is_new(&second), "a row that has not failed keeps its slot");
        let third = (2..100_000u64)
            .map(id)
            .find(|candidate| *candidate != second && t.tried_position(&group, candidate) == position)
            .unwrap();
        // A row whose slot is held by a row that has not failed is never drawn into it, whatever else arrives
        assert!(!t.can_promote(&second), "the held slot also stops a feeler's promotion");
        for _ in 0..MAX_FAILURES {
            t.record_failure(&first);
        }
        assert!(t.can_promote(&second), "a failed row's slot is free to a feeler's answer");
        assert_eq!(t.promote(&second, None), Promotion::Moved);
        assert!(t.is_tried(&second) && !t.contains(&first), "the failed row was replaced");
        // And a new insert replaces a failed row too
        for _ in 0..MAX_FAILURES {
            t.record_failure(&second);
        }
        assert_eq!(t.insert_tried(third.clone(), group, "config".into()), Insert::Replaced);
        assert!(t.is_tried(&third) && !t.contains(&second));
    }

    #[test]
    fn story_20_15b_the_first_load_reaches_rows_into_tried_and_later_loads_only_into_new() {
        let mut t = tables();
        let row = |n: u64, seen: bool| TableRow {
            node_id: id(n),
            address: format!("/ip4/{}.{}.1.1/tcp/1", 20 + n, n),
            seen,
            taken_from: String::new(),
            configured: false,
        };
        t.sync([row(1, true), row(2, false)]);
        assert!(t.is_tried(&id(1)) && t.is_new(&id(2)));
        t.sync([row(3, true)]);
        assert!(t.is_new(&id(3)), "a later row never enters tried by a load");
    }

    #[test]
    fn story_20_15b_a_draw_is_mostly_from_tried_and_never_a_terrible_or_excluded_row() {
        let mut t = tables();
        for i in 0..20u64 {
            t.insert_tried(id(i), range(i as usize), "config".into());
            t.insert_new(id(100 + i), range(100 + i as usize), "config".into());
        }
        for _ in 0..MAX_FAILURES {
            t.record_failure(&id(0));
        }
        let exclude = HashSet::from([id(1)]);
        let mut rng = StdRng::seed_from_u64(1);
        for _ in 0..50 {
            let drawn = t.draw(12, &exclude, false, &mut rng);
            assert_eq!(drawn.len(), 12);
            let unique: HashSet<_> = drawn.iter().collect();
            assert_eq!(unique.len(), 12);
            assert!(!drawn.contains(&id(0)) && !drawn.contains(&id(1)));
            let from_tried = drawn.iter().filter(|d| t.is_tried(d)).count();
            assert!(from_tried >= 9, "{from_tried} of 12 from tried");
        }
    }

    #[test]
    fn story_20_15b_a_shortage_in_one_table_is_made_up_from_the_other() {
        let mut t = tables();
        for i in 0..5u64 {
            t.insert_new(id(i), range(i as usize), "config".into());
        }
        let mut rng = StdRng::seed_from_u64(2);
        assert_eq!(t.draw(4, &HashSet::new(), false, &mut rng).len(), 4);
        assert_eq!(t.draw(12, &HashSet::new(), false, &mut rng).len(), 5);
        assert!(AddressTables::new().draw(3, &HashSet::new(), false, &mut rng).is_empty());
    }

    /// The stated figure. A node's tables hold `H` = 40 honest ranges (four tried rows and four new rows each). An attacker holds `R`
    /// ranges and announces `rows` identities in each, ALL of them in both tables (the most it can do: it also answers every feeler).
    /// A pool draw takes a range uniformly among those with an eligible row, then one of its rows, so a pick lands on the attacker with
    /// probability about `R / (R + H)`, which is at most `R / H` = 0.025 per range, **c = 1/40 of the pool per range**, linear in R and not a
    /// function of `rows`. In slots: the attacker holds at most `16 R` of tried and `128 R` of new, however many rows it announces. The
    /// test measures the mean share of a 12-peer pool over 2,000 draws for R in {1, 2, 4, 8, 16} and rows in {1, 30, 3,000}, and
    /// asserts the share is at most `R / (R + H)` plus a sampling margin of 0.04, and that once a range announces more rows than its slots
    /// (30 and 3,000 against 16) more rows change it by at most 0.05: the share rises with the rows only until the range's slots are
    /// full (a range with one row is drawn once, and then it has none), and not after.
    #[test]
    fn story_20_15b_the_attackers_share_of_the_pool_is_at_most_linear_in_its_ranges_and_flat_in_rows_and_identities() {
        const H: usize = 40;
        const POOL: usize = 12;
        const DRAWS: usize = 2_000;
        let mut flat: HashMap<usize, Vec<f64>> = HashMap::new();
        for rows in [1usize, 30, 3_000] {
            for r in [1usize, 2, 4, 8, 16] {
                let mut t = tables();
                let mut next = 0u64;
                for h in 0..H {
                    for _ in 0..4 {
                        next += 1;
                        t.insert_tried(id(next), range(h), "config".into());
                        next += 1;
                        t.insert_new(id(next), range(h), "config".into());
                    }
                }
                let honest_tried = t.tried_len();
                let honest_new = t.new_len();
                let attacker_first = 1_000_000u64;
                let mut attacker = HashSet::new();
                let mut n = attacker_first;
                for a in 0..r {
                    let group = range(500 + a);
                    let source = format!("range:{group}");
                    for _ in 0..rows {
                        // Two identities per row announced: one it answers a feeler for, one it only announces
                        n += 1;
                        attacker.insert(id(n));
                        t.insert_tried(id(n), group.clone(), source.clone());
                        n += 1;
                        attacker.insert(id(n));
                        t.insert_new(id(n), group.clone(), source.clone());
                    }
                }
                // The slots: the attacker holds at most 16 R of tried and 128 R of new, whatever `rows` is
                let attacker_tried = t.tried.iter().flatten().filter(|e| attacker.contains(&e.node_id)).count();
                let attacker_new = t.new.iter().flatten().filter(|e| attacker.contains(&e.node_id)).count();
                assert!(attacker_tried <= MAX_TRIED_SLOTS_PER_GROUP * r, "rows {rows}, R {r}: {attacker_tried} tried slots");
                assert!(attacker_new <= MAX_NEW_SLOTS_PER_SOURCE * r, "rows {rows}, R {r}: {attacker_new} new slots");
                assert!(t.tried_len() >= honest_tried && t.new_len() >= honest_new, "no honest row was displaced");

                let mut rng = StdRng::seed_from_u64(1_000 + r as u64);
                let mut taken = 0usize;
                for _ in 0..DRAWS {
                    let drawn = t.draw(POOL, &HashSet::new(), false, &mut rng);
                    assert_eq!(drawn.len(), POOL);
                    taken += drawn.iter().filter(|d| attacker.contains(d)).count();
                }
                let share = taken as f64 / (DRAWS * POOL) as f64;
                let bound = r as f64 / (r + H) as f64 + 0.04;
                assert!(share <= bound, "rows {rows}, R {r}: share {share:.3} over the bound {bound:.3}");
                if rows >= 30 {
                    flat.entry(r).or_default().push(share);
                }
            }
        }
        for (r, shares) in flat {
            let (lo, hi) = shares.iter().fold((f64::MAX, f64::MIN), |(lo, hi), s| (lo.min(*s), hi.max(*s)));
            assert!(hi - lo <= 0.05, "R {r}: the share moved from {lo:.3} to {hi:.3} with the number of rows");
        }
    }

    /// Vikram's finding 1: an attacker holding ONE real range announces identities that each CLAIM a different range first, and answers
    /// every feeler from its real address. The rows are filed under the range that answered, so they hold at most that range's tried slots.
    #[test]
    fn story_20_15b_a_row_is_filed_under_the_range_that_answered_not_the_range_it_claimed() {
        let mut t = tables();
        let real = range(900);
        let mut moved = 0;
        for i in 0..400u64 {
            let node = id(10_000 + i);
            t.insert_new(node.clone(), range(i as usize), format!("range:{real}"));
            if t.promote(&node, Some(&real)) == Promotion::Moved {
                moved += 1;
            }
        }
        assert!(moved <= MAX_TRIED_SLOTS_PER_GROUP, "{moved} rows moved from one real range");
        assert!(moved > 0);
        assert_eq!(t.tried_slots_of_group(&real), moved);
        assert!(t.tried_len() <= MAX_TRIED_SLOTS_PER_GROUP, "the claimed ranges hold no tried slot");
    }

    /// An answered feeler whose real range is full leaves the row unmarked: three such answers do not make an honest peer terrible.
    #[test]
    fn story_20_15b_a_slot_taken_promotion_leaves_the_row_drawable() {
        let mut t = tables();
        let real = range(700);
        let node = id(1);
        let position = t.tried_position(&real, &node);
        let blocker = (2..100_000u64).map(id).find(|c| t.tried_position(&real, c) == position).unwrap();
        t.insert_tried(blocker.clone(), real.clone(), "config".into());
        assert!(t.is_tried(&blocker));
        t.insert_new(node.clone(), range(1), "config".into());
        for _ in 0..3 {
            assert_eq!(t.promote(&node, Some(&real)), Promotion::SlotTaken);
        }
        assert!(t.is_new(&node));
        let mut rng = StdRng::seed_from_u64(9);
        let drawn = t.draw(5, &HashSet::from([blocker]), false, &mut rng);
        assert_eq!(drawn, vec![node], "the row is still drawable");
    }

    // ---- Story 20.22b (D-834): a simulated day of row planting against the real tables ------------------------------------------------
    //
    // Driven through the node's own `sync`, `pick_feeler`, `promote`, `record_failure` and `draw`. The tables hold no clock, so the day is a
    // count of feeler intervals (the DHT's 2 minutes: 720 a day), and every random choice comes from a seeded generator. NOT simulated: the DHT
    // messages that carry a row, the peer database's per-source quotas (Story 20.2), the pool's per-range caps (Stories 18.9, 20.3).

    const SIM_TICKS: u64 = 720;
    const SIM_HONEST_RANGES: usize = 40;
    const SIM_HONEST_ROWS_PER_TABLE: usize = 4;
    const SIM_ROWS_PER_RANGE_PER_TICK: usize = 5;
    const SIM_POOL: usize = 12;
    const SIM_DRAWS: usize = 2_000;
    const SIM_MARGIN: f64 = 0.04;

    #[derive(Clone, Copy, PartialEq)]
    enum Plant {
        /// Nothing is planted: the honest control
        Nothing,
        /// Every planted row (a claim of its own address, or a sync reply) names an address in one of the attacker's own ranges
        OwnRanges,
        /// The rows relayed in sync replies name addresses in ranges the attacker does not hold (they answer no dial)
        ClaimedRanges,
    }

    #[derive(Clone, Copy, PartialEq)]
    enum Honest {
        /// Every honest range goes on having rows in new (the node keeps hearing of honest peers it has not reached)
        KeepsArriving,
        /// The honest rows are those of the start: the feelers move them to tried, and new empties of them
        Fixed,
    }

    struct Day {
        planted: usize,
        attacker_tried: usize,
        tried_len: usize,
        attacker_new: usize,
        /// The attacker's share of all the peers drawn at the end of the day, and of those drawn from each table
        share: f64,
        share_from_tried: f64,
        share_from_new: f64,
        /// The honest rows of the first load that are still in tried
        first_honest_tried_kept: usize,
        first_honest_tried: usize,
    }

    fn sim_address(first: usize, i: usize, host: u64) -> String {
        format!("/ip4/{}.{}.{}.{}/tcp/18189", first, i % 256, (host / 250) % 250, host % 250 + 1)
    }

    /// node id -> (is the attacker's, the range that answers a dial to it)
    type SimRows = HashMap<NodeId, (bool, Option<String>)>;

    /// One row learned while the node runs: it can only enter new.
    fn learn(t: &mut AddressTables, rows: &mut SimRows, next: &mut u64, row: SimRow, keyed: bool) {
        *next += 1;
        let node = id(*next);
        let group = table_group(&row.address.parse::<Multiaddr>().unwrap());
        rows.insert(node.clone(), (row.attacker, row.answers.then_some(group)));
        if keyed {
            t.sync([TableRow { node_id: node, address: row.address, seen: false, taken_from: row.from, configured: false }]);
        } else {
            t.insert_new(node, format!("row:{next}"), format!("range:row:{next}"));
        }
    }

    struct SimRow {
        attacker: bool,
        address: String,
        from: String,
        answers: bool,
    }

    /// `keyed` false is the CONTROL: every row is presented as a range and a source of its own, so neither the bucket choice nor the draw can
    /// tell that the rows are one range's. It uses the same code with the address-range key taken away.
    fn simulate_a_day(r: usize, plant: Plant, honest: Honest, keyed: bool) -> Day {
        let mut t = tables();
        let mut rng = StdRng::seed_from_u64(20_22 + r as u64);
        let mut next = 0u64;
        // node id -> (is the attacker's, the range that answers a dial to it)
        let mut rows: SimRows = HashMap::new();
        let honest_row = |i: usize, host: u64| (sim_address(23, i, host), format!("range:ip4:23.{i}"));

        // The first load: what the node has at start. The rows it reached before the start go to tried.
        let mut first_load = Vec::new();
        let mut host = 0u64;
        for i in 0..SIM_HONEST_RANGES {
            for _ in 0..SIM_HONEST_ROWS_PER_TABLE {
                for seen in [true, false] {
                    host += 1;
                    let (address, from) = honest_row(i, host);
                    first_load.push((address, from, seen));
                }
            }
        }
        // one `sync` call, so that the "reached" rows of the first load go to tried as at a start
        let mut batch = Vec::new();
        for (address, from, seen) in first_load {
            next += 1;
            let node = id(next);
            let group = table_group(&address.parse::<Multiaddr>().unwrap());
            rows.insert(node.clone(), (false, Some(group)));
            if keyed {
                batch.push(TableRow { node_id: node, address, seen, taken_from: from, configured: false });
            } else if seen {
                t.insert_tried(node, format!("row:{next}"), format!("range:row:{next}"));
            } else {
                t.insert_new(node, format!("row:{next}"), format!("range:row:{next}"));
            }
        }
        t.sync(batch);
        let first_honest_tried: Vec<NodeId> = t.tried.iter().flatten().map(|e| e.node_id.clone()).collect();

        let mut planted = 0usize;
        let mut spoof = 0usize;
        for tick in 0..SIM_TICKS {
            if honest == Honest::KeepsArriving {
                host += 1;
                let (address, from) = honest_row((tick as usize) % SIM_HONEST_RANGES, host);
                learn(&mut t, &mut rows, &mut next, SimRow { attacker: false, address, from, answers: true }, keyed);
            }
            for a in 0..r {
                if plant == Plant::Nothing {
                    break;
                }
                for k in 0..SIM_ROWS_PER_RANGE_PER_TICK {
                    planted += 1;
                    let source = format!("range:ip4:45.{a}");
                    // k == 0 is the identity's own claim, always its real address; the others are sync replies it relays
                    let (address, answers) = if plant == Plant::ClaimedRanges && k > 0 {
                        spoof += 1;
                        (sim_address(60 + (spoof / 256) % 40, spoof, planted as u64), false)
                    } else {
                        (sim_address(45, a, planted as u64), true)
                    };
                    learn(&mut t, &mut rows, &mut next, SimRow { attacker: true, address, from: source, answers }, keyed);
                }
            }
            // one feeler an interval
            if let Some(node) = t.pick_feeler(&HashSet::new(), &mut rng) {
                match rows.get(&node).and_then(|row| row.1.clone()) {
                    Some(group) => {
                        t.promote(&node, keyed.then_some(group.as_str()));
                    },
                    None => t.record_failure(&node),
                }
            }
        }

        let theirs = |node: &NodeId| rows.get(node).is_some_and(|row| row.0);
        let (mut taken, mut drawn_all) = (0usize, 0usize);
        let (mut from_tried, mut theirs_tried, mut from_new, mut theirs_new) = (0usize, 0usize, 0usize, 0usize);
        for _ in 0..SIM_DRAWS {
            for node in t.draw(SIM_POOL, &HashSet::new(), false, &mut rng) {
                let a = usize::from(theirs(&node));
                drawn_all += 1;
                taken += a;
                if t.is_tried(&node) {
                    from_tried += 1;
                    theirs_tried += a;
                } else {
                    from_new += 1;
                    theirs_new += a;
                }
            }
        }
        let ratio = |a: usize, b: usize| if b == 0 { 0.0 } else { a as f64 / b as f64 };
        Day {
            planted,
            attacker_tried: t.tried.iter().flatten().filter(|e| theirs(&e.node_id)).count(),
            tried_len: t.tried_len(),
            attacker_new: t.new.iter().flatten().filter(|e| theirs(&e.node_id)).count(),
            share: ratio(taken, drawn_all),
            share_from_tried: ratio(theirs_tried, from_tried),
            share_from_new: ratio(theirs_new, from_new),
            first_honest_tried_kept: first_honest_tried.iter().filter(|node| t.is_tried(node)).count(),
            first_honest_tried: first_honest_tried.len(),
        }
    }

    /// The figure Story 20.15b states: a pick lands on an attacker of `r` ranges with probability about `r / (r + H)`.
    fn stated_share(r: usize) -> f64 {
        r as f64 / (r + SIM_HONEST_RANGES) as f64
    }

    fn print_day(scenario: &str, r: usize, d: &Day) {
        println!(
            "SIM| {scenario} | {r} | {} | {:.3} | {:.3} | {:.3} | {:.3} | {} of {} | {} | {} of {} |",
            d.planted,
            d.share,
            d.share_from_tried,
            d.share_from_new,
            stated_share(r),
            d.attacker_tried,
            d.tried_len,
            d.attacker_new,
            d.first_honest_tried_kept,
            d.first_honest_tried,
        );
    }

    /// The honest control, the slot bounds, and the stated share for rows that name the attacker's OWN ranges, with honest rows that go on
    /// arriving and with the honest rows of the start alone. Rows planted in thousands per range.
    #[test]
    fn story_20_22b_a_day_of_planting_from_own_ranges_stays_within_the_stated_bound() {
        println!("SIM| scenario | R | rows planted | share | from tried | from new | R/(R+H) | tried slots | new slots | first honest tried kept |");
        let quiet = simulate_a_day(1, Plant::Nothing, Honest::KeepsArriving, true);
        print_day("honest control (nothing planted)", 0, &quiet);
        assert_eq!(quiet.planted, 0);
        assert!(quiet.tried_len >= quiet.first_honest_tried, "honest control: reached rows only add up");
        assert!(quiet.first_honest_tried > 100, "honest control: the node starts with a full set of reached rows");
        assert_eq!(quiet.first_honest_tried_kept, quiet.first_honest_tried);
        for r in [1usize, 3, 10, 30] {
            for (name, honest) in [
                ("own ranges, honest rows keep arriving", Honest::KeepsArriving),
                ("own ranges, honest rows of the start alone", Honest::Fixed),
            ] {
                let d = simulate_a_day(r, Plant::OwnRanges, honest, true);
                print_day(name, r, &d);
                assert_eq!(d.planted, r * SIM_ROWS_PER_RANGE_PER_TICK * SIM_TICKS as usize);
                assert!(d.planted / r >= 3_000);
                assert!(d.attacker_tried <= MAX_TRIED_SLOTS_PER_GROUP * r, "R {r}: {} tried slots", d.attacker_tried);
                assert!(d.attacker_new <= MAX_NEW_SLOTS_PER_SOURCE * r, "R {r}: {} new slots", d.attacker_new);
                assert_eq!(d.first_honest_tried_kept, d.first_honest_tried, "R {r}: an honest tried row was displaced");
                // the attacker's rows did get in: without this a day that planted nothing usable would pass every upper bound
                assert!(d.share > stated_share(r) / 2.0, "R {r}: share {:.3}, the planting did not take", d.share);
                assert!(d.share <= stated_share(r) + SIM_MARGIN, "R {r}: share {:.3} over {:.3}", d.share, stated_share(r) + SIM_MARGIN);
            }
        }
    }

    /// THE CONTROL, read red: the same day with the address-range key taken away lets ONE range take far more than its bound.
    #[test]
    fn story_20_22b_control_without_the_range_key_one_range_takes_far_more() {
        let keyed = simulate_a_day(1, Plant::OwnRanges, Honest::KeepsArriving, true);
        let unkeyed = simulate_a_day(1, Plant::OwnRanges, Honest::KeepsArriving, false);
        print_day("CONTROL: range key removed", 1, &unkeyed);
        assert!(unkeyed.share > stated_share(1) + SIM_MARGIN, "the control must read red: share {:.3}", unkeyed.share);
        assert!(unkeyed.share > 3.0 * keyed.share, "far more: {:.3} against {:.3}", unkeyed.share, keyed.share);
        assert!(unkeyed.attacker_tried > MAX_TRIED_SLOTS_PER_GROUP, "{} tried slots", unkeyed.attacker_tried);
    }

    /// **A FINDING, pinned as the code behaves today, not as it should** (Story 20.22b; see its ledger entry). The stated figure
    /// `R / (R + H)` does NOT hold when the rows an attacker relays name ranges it does not hold: new files a row under the range it
    /// CLAIMS (Story 20.15b's review, Vikram F2). A fix in the table code turns this test red: then it is rewritten to assert the bound. A fix
    /// outside it (the pool's dials, the peer database, the DHT) would leave it green, as this test drives only the tables.
    #[test]
    fn story_20_22b_finding_claimed_ranges_take_more_than_the_stated_share() {
        for r in [1usize, 3, 10, 30] {
            let d = simulate_a_day(r, Plant::ClaimedRanges, Honest::KeepsArriving, true);
            print_day("claimed ranges, honest rows keep arriving", r, &d);
            // what still holds: the slot bounds, no first honest tried row displaced, and the share of what is drawn from tried
            assert!(d.attacker_tried <= MAX_TRIED_SLOTS_PER_GROUP * r, "R {r}: {} tried slots", d.attacker_tried);
            assert!(d.attacker_new <= MAX_NEW_SLOTS_PER_SOURCE * r, "R {r}: {} new slots", d.attacker_new);
            assert_eq!(d.first_honest_tried_kept, d.first_honest_tried);
            assert!(d.share_from_tried <= stated_share(r) + SIM_MARGIN, "R {r}: from tried {:.3}", d.share_from_tried);
            // what does not: the share of the whole draw
            assert!(d.share > stated_share(r) + SIM_MARGIN, "finding gone at R {r}: share {:.3}", d.share);
        }
    }

    #[test]
    fn story_20_15b_a_feeler_is_never_spent_on_a_row_that_cannot_move() {
        let mut t = tables();
        let group = range(5);
        t.insert_new(id(1), group.clone(), "config".into());
        let position = t.tried_position(&group, &id(1));
        let blocker = (2..100_000u64)
            .map(id)
            .find(|c| t.tried_position(&group, c) == position)
            .unwrap();
        t.insert_tried(blocker.clone(), group, "config".into());
        assert!(t.is_tried(&blocker));
        assert!(!t.can_promote(&id(1)));
        assert_eq!(t.promote(&id(1), None), Promotion::SlotTaken);
        assert!(t.is_new(&id(1)), "the row stays where it was");
        let mut rng = StdRng::seed_from_u64(3);
        assert_eq!(t.pick_feeler(&HashSet::new(), &mut rng), None);
    }

    #[test]
    fn story_20_15c_the_local_range_cannot_starve_a_configured_seed() {
        let row = |n: u64, address: &str| TableRow {
            node_id: id(n),
            address: address.to_string(),
            seen: false,
            taken_from: String::new(),
            configured: true,
        };
        let flood = |t: &mut AddressTables, from: u64| {
            for n in from..from + 20_000 {
                t.insert_tried(id(n), LOCAL_SOURCE.into(), LOCAL_SOURCE.into());
                t.insert_new(id(100_000 + n), LOCAL_SOURCE.into(), LOCAL_SOURCE.into());
                // Every source a flood could use, so that every hashed bucket of new is full
                t.insert_new(id(200_000 + n), LOCAL_SOURCE.into(), format!("range:ip4:9.{}", n % 400));
            }
        };
        let mut t = tables();
        t.sync([]);
        flood(&mut t, 1_000);
        assert_eq!(t.tried_slots_of_group(LOCAL_SOURCE), MAX_TRIED_SLOTS_PER_GROUP);
        assert!(t.new_len() >= NEW_BUCKETS * NEW_SLOTS_PER_BUCKET * 9 / 10, "{}", t.new_len());

        // A configured loopback seed still enters new, however full the rest is
        let seed = id(1);
        t.sync([row(1, "/ip4/127.0.0.1/tcp/18189")]);
        assert!(t.is_new(&seed));
        assert_eq!(t.new_slots_of_source(SEED_SOURCE), 1);
        // ... is drawn, is picked by a feeler, and is promoted by its answer into tried under `seed`
        let mut rng = StdRng::seed_from_u64(20_15);
        assert!((0..50).any(|_| t.draw(12, &HashSet::new(), false, &mut rng).contains(&seed)));
        assert!((0..50).any(|_| t.pick_feeler(&HashSet::new(), &mut rng).as_ref() == Some(&seed)));
        assert_eq!(t.promote(&seed, Some(LOCAL_SOURCE)), Promotion::Moved);
        assert!(t.is_tried(&seed));
        assert_eq!(t.tried_slots_of_group(SEED_GROUP), 1);
        flood(&mut t, 500_000);
        assert!(t.is_tried(&seed), "a later flood of local rows displaces nothing kept for a seed");

        // More seeds than one bucket holds all get a slot: two configured rows never contend for one
        let mut t = tables();
        t.sync([]);
        flood(&mut t, 1_000);
        t.sync((0..SEED_NEW_SLOTS as u64).map(|i| row(1 + i, "/ip4/127.0.0.1/tcp/18189")));
        assert_eq!(t.new_slots_of_source(SEED_SOURCE), SEED_NEW_SLOTS);
        for i in 0..SEED_TRIED_SLOTS as u64 {
            assert_eq!(t.promote(&id(1 + i), Some(LOCAL_SOURCE)), Promotion::Moved, "seed {i}");
        }
        assert_eq!(t.tried_slots_of_group(SEED_GROUP), SEED_TRIED_SLOTS);

        // A configured row with an external address keeps its range; its source is still `seed`
        let mut t = tables();
        t.sync([row(7, "/ip4/50.1.0.1/tcp/18189")]);
        assert_eq!(t.new_slots_of_source(SEED_SOURCE), 1);
        assert_eq!(t.promote(&id(7), None), Promotion::Moved);
        assert_eq!(t.tried_slots_of_group("ip4:50.1"), 1);
        assert_eq!(t.tried_slots_of_group(SEED_GROUP), 0);
        // And no recorded source of a peer's row reaches the seed slots
        assert_ne!(table_source(SEED_SOURCE), SEED_SOURCE);
    }

    #[test]
    fn story_20_15c_a_full_seed_area_gives_a_slot_only_in_place_of_a_failed_row() {
        let row = |n: u64| TableRow {
            node_id: id(n),
            address: "/ip4/127.0.0.1/tcp/18189".to_string(),
            seen: false,
            taken_from: String::new(),
            configured: true,
        };
        let mut t = tables();
        t.sync((0..SEED_NEW_SLOTS as u64).map(row));
        let extra = SEED_NEW_SLOTS as u64;
        t.sync([row(extra)]);
        assert!(!t.is_new(&id(extra)), "no held row has failed: nothing is displaced");
        assert_eq!(t.new_slots_of_source(SEED_SOURCE), SEED_NEW_SLOTS);

        for _ in 0..MAX_FAILURES {
            t.record_failure(&id(3));
        }
        t.sync([row(extra)]);
        assert!(t.is_new(&id(extra)));
        assert!(!t.is_new(&id(3)), "the failed row gave up its slot");
        assert_eq!(t.new_slots_of_source(SEED_SOURCE), SEED_NEW_SLOTS);
    }
}
