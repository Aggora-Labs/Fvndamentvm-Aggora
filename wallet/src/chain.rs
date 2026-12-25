//! Story 21.18 (D-835): **what the wallet holds a node's chain to without checking any work.**
//!
//! * each network's genesis block hash, compiled in (`genesis/MANIFEST.derived`), which block 1 must name as its parent ([`genesis_id`]);
//! * each header the node serves must hash to the block it is served for, and a tip dated further ahead of this device's clock than the chain's future time
//!   limit is refused ([`check_tip`]; the limit is `agc_constants::agc_future_time_limit`, never a copy).
//!
//! The scan (`scan`) follows the parents and compares each header's `note_root` with the tree it built.
//!
//! ⚠️ **What this does not do.** Nothing here checks proof of work: a chain a node invented, consistent with itself and dated by its own clock, passes every
//! check. The networks were already told apart by the compiled-in first leaf of the note tree and the network-tagged header hash. This is the part a later
//! work check would stand on, and no more. There is no bound on the height from the clock either: the chain has no minimum spacing between blocks.
use crate::evidence::{self, ChainHeader};
use crate::grpc::{GrpcTransport, HeaderRefusal};
use crate::hash::Field;
use crate::scan::ScanError;
use crate::submit::TransportError;
use agc_constants::{agc_future_time_limit, Network};
use std::time::{SystemTime, UNIX_EPOCH};

const fn hex32(s: &[u8; 64]) -> Field {
    const fn nibble(c: u8) -> u8 {
        match c {
            b'0'..=b'9' => c - b'0',
            b'a'..=b'f' => c - b'a' + 10,
            _ => panic!("not a hex digit"),
        }
    }
    let mut out = [0u8; 32];
    let mut i = 0;
    while i < 32 {
        out[i] = nibble(s[2 * i]) << 4 | nibble(s[2 * i + 1]);
        i += 1;
    }
    out
}

/// **The genesis block hash of each network**, a copy of `genesis/MANIFEST.derived`'s `<network>.genesis_id` (a test here holds it to that file, and a test in
/// `agc_node` to the node's own genesis function).
const MAINNET_GENESIS: Field = hex32(b"445dcec31107286ac61802e11bdf9611e654b613283211b853684b25f3f14c50");
const TESTNET_GENESIS: Field = hex32(b"315d285d1691bdc555dbb963583e1fa5977df3b8f56a1b6db0b968ce152b7efe");
const LOCALNET_GENESIS: Field = hex32(b"2a89a5dd7107ba4f2bb815578bf13aea5d173eceae178862181d8b6d375a2c23");

/// The hash block 1 of `network` names as its parent.
pub const fn genesis_id(network: Network) -> Field {
    match network {
        Network::MainNet => MAINNET_GENESIS,
        Network::TestNet => TESTNET_GENESIS,
        Network::LocalNet => LOCALNET_GENESIS,
    }
}

/// This device's clock, in the header's unit (seconds since 1970).
pub fn clock() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// **A served header, held to the block it is served for:** the 155 B stripped form, whose recomputed hash is `hash` and whose height is `height`. A header
/// that hashes to `hash` only under ANOTHER network's byte is the wrong `--network`, and is said as that.
pub fn read_header(network: Network, height: u64, hash: &Field, bytes: &[u8]) -> Result<ChainHeader, ScanError> {
    let read = |n: Network| evidence::read_stripped_header(evidence::network_byte(n), bytes);
    let Some(header) = read(network) else {
        return Err(ScanError::BadSource(format!("block {height}: the header served is {} bytes, not {}", bytes.len(), evidence::STRIPPED_HEADER_BYTES)));
    };
    if header.hash != *hash {
        if [Network::MainNet, Network::TestNet, Network::LocalNet].into_iter().any(|n| n != network && read(n).is_some_and(|h| h.hash == *hash)) {
            return Err(ScanError::WrongGenesis { network });
        }
        return Err(ScanError::BadSource(format!(
            "block {height}: the header served does not hash to the block's own hash (the chain may have changed under the scan; run it again); nothing from this block was stored"
        )));
    }
    if header.height != height {
        return Err(ScanError::BadSource(format!("block {height}: the header served under its hash is for height {}", header.height)));
    }
    Ok(header)
}

/// **The tip's age in seconds at `now`** (negative: dated ahead of this device's clock, within the limit). Further ahead than the network's future time limit
/// is refused: no node that follows the chain's rules holds such a block, as long as this device's clock is right.
pub fn check_tip(network: Network, header: &ChainHeader, now: u64) -> Result<i64, ScanError> {
    let limit = agc_future_time_limit(network);
    if header.timestamp > now.saturating_add(limit) {
        return Err(ScanError::FutureTip { height: header.height, ahead: header.timestamp - now, limit });
    }
    Ok(i64::try_from(i128::from(now) - i128::from(header.timestamp)).unwrap_or(i64::MAX))
}

/// How many times `status` reads a tip and its header while the chain keeps moving between the two reads.
const TIP_READS: usize = 3;

/// **What `status` says of the newest block of `transport`'s node:** its age, or why it could not be read. `Err` is a refusal: a tip from beyond the future
/// limit, a header that is not the tip's, or the wrong `--network`.
pub fn tip_age_line(transport: &GrpcTransport, network: Network) -> Result<String, String> {
    let node = transport.node_name();
    let unread = |why: String| Ok(crate::words::tip_age_unread(&node, &why));
    let said = |e: TransportError| match e {
        TransportError::Rejected(m) | TransportError::Unreachable(m) | TransportError::Malformed(m) | TransportError::Protocol(m) => m,
    };
    let read_tip = || transport.public_notes(0, 0).map(|page| page.tip);
    let mut tip = match read_tip() {
        Ok(tip) => tip,
        Err(e) => return unread(said(e)),
    };
    let mut reads = 1;
    loop {
        if tip.height == 0 {
            return Ok(crate::words::tip_is_genesis(&node));
        }
        let bytes = match transport.header_range(tip.height, tip.height.saturating_add(1)) {
            Ok(page) => match page.headers.into_iter().next() {
                Some(h) => h,
                None => return unread("it served no header for its own tip".into()),
            },
            Err(HeaderRefusal::NotOffered) => return unread(crate::words::HEADERS_NOT_OFFERED.into()),
            Err(HeaderRefusal::Pruned(floor)) => return unread(crate::words::headers_pruned_below(floor)),
            Err(HeaderRefusal::Failed(e)) => return unread(said(e)),
        };
        match read_header(network, tip.height, &tip.hash, &bytes).and_then(|h| check_tip(network, &h, clock())) {
            Ok(age) => return Ok(crate::words::tip_age(tip.height, age)),
            // The tip and its header are two reads, as in the scan: a chain that moved between them is read again, not refused.
            Err(e @ ScanError::BadSource(_)) => match read_tip() {
                Ok(now) if now != tip && reads < TIP_READS => {
                    tip = now;
                    reads += 1;
                },
                _ => return Err(e.to_string()),
            },
            Err(e) => return Err(e.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Story 21.18: the wallet takes each network's OWN limit (240 s on MainNet and TestNet, 540 s on LocalNet), exact at the boundary.
    #[test]
    fn story_21_18_each_networks_own_future_limit_is_the_boundary() {
        let now = 1_000_000;
        for (network, limit) in [(Network::MainNet, 240), (Network::TestNet, 240), (Network::LocalNet, 540)] {
            let at = |ahead: u64| ChainHeader { height: 1, prev_hash: [0; 32], timestamp: now + ahead, note_root: [0; 32], hash: [0; 32] };
            assert!(check_tip(network, &at(limit), now).is_ok_and(|age| age == -(limit as i64)), "{network:?}");
            assert!(matches!(check_tip(network, &at(limit + 1), now), Err(ScanError::FutureTip { .. })), "{network:?}");
        }
    }

    /// The compiled-in table is `genesis/MANIFEST.derived`'s, read from the repository.
    #[test]
    fn story_21_18_the_compiled_genesis_hashes_are_the_manifests() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../genesis/MANIFEST.derived");
        let manifest = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("genesis/MANIFEST.derived could not be read at {path}: {e}"));
        for (name, network) in [("mainnet", Network::MainNet), ("testnet", Network::TestNet), ("localnet", Network::LocalNet)] {
            let key = format!("{name}.genesis_id = ");
            let line = manifest.lines().find_map(|l| l.strip_prefix(&key)).unwrap_or_else(|| panic!("genesis/MANIFEST.derived has no {name}.genesis_id"));
            let hex: String = genesis_id(network).iter().map(|b| format!("{b:02x}")).collect();
            assert_eq!(hex, line.trim(), "{name}");
        }
    }
}
