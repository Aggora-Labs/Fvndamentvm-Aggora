//! Genesis-frozen constants the node and the wallet both read, most of them per network, and nothing else (Story 3.4, D-91 section 3, DW-205).
//!
//! The node and the wallet must agree on these numbers, and neither may import the other (Story 3.1, D-41 item 3), and
//! `reference/phase1-math` may never learn what a network is (D-89 section 2, NFR4). This crate is the one copy of the
//! numbers in code; `docs/mechanisms.md` section 2 is where they are defined (`ROOT_WINDOW_LEN` has no row there: D-18 froze it). Its dependency list is empty
//! (`tests/constants.rs` asserts it), so mainnet's 43,200 is a literal here: the node's and the wallet's tests pin it to
//! `phase1_math::BLOCKS_PER_EPOCH`.

/// The networks AGC runs on. Mirrors the node's `tari_common::configuration::Network` for the three AGC networks; the
/// node maps its own enum onto this one at the call site.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Network {
    MainNet,
    TestNet,
    LocalNet,
}

/// Blocks in an epoch on mainnet: 43,200, about a month at the 60 s target (Story 1.25, D-805; 21,600 at 120 s, Story 1.8; `docs/mechanisms.md`
/// section 2 defines it). A test fails if this is anything else, and another test pins it to `phase1_math::BLOCKS_PER_EPOCH` in the node.
pub const AGC_BLOCKS_PER_EPOCH_MAINNET: u64 = 43_200;
/// Testnet: 1,440 blocks, about one day at 60 s (Story 1.25 kept the day; 720 at 120 s).
pub const AGC_BLOCKS_PER_EPOCH_TESTNET: u64 = 1_440;
/// Localnet: 10 blocks, kept at 60 s: a test convenience by configuration (Story 10.7's term boundary at height 3,000 rests on it).
pub const AGC_BLOCKS_PER_EPOCH_LOCALNET: u64 = 10;

/// Blocks in an epoch on `network` (Story 8.7a, D-89 section 2): one number per network, for the chain's life. It takes a
/// network and **no height and no constants entry**, so it cannot ramp and cannot disagree with itself.
pub const fn agc_blocks_per_epoch(network: Network) -> u64 {
    match network {
        Network::MainNet => AGC_BLOCKS_PER_EPOCH_MAINNET,
        Network::TestNet => AGC_BLOCKS_PER_EPOCH_TESTNET,
        Network::LocalNet => AGC_BLOCKS_PER_EPOCH_LOCALNET,
    }
}

/// **How far ahead of its own clock a node accepts a block's timestamp**, in seconds. Defined here since Story 21.18 so that the wallet reads the node's own
/// number (it refuses a tip dated further ahead) and holds no copy; the node's consensus constants take theirs from here (its register row is
/// `future_time_limit`). TestNet and MainNet: `4 x` the 60 s block target (D-833; the node asserts the product at compile time). Localnet: unchanged.
pub const fn agc_future_time_limit(network: Network) -> u64 {
    match network {
        Network::MainNet | Network::TestNet => 240,
        Network::LocalNet => 540,
    }
}

/// **Story 9.12 (D-204 P-2, D-205): how deep a first release's sync must be.** Mainnet: 1,440, which is `MAX_REWIND_DEPTH`, a day at 60 s
/// (Story 1.25, D-810 section 4; 720 at 120 s; a node test pins it; beyond that depth no node follows a reorg, D-55). Testnet 120 (two hours,
/// kept from 60 at 120 s) and localnet 3 (kept) so a worker need not wait a day to test.
pub const AGC_FIRST_RELEASE_DEPTH_MAINNET: u64 = 1_440;
pub const AGC_FIRST_RELEASE_DEPTH_TESTNET: u64 = 120;
pub const AGC_FIRST_RELEASE_DEPTH_LOCALNET: u64 = 3;

/// The depth a first release waits for, on `network`: a network and **no height and no constants entry** (the
/// `agc_blocks_per_epoch` shape), so it cannot ramp.
pub const fn agc_first_release_depth(network: Network) -> u64 {
    match network {
        Network::MainNet => AGC_FIRST_RELEASE_DEPTH_MAINNET,
        Network::TestNet => AGC_FIRST_RELEASE_DEPTH_TESTNET,
        Network::LocalNet => AGC_FIRST_RELEASE_DEPTH_LOCALNET,
    }
}

/// **Story 16.38 (D-824 section 1, D-825 section 1, DW-1024): the first leaf (index 0) of each network's note tree**, as the 32 big-endian bytes of the
/// field element `L(net) = H(TAG_NETWORK_LEAF, net byte, G0_hi, G0_lo)`, where `G0` is the network's AGC genesis block hash with `header.note_root` set to
/// the empty tree's root. A leaf only that network's tree holds, so after it no root of one network's tree equals a root of another's. The node DERIVES it
/// (`tari_core::blocks::genesis_block::network_leaf`, tested to equal these literals and to be what `genesis/MANIFEST.derived` records); the wallet
/// has it COMPILED IN, never from its node (a node that chose it could choose the tree the wallet proves against: D-803). Nobody knows an opening for
/// it. A literal here, as the epoch lengths are, because this crate has no dependencies; the node's test is what fails if the two ever differ.
pub const fn agc_network_leaf(network: Network) -> [u8; 32] {
    match network {
        Network::MainNet => hex32(b"1757c38fe85bcfee3d2d2549b4c03856a7d1c03d9df4294a8538d9e6e4693791"),
        Network::TestNet => hex32(b"276875d7e509e913b17b269d3b051c85f83723bbe4f07579ad6df2c29a766722"),
        Network::LocalNet => hex32(b"16c9e0bbed0db3eaabf32f25805d8481e97ac59eec9c1c29c97caaac904671f7"),
    }
}

/// **Frozen parameter (D-18, the founder, 2026-09-22): the recent-root window, in blocks, the same on every network.** 100 blocks at 120 s, about 3.3 hours;
/// Story 1.25 (D-805 §3): 200 blocks at 60 s, the same 3.3 hours (the window rule is H-2, `docs/design.md` §3.4). A payment's anchor must have been the note tree's root within the
/// last this-many blocks. Story 6.4's proof/output retention must be at least this many blocks, or a wallet could hold a proof whose anchor the window has
/// already evicted. ⛔ Changing this after genesis is a hard fork (it changes which proofs a node accepts).
/// Story 21.35 (D-835) moved the definition here from the node's `chain_storage/roots.rs`, value unchanged: the node re-exports it there and the wallet
/// reads it here, so no node can tell a wallet a window of its choosing. It is a genesis input (`constant.ROOT_WINDOW_LEN`).
pub const ROOT_WINDOW_LEN: u64 = 200;

/// 64 lowercase hex digits to 32 bytes, at compile time (a bad digit or a wrong length fails the build).
const fn hex32(s: &[u8; 64]) -> [u8; 32] {
    const fn nib(c: u8) -> u8 {
        match c {
            b'0'..=b'9' => c - b'0',
            b'a'..=b'f' => c - b'a' + 10,
            _ => panic!("not a lowercase hex digit"),
        }
    }
    let mut out = [0u8; 32];
    let mut i = 0;
    while i < 32 {
        out[i] = (nib(s[2 * i]) << 4) | nib(s[2 * i + 1]);
        i += 1;
    }
    out
}
