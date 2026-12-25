// Copyright 2026. The AggoraCoin Project
//
// Story 17.20 (D-828, D-829 A6; EA-11): **the list set of a block is a function of its header's `version`.**
//
// Before this story `body_root` and the block codec were fixed to six lists, so a seventh list (D-222's "a new proof list at 0
// bytes") would have changed `body_root` for EVERY block: a hard fork with a store migration, not a scheduled activation (Story 14.8a
// measured the cost of the first use: 60 files and a moved genesis). Now each header version names its ordered list set, here, and
// `body_root_from_ids`, `AgcBlock::to_bytes`/`decode_body`/`encoded_len` and the pruned record's root recompute read it.
//
// **The rules.**
// - A version's set is an ordered list of [`ListSlot`]s: the lists whose root is folded into `body_root` and whose `u32` count is on
//   the wire, in that order. (The coinbase and the payments are not lists of the set: they are always first, as they have always been.)
// - A list NOT in the set has no root and no count: nothing is hashed or written for it, and a body that carries items for it is
//   refused by name (`AgcBlockError::ListNotInSet`).
// - A list marked [`SlotState::Retired`] stays in the set (its root is still folded, its count still on the wire) and **its count MUST
//   be zero**: a non-zero count is refused by name (`AgcBlockError::ListRetired`), at decode before any item of that list is parsed.
// - An unknown version has no entry: `list_set` returns `None` and every caller refuses by name (`AgcBlockError::UnknownListSet`),
//   never a default and never a panic.
// - **Version 0 is today's six lists in today's order, all Active**, so at version 0 every root and every wire byte is what it was
//   before this story (golden corpus: `lists_tests.rs`).
//
// **How an activation is scheduled:** a `ConsensusConstants` entry with `effective_from_height` whose `valid_blockchain_version_range`
// names the new version, PLUS an entry in [`LIST_SETS`] below. A test (`list_set_every_version_a_network_can_schedule_has_an_entry`)
// fails when the schedule names a version the table lacks. The activation costs 4 B per added list per block (its count), not 0.
use super::AgcBlockError;

/// The lists a block carries after its payments, by name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListId {
    Awards,
    StageActions,
    Cancels,
    Foundation,
    Term,
    TwoInput,
    /// ⭐ **Story 17.21 (D-828; `test-list7` only): the TEST-ONLY SEVENTH list**, version 1's last (see [`VERSION_1_TEST_LIST7`]). It exists in no non-feature build.
    #[cfg(feature = "test-list7")]
    TestSeventh,
}

/// Every list a body can carry, in the order [`check_lists_allowed`] judges them (the cfg'd one last).
const ALL_LISTS: &[ListId] = &[
    ListId::Awards,
    ListId::StageActions,
    ListId::Cancels,
    ListId::Foundation,
    ListId::Term,
    ListId::TwoInput,
    #[cfg(feature = "test-list7")]
    ListId::TestSeventh,
];

impl ListId {
    /// The list's name in an error and in a `Truncated` section.
    pub const fn name(self) -> &'static str {
        match self {
            ListId::Awards => "awards",
            ListId::StageActions => "stage actions",
            ListId::Cancels => "cancellations",
            ListId::Foundation => "Foundation payments",
            ListId::Term => "term items",
            ListId::TwoInput => "two-input payments",
            #[cfg(feature = "test-list7")]
            ListId::TestSeventh => "test-only seventh list",
        }
    }
}

/// Whether a list of a version's set may carry items.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlotState {
    Active,
    /// Still in the set (root folded, count on the wire) but its count MUST be zero.
    Retired,
}

/// One list of a version's ordered set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ListSlot {
    pub list: ListId,
    pub state: SlotState,
}

const fn active(list: ListId) -> ListSlot {
    ListSlot { list, state: SlotState::Active }
}

/// The version every network's genesis carries: today's six lists in today's order, all active.
pub const GENESIS_VERSION: u16 = 0;

/// **Version 0**: awards, stage actions, cancellations, Foundation payments, term items, two-input payments (the sixth, LAST: Story 14.8a).
pub const VERSION_0: [ListSlot; 6] = [
    active(ListId::Awards),
    active(ListId::StageActions),
    active(ListId::Cancels),
    active(ListId::Foundation),
    active(ListId::Term),
    active(ListId::TwoInput),
];

/// ⭐ **Story 17.21 (`test-list7` only): version 1 is version 0's six lists in the same order PLUS the test-only seventh list, LAST.** So the rule "the last list's
/// count must account for EXACTLY the remaining bytes" moves from the two-input list (version 0) to the test list (version 1).
#[cfg(feature = "test-list7")]
pub const VERSION_1_TEST_LIST7: [ListSlot; 7] = [
    active(ListId::Awards),
    active(ListId::StageActions),
    active(ListId::Cancels),
    active(ListId::Foundation),
    active(ListId::Term),
    active(ListId::TwoInput),
    active(ListId::TestSeventh),
];

/// The header version the test-only seventh list activates under.
#[cfg(feature = "test-list7")]
pub const TEST_LIST7_VERSION: u16 = 1;

/// The marker string compiled ONLY under `test-list7` (CI greps the release binaries for it, with a positive control).
#[cfg(feature = "test-list7")]
pub const TEST_LIST7_MARKER: &str = "AGC-LOCALNET-TEST-LIST7-v1-NOT-FOR-RELEASE";

/// **The one definition of the list sets**: `(version, its ordered set)`. A new activation adds a row here (and a `ConsensusConstants` entry).
///
/// ⛔ The two `#[cfg(test)]` rows are HYPOTHETICAL sets for the unit tests (a retired list, an omitted list); they do not exist in any non-test build,
/// and the version numbers are far from any a schedule would name.
pub const LIST_SETS: &[(u16, &[ListSlot])] = &[
    (GENESIS_VERSION, &VERSION_0),
    #[cfg(feature = "test-list7")]
    (TEST_LIST7_VERSION, &VERSION_1_TEST_LIST7),
    #[cfg(test)]
    (TEST_RETIRES_TERM, &TEST_V_RETIRES_TERM),
    #[cfg(test)]
    (TEST_OMITS_CANCELS, &TEST_V_OMITS_CANCELS),
];

/// Test only: a set that retires the term list (it stays in the set; its count must be zero).
#[cfg(test)]
pub const TEST_RETIRES_TERM: u16 = 1001;
#[cfg(test)]
pub const TEST_V_RETIRES_TERM: [ListSlot; 6] = [
    active(ListId::Awards),
    active(ListId::StageActions),
    active(ListId::Cancels),
    active(ListId::Foundation),
    ListSlot { list: ListId::Term, state: SlotState::Retired },
    active(ListId::TwoInput),
];
/// Test only: a set that omits the cancellations list (no root, no count).
#[cfg(test)]
pub const TEST_OMITS_CANCELS: u16 = 1002;
#[cfg(test)]
pub const TEST_V_OMITS_CANCELS: [ListSlot; 5] = [
    active(ListId::Awards),
    active(ListId::StageActions),
    active(ListId::Foundation),
    active(ListId::Term),
    active(ListId::TwoInput),
];

/// The ordered list set of `version`, or `None` for a version with no entry.
pub fn list_set(version: u16) -> Option<&'static [ListSlot]> {
    LIST_SETS.iter().find(|(v, _)| *v == version).map(|(_, set)| *set)
}

/// [`list_set`], refusing a version with no entry by name.
pub fn resolve(version: u16) -> Result<&'static [ListSlot], AgcBlockError> {
    list_set(version).ok_or(AgcBlockError::UnknownListSet(version))
}

/// Every version that has a table entry, ascending in table order.
pub fn known_versions() -> impl Iterator<Item = u16> {
    LIST_SETS.iter().map(|(v, _)| *v)
}

/// The bytes the counts of `set` take on the wire (4 B a list): an empty block's list trailer.
pub fn counts_wire_bytes(set: &[ListSlot]) -> usize {
    set.len().saturating_mul(4)
}

/// Whether `set` carries `list` at all.
pub fn contains(set: &[ListSlot], list: ListId) -> bool {
    set.iter().any(|s| s.list == list)
}

/// **The one refusal of items a version's set cannot carry**: a list outside the set must be empty (`ListNotInSet`), and a retired list
/// must be empty (`ListRetired`). `len_of` is the body's count for each list.
pub fn check_lists_allowed(set: &[ListSlot], version: u16, len_of: impl Fn(ListId) -> usize) -> Result<(), AgcBlockError> {
    for &list in ALL_LISTS {
        if len_of(list) == 0 {
            continue;
        }
        match set.iter().find(|s| s.list == list) {
            None => return Err(AgcBlockError::ListNotInSet { list: list.name(), version }),
            Some(ListSlot { state: SlotState::Retired, .. }) => return Err(AgcBlockError::ListRetired { list: list.name(), version }),
            Some(_) => {},
        }
    }
    Ok(())
}

/// The pruned record's layout is version 0's (Story 6.4, 14.8a): a record of any other set is refused by name until its layout exists.
pub fn require_pruned_layout(version: u16) -> Result<(), AgcBlockError> {
    match list_set(version) {
        Some(set) if set == VERSION_0.as_slice() => Ok(()),
        Some(_) => Err(AgcBlockError::ListSetNotPrunable(version)),
        None => Err(AgcBlockError::UnknownListSet(version)),
    }
}

/// **Story 17.21: the start-up gate for the test-only seventh list.** A build compiled with `test-list7` is honoured on LocalNet alone: on any other network
/// this is an error (called by `agc_selector::check_start_network` before a database opens), and so is a set `AGC_LOCALNET_LIST7_HEIGHT` that is not a height of
/// at least 1. `feature_compiled` is passed so the rule is testable in a build without the feature; without it this is always `Ok` (the variable is never read).
/// The message names the marker only in a build that carries it (a default binary must not contain the marker string).
pub fn check_test_list7_network(
    feature_compiled: bool,
    network: tari_common::configuration::Network,
    height_env: Option<&str>,
) -> Result<(), String> {
    if !feature_compiled {
        return Ok(());
    }
    if network != tari_common::configuration::Network::LocalNet {
        #[cfg(feature = "test-list7")]
        let marker = TEST_LIST7_MARKER;
        #[cfg(not(feature = "test-list7"))]
        let marker = "";
        return Err(format!(
            "this build carries the test-list7 feature ({marker}), which is honoured on LocalNet alone; refusing to start on {network:?}"
        ));
    }
    #[cfg(feature = "test-list7")]
    tari_transaction_components::consensus::ConsensusConstants::parse_test_list7_height(height_env)?;
    #[cfg(not(feature = "test-list7"))]
    let _ = height_env;
    Ok(())
}

/// A list set as numbers: `list/state` of each slot, in the order of the set.
fn slots(set: &[ListSlot]) -> String {
    set.iter().map(|s| format!("{}/{}", s.list as u8, s.state as u8)).collect::<Vec<_>>().join(",")
}

/// The judging order ([`ALL_LISTS`]), then the set the genesis version names in [`LIST_SETS`]. The test-only list and the hypothetical
/// sets of the unit tests are left out, so every build of a release and of its tests renders the same text.
fn list_sets() -> String {
    let all = ALL_LISTS.iter().copied();
    #[cfg(feature = "test-list7")]
    let all = all.filter(|l| *l != ListId::TestSeventh);
    let order = all.map(|l| (l as u8).to_string()).collect::<Vec<_>>().join(",");
    let genesis = LIST_SETS.iter().find(|(v, _)| *v == GENESIS_VERSION).map(|(_, set)| slots(set)).unwrap_or_default();
    format!("{order};{genesis}")
}

/// Story 26.2 (D-919, D-925): the rules of this file that the genesis manifest carries, each read from the constant itself.
pub(crate) fn genesis_values() -> Vec<(&'static str, String)> {
    vec![
        ("GENESIS_VERSION", GENESIS_VERSION.to_string()),
        ("VERSION_0", slots(&VERSION_0)),
        ("LIST_SETS", list_sets()),
    ]
}
