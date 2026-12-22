//! ⭐ **Story 21.11 (D-835, D-836, T16): `compare-archive`, the archive's blocks against a second node, without sending it the payment.**
//!
//! The wallet takes the heights of the blocks its archived payments are in and asks BOTH nodes for the stripped headers of a whole RANGE it chooses
//! ([`chosen_range`]); it compares the block hash and the note root height by height ([`compare`]) and says the first height where they differ, and whose word
//! each side is. It checks the CHAIN, not the payments: **the second node is sent range requests (two heights) and nothing else: not a payment's bytes, its
//! nullifier, its id, its commitment, and no height a payment chose** (D-836, Ege: a comparison at the payment's height names that height).
//!
//! **The margin, and why.** The range starts one whole header window ([`crate::grpc::HEADER_WINDOW`], 128 blocks) before the window that holds the lowest archived
//! block and ends one whole window after the window that holds the highest; every request is one ALIGNED window (Story 22.9: a multiple of the window counted from
//! block 1), so what a node sees is a set of whole windows, never the block a payment is in or the payment's position in one, and with one archived payment the
//! range is three windows with the payment in the middle one, as it is with any other block of that window. A node that serves the range learns "this wallet has
//! archived payments somewhere in these blocks" and no more.
//!
//! ⚠️ **Agreement of two nodes is not proof** ([`crate::words::COMPARE_NOT_PROOF`]): two nodes can serve one invented chain, and nothing here checks work. What a
//! difference shows is that one of the two is wrong, and not which. What defines "two nodes" is Story 21.23.
use crate::evidence::{self, ChainHeader};
use crate::grpc::{window_start, GrpcTransport, HeaderPage, HeaderRefusal, HEADER_WINDOW};
use crate::hash::Field;
use agc_constants::Network;

/// A node the wallet can ask for a range of stripped headers.
pub trait HeaderSource {
    /// The headers of the blocks in `[start, end)`.
    fn header_range(&self, start: u64, end: u64) -> Result<HeaderPage, HeaderRefusal>;
}

impl HeaderSource for GrpcTransport {
    fn header_range(&self, start: u64, end: u64) -> Result<HeaderPage, HeaderRefusal> {
        GrpcTransport::header_range(self, start, end)
    }
}

/// How many whole windows of other blocks the range has on each side of the archived ones.
pub const MARGIN_WINDOWS: u64 = 1;

/// The widest range this command compares: past it the archive spans too much of the chain for one command, and the command says so rather than compare
/// a part (which part would be a choice a payment made).
pub const MAX_COMPARE_BLOCKS: u64 = 65_536;

/// **The range `[start, end)` that covers `heights` and a margin of other blocks on both sides** (see the module comment); `None` for no height.
pub fn chosen_range(heights: &[u64]) -> Option<(u64, u64)> {
    let lowest = *heights.iter().min()?;
    let highest = *heights.iter().max()?;
    let start = window_start(lowest, HEADER_WINDOW).saturating_sub(MARGIN_WINDOWS * HEADER_WINDOW).max(1);
    let end = window_start(highest, HEADER_WINDOW).saturating_add(HEADER_WINDOW * (1 + MARGIN_WINDOWS));
    Some((start, end))
}

/// What one height showed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Difference {
    pub height: u64,
    pub hash: (Field, Field),
    pub note_root: (Field, Field),
}

impl Difference {
    pub fn hash_differs(&self) -> bool {
        self.hash.0 != self.hash.1
    }
    pub fn note_root_differs(&self) -> bool {
        self.note_root.0 != self.note_root.1
    }
}

/// What a comparison found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    pub start: u64,
    pub end: u64,
    /// How many heights both nodes served and agreed on, up to the first difference.
    pub compared: u64,
    pub first_difference: Option<Difference>,
    /// The highest height each node served inside the range (0 when none).
    pub served_to: (u64, u64),
}

/// Why a comparison could not be made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CompareError {
    NothingArchived,
    TooWide { blocks: u64 },
    /// A node does not offer the headers, keeps none of the range, or served headers that are not what was asked for.
    Node { node: String, why: String },
}

impl std::fmt::Display for CompareError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CompareError::NothingArchived => f.write_str(crate::words::COMPARE_NOTHING_ARCHIVED),
            CompareError::TooWide { blocks } => f.write_str(&crate::words::compare_too_wide(*blocks, MAX_COMPARE_BLOCKS)),
            CompareError::Node { node, why } => f.write_str(&crate::words::compare_node_failed(node, why)),
        }
    }
}

/// The headers of `[start, end)` from one node, read, hashed on `network` and held to what was asked: the height of each, and each one's parent the one before.
/// Whole aligned windows are asked for; a shorter answer ends the range (the node's tip).
fn fetch<S: HeaderSource + ?Sized>(source: &S, name: &str, network: Network, start: u64, end: u64) -> Result<Vec<ChainHeader>, CompareError> {
    let net = evidence::network_byte(network);
    let fail = |why: String| CompareError::Node { node: name.to_string(), why };
    let mut out: Vec<ChainHeader> = Vec::new();
    let mut next = start;
    while next < end {
        let to = (window_start(next, HEADER_WINDOW) + HEADER_WINDOW).min(end);
        let page = match source.header_range(next, to) {
            Ok(p) => p,
            Err(HeaderRefusal::NotOffered) => return Err(fail(crate::words::HEADERS_NOT_OFFERED.into())),
            Err(HeaderRefusal::Pruned(floor)) => return Err(fail(crate::words::headers_pruned_below(floor))),
            Err(HeaderRefusal::Failed(e)) => {
                use crate::submit::TransportError as T;
                return Err(fail(match e {
                    T::Rejected(m) | T::Unreachable(m) | T::Malformed(m) | T::Protocol(m) => m,
                }));
            },
        };
        let asked = to - next;
        if page.headers.is_empty() {
            break;
        }
        if page.headers.len() as u64 > asked {
            return Err(fail(format!("it served {} headers where at most {} were asked for", page.headers.len(), asked)));
        }
        for bytes in &page.headers {
            let h = evidence::read_stripped_header(net, bytes).ok_or_else(|| fail(format!("a header it served is {} bytes, not {}", bytes.len(), evidence::STRIPPED_HEADER_BYTES)))?;
            let want = start + out.len() as u64;
            if h.height != want {
                return Err(fail(format!("it served the header of block {} where block {want} was asked for", h.height)));
            }
            if let Some(before) = out.last() {
                if h.prev_hash != before.hash {
                    return Err(fail(format!("its header of block {} does not name its header of block {} as its parent", h.height, before.height)));
                }
            }
            out.push(h);
        }
        // A page shorter than the window asked for is the node's tip: the range ends there, and the next request is never started inside a window
        // (every request stays a whole window, a function of the tip alone, so a hostile second node cannot steer the next request: D-926 item 1).
        if (page.headers.len() as u64) < asked {
            break;
        }
        next = start + out.len() as u64;
    }
    Ok(out)
}

/// **Compares two nodes over `[start, end)`, height by height**, on the block hash and the note root, and reports the first height where they differ. Heights
/// only one of them serves (its tip is lower) are not a difference: they are the end of what could be compared, and `served_to` says where each ended.
pub fn compare<A: HeaderSource + ?Sized, B: HeaderSource + ?Sized>(a: (&str, &A), b: (&str, &B), network: Network, start: u64, end: u64) -> Result<Report, CompareError> {
    if end.saturating_sub(start) > MAX_COMPARE_BLOCKS {
        return Err(CompareError::TooWide { blocks: end - start });
    }
    let ha = fetch(a.1, a.0, network, start, end)?;
    let hb = fetch(b.1, b.0, network, start, end)?;
    let served_to = (ha.last().map_or(0, |h| h.height), hb.last().map_or(0, |h| h.height));
    let mut compared = 0;
    for (x, y) in ha.iter().zip(hb.iter()) {
        if x.hash != y.hash || x.note_root != y.note_root {
            return Ok(Report { start, end, compared, first_difference: Some(Difference { height: x.height, hash: (x.hash, y.hash), note_root: (x.note_root, y.note_root) }), served_to });
        }
        compared += 1;
    }
    Ok(Report { start, end, compared, first_difference: None, served_to })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    const NET: Network = Network::LocalNet;

    fn header(height: u64, prev: &Field, stamp: u64, note_root: u8) -> Vec<u8> {
        let mut h = vec![0u8; 2];
        h.extend(height.to_le_bytes());
        h.extend(prev);
        h.extend(stamp.to_le_bytes());
        h.extend([note_root; 32]);
        h.extend([0x33; 32]);
        h.push(2);
        h.extend([0x44; 32]);
        h.extend(0u64.to_le_bytes());
        assert_eq!(h.len(), evidence::STRIPPED_HEADER_BYTES);
        h
    }

    /// A chain of `n` blocks (heights 1..=n); the block at `fork` (and every one above it) is made with another note root or another time.
    fn chain(n: u64, fork: Option<(u64, bool)>) -> Vec<Vec<u8>> {
        let mut out = Vec::new();
        let mut prev = [0u8; 32];
        for height in 1..=n {
            let (root, stamp) = match fork {
                Some((at, true)) if height >= at => (0x99, 1_000 + height),
                Some((at, false)) if height >= at => (0x11, 7_000 + height),
                _ => (0x11, 1_000 + height),
            };
            let bytes = header(height, &prev, stamp, root);
            prev = evidence::read_stripped_header(evidence::network_byte(NET), &bytes).unwrap().hash;
            out.push(bytes);
        }
        out
    }

    /// A scripted node that serves a chain and records every request it gets.
    struct Scripted {
        chain: Vec<Vec<u8>>,
        log: RefCell<Vec<(u64, u64)>>,
    }

    impl Scripted {
        fn new(chain: Vec<Vec<u8>>) -> Self {
            Scripted { chain, log: RefCell::default() }
        }
    }

    impl HeaderSource for Scripted {
        fn header_range(&self, start: u64, end: u64) -> Result<HeaderPage, HeaderRefusal> {
            self.log.borrow_mut().push((start, end));
            let headers = (start..end).filter_map(|h| self.chain.get(h as usize - 1).cloned()).collect();
            Ok(HeaderPage { max_range: HEADER_WINDOW, headers })
        }
    }

    /// Story 21.11: the range covers every archived block and at least one whole window of other blocks each side, aligned, so the block a payment is in is not
    /// the middle of what is asked.
    #[test]
    fn story_21_11_the_range_includes_a_margin_on_both_sides() {
        for heights in [vec![500u64], vec![1], vec![300, 900, 5_000]] {
            let (start, end) = chosen_range(&heights).unwrap();
            let (lo, hi) = (*heights.iter().min().unwrap(), *heights.iter().max().unwrap());
            assert!(start >= 1 && (start == 1 || start + HEADER_WINDOW <= window_start(lo, HEADER_WINDOW)), "{heights:?}: a margin below ({start})");
            assert!(end >= window_start(hi, HEADER_WINDOW) + 2 * HEADER_WINDOW, "{heights:?}: a margin above ({end})");
            assert!(start <= lo && hi < end);
            assert_eq!((start - 1) % HEADER_WINDOW, 0, "aligned start");
            assert_eq!((end - 1) % HEADER_WINDOW, 0, "aligned end");
        }
        assert_eq!(chosen_range(&[]), None);
        // The same range for two payments in the same window: the position inside the window is not in the request.
        assert_eq!(chosen_range(&[500]), chosen_range(&[510]));
    }

    /// Story 21.11: a differing block hash (another time, same note root) is found at the right height, and says which of the two differed.
    #[test]
    fn story_21_11_the_comparison_finds_a_differing_hash_at_the_right_height() {
        let a = Scripted::new(chain(600, None));
        let b = Scripted::new(chain(600, Some((420, false))));
        let r = compare(("a:1", &a), ("b:2", &b), NET, 1, 601).unwrap();
        let d = r.first_difference.expect("a difference");
        assert_eq!(d.height, 420);
        assert!(d.hash_differs() && !d.note_root_differs());
        assert_eq!(r.compared, 419);
    }

    /// Story 21.11: a differing note root is found at the right height.
    #[test]
    fn story_21_11_the_comparison_finds_a_differing_note_root_at_the_right_height() {
        let a = Scripted::new(chain(600, None));
        let b = Scripted::new(chain(600, Some((257, true))));
        let r = compare(("a:1", &a), ("b:2", &b), NET, 1, 601).unwrap();
        let d = r.first_difference.expect("a difference");
        assert_eq!(d.height, 257);
        assert!(d.note_root_differs());
        let same = compare(("a:1", &a), ("a:1", &a), NET, 1, 601).unwrap();
        assert!(same.first_difference.is_none() && same.compared == 600);
        // A node whose tip is lower is the end of the comparison, not a difference.
        let short = Scripted::new(chain(300, None));
        let r = compare(("a:1", &a), ("s:3", &short), NET, 1, 601).unwrap();
        assert!(r.first_difference.is_none() && r.compared == 300 && r.served_to == (600, 300));
    }

    /// Story 21.11: what the second node is sent is range requests inside the chosen range, whole aligned windows, and no byte string derived from a payment.
    #[test]
    fn story_21_11_the_second_node_is_sent_only_the_chosen_range_and_never_the_payment() {
        let wire = vec![0xAB; 751];
        let id = evidence::transaction_id(evidence::network_byte(NET), &wire);
        let nullifier = [0x5Eu8; 32];
        let commitment = [0xC0u8; 32];
        let archived_height = 515u64;
        let (start, end) = chosen_range(&[archived_height]).unwrap();
        let a = Scripted::new(chain(900, None));
        let b = Scripted::new(chain(900, None));
        compare(("a:1", &a), ("b:2", &b), NET, start, end).unwrap();
        let log = b.log.borrow();
        assert!(!log.is_empty());
        for (s, e) in log.iter() {
            assert!(*s >= start && *e <= end, "({s}, {e}) is outside [{start}, {end})");
            assert_eq!((s - 1) % HEADER_WINDOW, 0, "a whole aligned window");
        }
        // The request is two heights, and a request of two heights is all there is: the bytes a request holds are those heights.
        let sent: Vec<u8> = log.iter().flat_map(|(s, e)| s.to_le_bytes().into_iter().chain(e.to_le_bytes())).collect();
        for (name, needle) in [("the payment", wire.as_slice()), ("its id", id.as_slice()), ("its nullifier", nullifier.as_slice()), ("its commitment", commitment.as_slice())] {
            assert!(!sent.windows(needle.len()).any(|w| w == needle), "{name} is in what was sent");
        }
        // No request is for a single block, and none is for the archived block alone.
        assert!(log.iter().all(|(s, e)| e - s > 1 && !(*s == archived_height && *e == archived_height + 1)));
        // The widest range is refused by name, and compares nothing.
        assert!(matches!(compare(("a:1", &a), ("b:2", &b), NET, 1, MAX_COMPARE_BLOCKS + 2), Err(CompareError::TooWide { .. })));
    }

    /// Story 21.11, Part 3: there is no command that undoes an archive. A spent mark is a fact at a height and a rollback undoes it (Stories 21.9 and 21.19).
    #[test]
    fn story_21_11_no_undo_command_exists() {
        let main = include_str!("main.rs");
        let table = main.lines().find(|l| l.contains("commands: create, restore")).expect("the command list of main.rs");
        for word in ["undo", "unarchive", "restore-archive", "reopen", "unspend"] {
            assert!(!table.contains(word) && !main.contains(&format!("\"{word}\"")), "a command named {word}");
        }
    }
}
