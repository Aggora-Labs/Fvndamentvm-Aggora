//! ⭐ **Story 21.23 (D-835, D-836; findings T3 and T17): two nodes means two, as far as a wallet can tell.** `[CANDIDATE]`; nothing here clears I-9.
//!
//! Three things, and what they cannot show:
//!
//! 1. **One node or two** ([`classify`]): both addresses are RESOLVED and compared as endpoints (the IP addresses and the port), not as spellings, so
//!    `localhost:18142` and `127.0.0.1:18142` are one node. Two loopback addresses are ONE MACHINE and one operator whatever their port; so are two addresses
//!    with an IP address in common. A name that resolves to several addresses is the same node as another if ANY address overlaps (one overlap is enough for
//!    one machine to answer both). Only the host the USER typed is handed to the system's resolver, never anything of a payment; `localhost` is never resolved
//!    (it is the literal `127.0.0.1`, as the transport dials it, Story 21.6); a failure to resolve is said by name ([`crate::words::endpoint_unresolved`]) and is
//!    never read as "different". ⭐ **D-917 (DW-2288): the addresses are read and resolved by the transport itself** ([`crate::grpc::endpoints`], with
//!    [`crate::grpc::system_resolver`]), through the transport's own parse, so this module judges the address that is dialled and opens nothing: the one module
//!    that can reach the network stays `grpc.rs`.
//! 2. **The identity key** ([`compare_identity`]): the node's own `Identify` answer, compared. It catches a MISCONFIGURATION only: a proxy relays the key, and one
//!    operator can run two keys.
//! 3. **The second node at a common tip** ([`compare_at_common_tip`]): block hashes and note roots over a whole range of header windows that ends at the common tip,
//!    through [`crate::compare`] (Story 21.11's comparison, reused). The range is chosen from the two tips and from nothing a payment chose, so the second node is
//!    sent range requests and never a payment, its id, its nullifier, its commitment or a height a payment chose (D-836, Ege). It is made at every run, whatever
//!    verdict the first node gave about a payment, a negative one included.
//!
//! ⚠️ **What this cannot show:** one operator running two nodes, or one intermediary on two plaintext links (Story 21.14's rewriter), still passes
//! ([`crate::words::TWO_NODES_CANNOT_SHOW`]). The answers are Story 21.24b (a pinned certificate names the machine) and Story 21.32 (the names).
use crate::compare::{self, CompareError, HeaderSource, Report, MARGIN_WINDOWS};
use crate::grpc::{endpoints, system_resolver, window_start, GrpcTransport, Resolver, HEADER_WINDOW};
use crate::submit::TransportError;
use agc_constants::Network;

/// How the two addresses relate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sameness {
    /// An IP address and the port are both shared: one node reached by two spellings. Refused.
    SameEndpoint,
    /// Not one endpoint, but one MACHINE: both are loopback (whatever their ports), or an IP address is shared. One operator; said, not refused.
    SameMachine,
    /// No address in common and not both loopback. (Not a proof of two operators: [`crate::words::TWO_NODES_CANNOT_SHOW`].)
    Different,
}

/// **Whether two addresses are one node** (see the module head), with the resolver given.
pub fn classify_with(a: &str, b: &str, resolve: Resolver<'_>) -> Result<Sameness, String> {
    let (ea, eb) = (endpoints(a, resolve)?, endpoints(b, resolve)?);
    if ea.iter().any(|x| eb.contains(x)) {
        return Ok(Sameness::SameEndpoint);
    }
    let loopback_a = ea.iter().all(|s| s.ip().is_loopback() || s.ip().is_unspecified());
    let loopback_b = eb.iter().all(|s| s.ip().is_loopback() || s.ip().is_unspecified());
    if (loopback_a && loopback_b) || ea.iter().any(|x| eb.iter().any(|y| x.ip() == y.ip())) {
        return Ok(Sameness::SameMachine);
    }
    Ok(Sameness::Different)
}

/// [`classify_with`] through the system's resolver.
pub fn classify(a: &str, b: &str) -> Result<Sameness, String> {
    classify_with(a, b, &system_resolver)
}

/// **The address check of every command that takes `--second-node`:** the same endpoint is refused (an error), the same machine is said (a line to print), a
/// name that cannot be resolved is refused by name. A literal-address pair needs no resolver at all.
pub fn check_addresses_with(node: &str, second: &str, resolve: Resolver<'_>) -> Result<Option<String>, String> {
    match classify_with(node, second, resolve)? {
        Sameness::SameEndpoint => Err(crate::words::same_node_refusal(second)),
        Sameness::SameMachine => Ok(Some(crate::words::same_machine(node, second))),
        Sameness::Different => Ok(None),
    }
}

/// [`check_addresses_with`] through the system's resolver.
pub fn check_addresses(node: &str, second: &str) -> Result<Option<String>, String> {
    check_addresses_with(node, second, &system_resolver)
}

// ---- the identity key -------------------------------------------------------------------------------------------------------------------------------

/// `tari.rpc.Empty`: the request of `Identify` names nothing.
#[derive(Clone, PartialEq, prost::Message)]
pub(crate) struct IdentifyRequest {}

/// `tari.rpc.NodeIdentity` (the fields the wallet reads: the key; the rest are skipped by the decoder).
#[derive(Clone, PartialEq, prost::Message)]
pub(crate) struct NodeIdentityReply {
    #[prost(bytes = "vec", tag = "1")]
    public_key: Vec<u8>,
}

const IDENTIFY: &str = "/tari.rpc.BaseNode/Identify";

pub(crate) fn identify(t: &GrpcTransport) -> Result<Vec<u8>, TransportError> {
    let r: NodeIdentityReply = t.call_unstamped(IDENTIFY, IdentifyRequest {})?;
    if r.public_key.is_empty() {
        return Err(TransportError::Protocol("it sent an empty identity key".into()));
    }
    Ok(r.public_key)
}

/// A node that can say its identity key.
pub trait IdentitySource {
    fn identity(&self) -> Result<Vec<u8>, String>;
}

impl IdentitySource for GrpcTransport {
    fn identity(&self) -> Result<Vec<u8>, String> {
        self.identify().map_err(|e| match e {
            TransportError::Rejected(m) | TransportError::Unreachable(m) | TransportError::Malformed(m) | TransportError::Protocol(m) => m,
        })
    }
}

/// What the two identity keys showed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IdentityCheck {
    /// The same key: one node reached by two addresses (a misconfiguration). Refused.
    Same,
    /// Two keys. (Says nothing about operators: [`crate::words::TWO_NODES_CANNOT_SHOW`].)
    Differ,
    /// A key was not read from one of them; the reason, named.
    NotCompared(String),
}

/// Compares the identity keys of two nodes. A node that does not offer the key is "not compared", never "different".
pub fn compare_identity<A: IdentitySource + ?Sized, B: IdentitySource + ?Sized>(a: (&str, &A), b: (&str, &B)) -> IdentityCheck {
    let ka = match a.1.identity() {
        Ok(k) => k,
        Err(e) => return IdentityCheck::NotCompared(format!("{} did not give its identity key: {e}", a.0)),
    };
    let kb = match b.1.identity() {
        Ok(k) => k,
        Err(e) => return IdentityCheck::NotCompared(format!("{} did not give its identity key: {e}", b.0)),
    };
    if ka == kb {
        IdentityCheck::Same
    } else {
        IdentityCheck::Differ
    }
}

/// **The whole check before a second node is used:** the addresses (refused when one endpoint, said when one machine) and then the identity keys (refused when
/// equal, said when not read). Returns the lines to print. `Err` is a refusal.
pub fn check_pair<A: IdentitySource + ?Sized, B: IdentitySource + ?Sized>(node: (&str, &A), second: (&str, &B), resolve: Resolver<'_>) -> Result<Vec<String>, String> {
    let mut lines: Vec<String> = check_addresses_with(node.0, second.0, resolve)?.into_iter().collect();
    match compare_identity(node, second) {
        IdentityCheck::Same => return Err(crate::words::same_identity_refusal(second.0)),
        IdentityCheck::Differ => lines.push(crate::words::identity_differs(node.0, second.0)),
        IdentityCheck::NotCompared(why) => lines.push(crate::words::identity_not_compared(&why)),
    }
    lines.push(crate::words::TWO_NODES_CANNOT_SHOW.to_string());
    Ok(lines)
}

// ---- the tip ----------------------------------------------------------------------------------------------------------------------------------------

/// A node that can say the height of its tip.
pub trait TipSource {
    fn tip_height(&self) -> Result<u64, String>;
}

impl TipSource for GrpcTransport {
    fn tip_height(&self) -> Result<u64, String> {
        self.public_notes(0, 0).map(|p| p.tip.height).map_err(|e| match e {
            TransportError::Rejected(m) | TransportError::Unreachable(m) | TransportError::Malformed(m) | TransportError::Protocol(m) => m,
        })
    }
}

/// How many whole windows the comparison at the tip covers (the tip's own and the ones before it).
pub const TIP_WINDOWS: u64 = 1 + MARGIN_WINDOWS;

/// What a comparison at the common tip found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TipComparison {
    pub report: Report,
    /// The two nodes' tips as each said them.
    pub tips: (u64, u64),
    /// The highest block both served: the common height.
    pub common_height: u64,
}

/// **The range `[start, end)` compared at a common tip:** whole aligned windows that end with the window holding the LOWER tip. It is a function of the two tips alone.
pub fn tip_range(common_tip: u64) -> (u64, u64) {
    let last = window_start(common_tip.max(1), HEADER_WINDOW);
    let start = last.saturating_sub((TIP_WINDOWS - 1) * HEADER_WINDOW).max(1);
    (start, last + HEADER_WINDOW)
}

/// **Compares two nodes by block hash and note root over a whole range of header windows at their common tip**, and says the first height where they differ.
/// Nothing a payment chose is in what either node is asked.
pub fn compare_at_common_tip<A, B>(a: (&str, &A), b: (&str, &B), network: Network) -> Result<TipComparison, CompareError>
where
    A: HeaderSource + TipSource + ?Sized,
    B: HeaderSource + TipSource + ?Sized,
{
    let tip = |name: &str, s: &A| s.tip_height().map_err(|why| CompareError::Node { node: name.to_string(), why });
    let tip_b = |name: &str, s: &B| s.tip_height().map_err(|why| CompareError::Node { node: name.to_string(), why });
    let tips = (tip(a.0, a.1)?, tip_b(b.0, b.1)?);
    let common = tips.0.min(tips.1);
    let (start, end) = tip_range(common);
    let report = compare::compare((a.0, a.1), (b.0, b.1), network, start, end)?;
    let common_height = report.served_to.0.min(report.served_to.1);
    Ok(TipComparison { report, tips, common_height })
}

/// **The lines `status` and `scan` print for a second node's comparison** (the same words for both): what was asked, what each served, and the result. Never
/// an error for a node that could not be compared: the reason is said and nothing else changes.
pub fn comparison_lines<A, B>(a: (&str, &A), b: (&str, &B), network: Network) -> Vec<String>
where
    A: HeaderSource + TipSource + ?Sized,
    B: HeaderSource + TipSource + ?Sized,
{
    let (n1, n2) = (crate::words::your_node(a.0), crate::words::your_second_node(b.0));
    match compare_at_common_tip((&n1, a.1), (&n2, b.1), network) {
        Err(e) => vec![crate::words::second_not_compared(&e.to_string())],
        Ok(c) if c.report.compared == 0 && c.report.first_difference.is_none() => vec![crate::words::second_nothing_compared(&n1, c.tips.0, &n2, c.tips.1)],
        Ok(c) => {
            let mut v = vec![crate::words::second_asked(&n1, &n2, c.report.start, c.report.end, c.tips)];
            match &c.report.first_difference {
                None => v.push(crate::words::second_agreed(&n1, &n2, c.report.compared, c.common_height)),
                Some(d) => v.push(crate::words::second_differs(&n1, &n2, d)),
            }
            v
        },
    }
}
