//  Copyright 2021, The Tari Project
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
//
//  Modified 2026 for AggoraCoin (AGC), forked from Tari v6.0.0 (Story 2.1, D-20). AGC keeps
//  three networks only -- mainnet, testnet, localnet -- each identified by the first byte of
//  sha256("AggoraCoin <network>"), so an AGC node can never mistake a Tari peer for one of its
//  own (docs/design.md §2.4, spec-2-1-fork-tari-agc-node.md).

use std::{
    convert::TryFrom,
    fmt,
    fmt::{Display, Formatter},
    str::FromStr,
    sync::OnceLock,
};

use serde::{Deserialize, Serialize};

use crate::ConfigurationError;

static CURRENT_NETWORK: OnceLock<Network> = OnceLock::new();

/// Represents the available AGC p2p networks. Only nodes with matching byte values will be able to connect, so
/// these should never be changed once released.
///
/// The wire byte for each network is the first byte of `sha256("AggoraCoin <name>")`, chosen so it can never
/// collide with a Tari wire byte by construction (a Tari peer's handshake byte was assigned by Tari, not derived
/// from this hash; `network_wire_byte_never_matches_a_tari_network` in this module's tests checks it explicitly
/// against every wire byte Tari v6.0.0 used).
#[repr(u8)]
#[derive(Clone, Debug, PartialEq, Eq, Copy, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum Network {
    /// sha256("AggoraCoin mainnet")[0]
    MainNet = 0xA5,
    /// sha256("AggoraCoin testnet")[0]
    TestNet = 0x14,
    /// sha256("AggoraCoin localnet")[0]
    LocalNet = 0x29,
}

impl Network {
    /// The reserved wire byte for liveness ('LIVENESS_WIRE_MODE'), inherited from Tari's comms layer, which AGC's
    /// three wire bytes are checked to avoid (see `RESERVED_WIRE_BYTE` below is 0xa7; none of 0xA5/0x14/0x29 equal
    /// it, checked by `test_as_wire_byte`).
    pub const RESERVED_WIRE_BYTE: u8 = 0xa7;

    /// Alias for `get_current_or_user_setting_or_default`
    pub fn get_current() -> Self {
        Self::get_current_or_user_setting_or_default()
    }

    pub fn get_current_or_user_setting_or_default() -> Self {
        match CURRENT_NETWORK.get() {
            Some(&network) => network,
            None => {
                // Check to see if the network has been set by the environment, otherwise use the default
                match std::env::var("AGC_NETWORK") {
                    Ok(network) => Network::from_str(network.as_str()).unwrap_or(Network::default()),
                    Err(_) => Network::default(),
                }
            },
        }
    }

    pub fn set_current(network: Network) -> Result<(), Network> {
        CURRENT_NETWORK.set(network)
    }

    pub fn is_set() -> bool {
        CURRENT_NETWORK.get().is_some()
    }

    pub fn as_byte(self) -> u8 {
        self as u8
    }

    pub const fn as_key_str(self) -> &'static str {
        #[allow(clippy::enum_glob_use)]
        use Network::*;
        match self {
            MainNet => "mainnet",
            TestNet => "testnet",
            LocalNet => "localnet",
        }
    }

    /// The network wire byte. Unlike Tari (which binned these into ranges so new networks could be added without
    /// re-assigning old ones), AGC has exactly the three networks it will ever have (D-20): the wire byte and the
    /// enum discriminant are the same value, fixed forever by the hash that derived it.
    pub fn as_wire_byte(self) -> u8 {
        let wire_byte = self.as_byte();
        debug_assert!(wire_byte != Network::RESERVED_WIRE_BYTE);
        wire_byte
    }
}

/// The default network for all applications
impl Default for Network {
    #[cfg(tari_target_network_mainnet)]
    fn default() -> Self {
        match std::env::var("AGC_NETWORK") {
            Ok(network) => Network::from_str(network.as_str()).unwrap_or(Network::MainNet),
            Err(_) => Network::MainNet,
        }
    }

    #[cfg(not(tari_target_network_mainnet))]
    fn default() -> Self {
        Network::LocalNet
    }
}

impl Network {
    /// Story 12.23 (V-11, L-26): the network a start-up with NO explicit network gets. The three ways to say one are `--network`,
    /// a `network` key in the config file (or `TARI_NETWORK`), and `AGC_NETWORK`; this is called only when none of the first two
    /// was given. A RELEASE build (`release == true`, i.e. `debug_assertions` off) refuses unless `AGC_NETWORK` names a valid network;
    /// a development build keeps [`Network::default`].
    pub fn resolve_unset(release: bool, agc_network_env: Option<&str>) -> Result<Network, String> {
        // An empty or whitespace-only value is "unset"; otherwise the value is trimmed.
        let agc_network_env = agc_network_env.map(str::trim).filter(|v| !v.is_empty());
        if let Some(value) = agc_network_env {
            return Network::from_str(value).map_err(|e| format!("AGC_NETWORK is set to '{value}', which is not a network: {e}"));
        }
        if release {
            return Err("this is a release build and no network was named, so it refuses to start rather than land on a test \
                        network. Name one of: (1) `--network mainnet|testnet|localnet`, (2) a `network = \"...\"` key in the config \
                        file (or TARI_NETWORK), (3) the AGC_NETWORK environment variable."
                .to_string());
        }
        Ok(Network::default())
    }

    /// [`Network::resolve_unset`] for this build and this process's environment.
    pub fn resolve_unset_here() -> Result<Network, String> {
        let env = std::env::var("AGC_NETWORK").ok();
        Network::resolve_unset(!cfg!(debug_assertions), env.as_deref())
    }
}

impl FromStr for Network {
    type Err = ConfigurationError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        #[allow(clippy::enum_glob_use)]
        use Network::*;
        match value.to_lowercase().as_str() {
            "mainnet" => Ok(MainNet),
            "testnet" => Ok(TestNet),
            "localnet" => Ok(LocalNet),
            invalid => Err(ConfigurationError::new(
                "network",
                Some(value.to_string()),
                format!("Invalid network option: {invalid}"),
            )),
        }
    }
}
impl TryFrom<String> for Network {
    type Error = ConfigurationError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::from_str(value.as_str())
    }
}

impl From<Network> for String {
    fn from(n: Network) -> Self {
        n.to_string()
    }
}

impl TryFrom<u8> for Network {
    type Error = ConfigurationError;

    fn try_from(v: u8) -> Result<Self, ConfigurationError> {
        match v {
            x if x == Network::MainNet as u8 => Ok(Network::MainNet),
            x if x == Network::TestNet as u8 => Ok(Network::TestNet),
            x if x == Network::LocalNet as u8 => Ok(Network::LocalNet),
            _ => Err(ConfigurationError::new(
                "network",
                Some(v.to_string()),
                format!("Invalid network option: {v}"),
            )),
        }
    }
}

impl From<Network> for u8 {
    fn from(n: Network) -> Self {
        n.as_byte()
    }
}

impl Display for Network {
    fn fmt(&self, f: &mut Formatter) -> fmt::Result {
        f.write_str(self.as_key_str())
    }
}

#[cfg(test)]
mod test {
    use super::*;

    // Every wire byte Tari v6.0.0 used (common/src/configuration/network.rs at 97aa59e), including the values
    // `as_wire_byte()` produced, not just the enum discriminants. An AGC node must never share one of these, or a
    // Tari peer's handshake could be mistaken for an AGC peer's (I/O & Edge-Case Matrix: "Tari peer ... rejected").
    const TARI_V6_WIRE_BYTES: [u8; 9] = [
        0x00, // Tari MainNet
        0x01, // Tari StageNet
        0x02, // Tari NextNet discriminant (addresses carry `as_byte()`)
        0x52, // Tari NextNet (as_wire_byte() = 82)
        0x10, // Tari LocalNet
        0x24, // Tari Igor
        0x26, // Tari Esmeralda discriminant (addresses carry `as_byte()`)
        0xCA, // Tari Esmeralda (as_wire_byte() = 202)
        Network::RESERVED_WIRE_BYTE, // Tari's LIVENESS_WIRE_MODE, 0xa7
    ];

    #[test]
    fn network_bytes() {
        assert_eq!(Network::MainNet.as_byte(), 0xA5_u8);
        assert_eq!(Network::TestNet.as_byte(), 0x14_u8);
        assert_eq!(Network::LocalNet.as_byte(), 0x29_u8);
    }

    #[test]
    fn network_wire_byte_is_sha256_of_its_name() {
        use sha2::{Digest, Sha256};
        for (network, wire_byte) in [
            (Network::MainNet, 0xA5_u8),
            (Network::TestNet, 0x14_u8),
            (Network::LocalNet, 0x29_u8),
        ] {
            let mut hasher = Sha256::new();
            hasher.update(format!("AggoraCoin {}", network.as_key_str()).as_bytes());
            let digest = hasher.finalize();
            assert_eq!(digest[0], wire_byte, "network={network}");
            assert_eq!(network.as_wire_byte(), wire_byte);
        }
    }

    #[test]
    fn network_wire_byte_never_matches_a_tari_network() {
        for network in [Network::MainNet, Network::TestNet, Network::LocalNet] {
            let wire_byte = network.as_wire_byte();
            assert!(
                !TARI_V6_WIRE_BYTES.contains(&wire_byte),
                "AGC network {network} has wire byte 0x{wire_byte:02x}, which collides with a Tari v6.0.0 wire byte"
            );
        }
        // And the three AGC networks are pairwise distinct.
        assert_ne!(Network::MainNet.as_wire_byte(), Network::TestNet.as_wire_byte());
        assert_ne!(Network::MainNet.as_wire_byte(), Network::LocalNet.as_wire_byte());
        assert_ne!(Network::TestNet.as_wire_byte(), Network::LocalNet.as_wire_byte());
    }

    #[test]
    fn network_default() {
        let network = Network::default();
        #[cfg(tari_target_network_mainnet)]
        assert_eq!(network, Network::MainNet);
        #[cfg(not(tari_target_network_mainnet))]
        assert_eq!(network, Network::LocalNet);
    }

    #[test]
    fn network_is_explicit_in_a_release() {
        let err = Network::resolve_unset(true, None).unwrap_err();
        assert!(err.contains("--network") && err.contains("config") && err.contains("AGC_NETWORK"), "{err}");
        assert_eq!(Network::resolve_unset(true, Some("testnet")).unwrap(), Network::TestNet);
        assert!(Network::resolve_unset(true, Some("bogus")).is_err());
        assert_eq!(Network::resolve_unset(true, Some("  testnet\n")).unwrap(), Network::TestNet);
        assert!(Network::resolve_unset(true, Some("")).is_err());
        assert!(Network::resolve_unset(true, Some("   ")).is_err());
        assert_eq!(Network::resolve_unset(false, Some(" ")).unwrap(), Network::default());
        assert_eq!(Network::resolve_unset(false, None).unwrap(), Network::default());
        assert_eq!(Network::resolve_unset(false, Some("mainnet")).unwrap(), Network::MainNet);
    }

    #[test]
    fn network_from_str() {
        assert_eq!(Network::from_str("mainnet").unwrap(), Network::MainNet);
        assert_eq!(Network::from_str("testnet").unwrap(), Network::TestNet);
        assert_eq!(Network::from_str("localnet").unwrap(), Network::LocalNet);
        // catch error case, including retired Tari network names
        assert!(Network::from_str("invalid network").is_err());
        assert!(Network::from_str("esmeralda").is_err());
        assert!(Network::from_str("nextnet").is_err());
        assert!(Network::from_str("stagenet").is_err());
        assert!(Network::from_str("igor").is_err());
    }

    #[test]
    fn network_from_byte() {
        assert_eq!(Network::try_from(0xA5).unwrap(), Network::MainNet);
        assert_eq!(Network::try_from(0x14).unwrap(), Network::TestNet);
        assert_eq!(Network::try_from(0x29).unwrap(), Network::LocalNet);
        // Tari's old bytes are no longer valid AGC networks
        assert!(Network::try_from(0x00).is_err());
        assert!(Network::try_from(0x26).is_err());
    }

    #[test]
    fn test_as_wire_byte() {
        for network in [Network::MainNet, Network::TestNet, Network::LocalNet] {
            assert_ne!(Network::as_wire_byte(network), Network::RESERVED_WIRE_BYTE);
        }
    }
}
