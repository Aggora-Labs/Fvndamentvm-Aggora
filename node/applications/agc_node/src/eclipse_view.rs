// Copyright 2026. The AggoraCoin Project
//
// ⭐ **Story 20.25 (D-834, AGC-09): the operator's view of how independent the node's peers really are.** A pure summary of the connection list, in the words
// `status` and `list-connections` print and in the numbers the alerts `no_outbound` and `range_concentrated` read (`alerts.rs`).
//
// - **One range function.** A connection's address range is `tari_comms::connection_manager::connection_pool_group`, which calls the pool's own `pool_address_group` /
//   `DialledEndpoint::pool_group` (Stories 18.9, 20.3): the IPv4 /16 or IPv6 /32, one range for every onion service, one for every proxied name. There is no second one.
// - **Where a field cannot be known it says so.** Loopback, an exempt address, a DNS name this node did not dial and a memory address have no range: [`NO_RANGE`] is printed,
//   never a guess.
// - **"Dialled" is the connection's direction**: this node opened it. (The pool admits a peer only on a connection this node dialled, Story 20.1.)
// - **Seen and unseen rows** are the sizes of the tried and new tables (Story 20.15b): "seen" is a row this node dialled and that answered.
// - Read-only: no new traffic, no new state. Nothing here decides anything.
use std::collections::{BTreeMap, BTreeSet};

use tari_comms::{
    connection_manager::{connection_pool_group, PoolAddressGroup},
    PeerConnection,
};

/// What is printed for a range that cannot be known.
pub const NO_RANGE: &str = "unknown (loopback, exempt, name or memory address)";

/// One connection, as the view needs it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeerRow {
    /// The address without its port (the first component of the multiaddr), or the whole text when it has no component.
    pub host: String,
    /// This node dialled the connection.
    pub dialled: bool,
    pub range: Option<PoolAddressGroup>,
}

/// The row of a live connection. `exempt` is the configured `pool_group_exempt_cidrs`.
pub fn row_of(conn: &PeerConnection, exempt: &[String]) -> PeerRow {
    PeerRow {
        host: conn.address().iter().next().map_or_else(|| conn.address().to_string(), |p| p.to_string()),
        dialled: conn.direction().is_outbound(),
        range: connection_pool_group(conn, exempt),
    }
}

/// The range as printed.
pub fn range_text(range: &Option<PoolAddressGroup>) -> String {
    range.as_ref().map_or_else(|| NO_RANGE.to_string(), ToString::to_string)
}

/// The alerts' feed: how many connections this node dialled, and the range holding the most of them with its count (the smallest label wins a tie, so it is stable).
/// A dialled peer with no range is counted in the total and in no range.
pub fn outbound_summary(rows: impl IntoIterator<Item = PeerRow>) -> (usize, Option<(String, usize)>) {
    let mut total = 0usize;
    let mut by_range: BTreeMap<String, usize> = BTreeMap::new();
    for row in rows.into_iter().filter(|r| r.dialled) {
        total += 1;
        if let Some(range) = &row.range {
            *by_range.entry(range.to_string()).or_default() += 1;
        }
    }
    let top = by_range.into_iter().fold(None::<(String, usize)>, |best, (label, n)| match best {
        Some((_, bn)) if bn >= n => best,
        _ => Some((label, n)),
    });
    (total, top)
}

/// What `status` and the head of `list-connections` print.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Summary {
    pub inbound: usize,
    pub outbound: usize,
    pub distinct_addresses: usize,
    pub distinct_ranges: usize,
    /// Connections whose range is unknown (counted in no range).
    pub without_range: usize,
    /// The largest range and how many connections it holds.
    pub top_range: Option<(String, usize)>,
    /// Rows of the tried table: this node dialled them and they answered ("seen").
    pub seen_rows: usize,
    /// Rows of the new table: every other row ("unseen").
    pub unseen_rows: usize,
}

pub fn summarize(rows: &[PeerRow], tried: usize, new: usize) -> Summary {
    let hosts: BTreeSet<&str> = rows.iter().map(|r| r.host.as_str()).collect();
    let mut by_range: BTreeMap<String, usize> = BTreeMap::new();
    for r in rows {
        if let Some(range) = &r.range {
            *by_range.entry(range.to_string()).or_default() += 1;
        }
    }
    let top_range = by_range.iter().fold(None::<(String, usize)>, |best, (label, n)| match best {
        Some((_, bn)) if bn >= *n => best,
        _ => Some((label.clone(), *n)),
    });
    Summary {
        inbound: rows.iter().filter(|r| !r.dialled).count(),
        outbound: rows.iter().filter(|r| r.dialled).count(),
        distinct_addresses: hosts.len(),
        distinct_ranges: by_range.len(),
        without_range: rows.iter().filter(|r| r.range.is_none()).count(),
        top_range,
        seen_rows: tried,
        unseen_rows: new,
    }
}

impl Summary {
    /// One line for `list-connections`.
    pub fn text(&self) -> String {
        format!(
            "{} inbound, {} outbound (dialled by this node); {} distinct address(es) in {} range(s){}; largest range: {}; peer table: {} seen (tried), {} unseen (new)",
            self.inbound,
            self.outbound,
            self.distinct_addresses,
            self.distinct_ranges,
            if self.without_range > 0 { format!(" ({} with no known range)", self.without_range) } else { String::new() },
            self.top_range.as_ref().map_or_else(|| "none".to_string(), |(r, n)| format!("{r} x{n}")),
            self.seen_rows,
            self.unseen_rows
        )
    }

    /// The `status` field: `in/out addresses/ranges seen/unseen`.
    pub fn status_field(&self) -> String {
        format!(
            "in {} out {} addr {} ranges {} seen {} unseen {}",
            self.inbound, self.outbound, self.distinct_addresses, self.distinct_ranges, self.seen_rows, self.unseen_rows
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(host: &str, dialled: bool, range: Option<&str>) -> PeerRow {
        PeerRow { host: host.to_string(), dialled, range: range.map(|r| PoolAddressGroup::Ip(r.parse().unwrap())) }
    }

    /// **Story 20.25, T1:** the summary counts inbound against outbound, distinct addresses and ranges, the dialled flag, and says so where a range is unknown.
    #[test]
    fn story_20_25_the_summary_counts_directions_addresses_ranges_and_rows() {
        let rows = vec![
            row("198.51.1.1", true, Some("198.51.0.0")),
            row("198.51.2.2", true, Some("198.51.0.0")),
            row("203.0.113.9", true, Some("203.0.0.0")),
            row("203.0.113.9", false, Some("203.0.0.0")),
            row("192.0.2.5", false, Some("192.0.0.0")),
            row("127.0.0.1", false, None),
        ];
        let s = summarize(&rows, 3, 40);
        assert_eq!((s.inbound, s.outbound), (3, 3));
        assert_eq!(s.distinct_addresses, 5, "203.0.113.9 is one address, seen twice");
        assert_eq!(s.distinct_ranges, 3);
        assert_eq!(s.without_range, 1);
        assert_eq!(s.top_range, Some(("198.51.0.0/16".to_string(), 2)));
        assert_eq!((s.seen_rows, s.unseen_rows), (3, 40));
        let t = s.text();
        assert!(t.contains("3 inbound, 3 outbound") && t.contains("3 seen (tried), 40 unseen (new)") && t.contains("1 with no known range"), "{t}");
        assert!(s.status_field().contains("seen 3 unseen 40"));
        // an unknown range prints the placeholder, not a guess
        assert_eq!(range_text(&None), NO_RANGE);
        assert_eq!(range_text(&Some(PoolAddressGroup::Onion)), "onion");
        assert_eq!(range_text(&Some(PoolAddressGroup::Ip("2001:db8::".parse().unwrap()))), "2001:db8::/32");
    }

    #[test]
    fn story_20_25_the_alert_feed_counts_only_the_connections_this_node_dialled() {
        let rows = vec![
            row("198.51.1.1", true, Some("198.51.0.0")),
            row("198.51.2.2", false, Some("198.51.0.0")),
            row("198.51.3.3", false, Some("198.51.0.0")),
            row("127.0.0.1", true, None),
        ];
        let (total, top) = outbound_summary(rows);
        assert_eq!(total, 2, "the loopback peer is dialled and counted, in no range");
        assert_eq!(top, Some(("198.51.0.0/16".to_string(), 1)), "inbound peers of the range are not counted");
        assert_eq!(outbound_summary(Vec::new()), (0, None));
    }
}
