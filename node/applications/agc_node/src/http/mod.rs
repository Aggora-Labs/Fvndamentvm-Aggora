// Copyright 2025 The Tari Project
// SPDX-License-Identifier: BSD-3-Clause

use std::net::IpAddr;

use tari_core::chain_storage::chain_model_driver::ChainModelHandle;
use tari_shutdown::ShutdownSignal;

pub mod handler;

mod cache_config;
pub mod server;
pub use cache_config::HttpCacheConfig;

/// The AGC HTTP read server: it holds the chain-model driver handle and nothing from the legacy database (Story 2.6w).
pub fn create_base_node_wallet_http_server(
    port: u16,
    listen_ip: IpAddr,
    chain_model: ChainModelHandle,
    shutdown_signal: ShutdownSignal,
    cache_cfg: HttpCacheConfig,
) -> server::Server {
    server::Server::new(port, listen_ip, chain_model, shutdown_signal, cache_cfg)
}
