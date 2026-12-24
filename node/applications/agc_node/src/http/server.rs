// Copyright 2025 The Tari Project
// SPDX-License-Identifier: BSD-3-Clause

use std::net::{IpAddr, SocketAddr};

use axum::{Extension, Router, routing::get};
use log::{error, info};
use tari_core::chain_storage::chain_model_driver::ChainModelHandle;
use tari_shutdown::ShutdownSignal;
use thiserror::Error;
use tokio::{io, net::TcpListener};
use tower_http::limit::RequestBodyLimitLayer;

use crate::{
    HttpCacheConfig,
    bounded_listener::{BoundedListener, HTTP_PATIENCE},
    http::handler,
};

const LOG_TARGET: &str = "c::bn::rpc::http::server";

#[derive(Debug, Error)]
pub enum Error {
    #[error("I/O error: {0}")]
    IO(#[from] io::Error),
}

/// The route table, split out so a test can drive the real router (Story 2.6w).
fn router(chain_model: ChainModelHandle) -> Router {
    Router::new()
        // Story 2.6h: the AGC chain's own tip and hashes, read through the chain-model driver.
        .route("/get_agc_tip", get(handler::get_agc_tip::handle_tip))
        .route("/get_agc_hash_at", get(handler::get_agc_tip::handle_hash_at))
        // Story 8.7c: the Foundation's public state (read-only; the digest is not a consensus value).
        .route("/get_agc_foundation", get(handler::get_agc_tip::handle_foundation_read))
        // Story 9.3: the award table's counts and digest (read-only; no payee, no release-to-output link).
        .route("/get_agc_awards", get(handler::get_agc_tip::handle_awards_read))
        // Story 16.20: the five alerts (read-only; the last sampled evaluation; the same semaphore as /get_agc_tip).
        .route("/get_agc_alerts", get(handler::get_agc_alerts::handle_alerts))
        // These routes take no body; the limit is far above any request line and keeps the old guard.
        .layer(RequestBodyLimitLayer::new(25 * 4 * 1024 * 1024 / 10))
        .layer(Extension(chain_model))
}

/// The AGC read server. Story 2.6w: three GET routes, each reading the chain model through its driver handle; no legacy
/// database, no `DefaultBodyLimit::disable()`, no unbounded route (I-10).
pub struct Server {
    port: u16,
    chain_model: ChainModelHandle,
    listen_ip: IpAddr,
    shutdown_signal: ShutdownSignal,
    // Kept so the node configuration (`http_cache`) still parses; no remaining route sets cache headers.
    #[allow(dead_code)]
    cache_cfg: HttpCacheConfig,
}

impl Server {
    pub fn new(
        port: u16,
        listen_ip: IpAddr,
        chain_model: ChainModelHandle,
        shutdown_signal: ShutdownSignal,
        cache_cfg: HttpCacheConfig,
    ) -> Self {
        Self {
            port,
            listen_ip,
            chain_model,
            shutdown_signal,
            cache_cfg,
        }
    }

    pub async fn start(&self) -> Result<(), Error> {
        let shutdown_signal = self.shutdown_signal.clone();
        let port = self.port;
        let router = router(self.chain_model.clone());
        let listen_ip = self.listen_ip;
        let address = SocketAddr::new(listen_ip, port);

        let listener = BoundedListener::new(TcpListener::bind(address).await?, "HTTP", Some(HTTP_PATIENCE));

        // spawn server
        tokio::spawn(async move {
            info!(target: LOG_TARGET, "Wallet query HTTP server listening at {listen_ip}:{port}");
            if let Err(error) = axum::serve(listener, router)
                .with_graceful_shutdown(shutdown_signal)
                .await
            {
                error!(target: LOG_TARGET, "Wallet query HTTP server error: {error}");
            }
        });

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::{sync::Arc, time::Duration};

    use tari_core::chain_storage::chain_model_driver::ChainModelDriver;
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::{TcpListener, TcpStream},
        time::timeout,
    };

    use super::*;
    use crate::http::handler::get_agc_tip::tests::host;

    /// The real router on a loopback port, serving `chain_model`. The caller aborts the returned task.
    async fn serve(chain_model: ChainModelHandle) -> (SocketAddr, tokio::task::JoinHandle<io::Result<()>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        (
            addr,
            tokio::spawn(async move { axum::serve(listener, router(chain_model)).await }),
        )
    }

    /// One HTTP/1.0 request to a running server; returns the status code and the body. Bounded, so a misbehaving server
    /// fails the test by name instead of hanging it.
    async fn send(addr: SocketAddr, method: &str, path: &str) -> (u16, String) {
        let mut stream = TcpStream::connect(addr).await.unwrap();
        stream
            .write_all(format!("{method} {path} HTTP/1.0\r\nContent-Length: 0\r\n\r\n").as_bytes())
            .await
            .unwrap();
        let mut reply = String::new();
        timeout(Duration::from_secs(30), stream.read_to_string(&mut reply))
            .await
            .unwrap_or_else(|_| panic!("{method} {path}: no reply within 30 s"))
            .unwrap();
        let code = reply
            .split_whitespace()
            .nth(1)
            .unwrap_or_else(|| panic!("{method} {path}: empty reply"))
            .parse()
            .unwrap_or_else(|_| panic!("{method} {path}: no status code in {reply:?}"));
        let body = reply
            .split_once("\r\n\r\n")
            .map(|(_, b)| b.to_string())
            .unwrap_or_default();
        (code, body)
    }

    /// One request against a fresh server on `chain_model`.
    async fn request(chain_model: ChainModelHandle, method: &str, path: &str) -> (u16, String) {
        let (addr, server) = serve(chain_model).await;
        let reply = send(addr, method, path).await;
        server.abort();
        reply
    }

    async fn status_of(chain_model: ChainModelHandle, path: &str) -> u16 {
        request(chain_model, "GET", path).await.0
    }

    /// Story 12.6: a handler that panics kills its own connection task, and the same server answers the next request.
    #[tokio::test]
    async fn a_panicking_handler_does_not_stop_the_server() {
        let app = router(ChainModelHandle::default())
            .route("/boom", axum::routing::get(|| async {
            if true {
                panic!("story 12.6 handler panic");
            }
            "unreachable"
        }));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await });
        // The connection is dropped without a reply; `send` would panic on the empty reply, so connect by hand.
        let mut stream = TcpStream::connect(addr).await.unwrap();
        stream.write_all(b"GET /boom HTTP/1.0\r\n\r\n").await.unwrap();
        let mut reply = String::new();
        let _ = timeout(Duration::from_secs(30), stream.read_to_string(&mut reply))
            .await
            .expect("the server dropped the connection of the panicked handler");
        assert!(!reply.contains("200 OK"));
        let (code, body) = send(addr, "GET", "/get_agc_tip").await;
        assert_eq!(code, 200, "{body}");
        assert!(!server.is_finished(), "the accept loop is still running");
        server.abort();
    }

    #[tokio::test]
    async fn the_three_agc_routes_answer_through_the_extension_layer() {
        // An empty handle is a node that runs no AGC model: the extractor must still resolve, and each route gives its
        // legacy-node answer (get_agc_tip.rs: `{"agc": false}`, then 404 and 404).
        let (code, body) = request(ChainModelHandle::default(), "GET", "/get_agc_tip").await;
        assert_eq!(code, 200, "{body}");
        let tip: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(
            (tip["agc"].as_bool(), tip["has_tip"].as_bool()),
            (Some(false), Some(false))
        );
        assert_eq!(
            status_of(ChainModelHandle::default(), "/get_agc_hash_at?height=0").await,
            404
        );
        assert_eq!(status_of(ChainModelHandle::default(), "/get_agc_foundation").await, 404);
        assert_eq!(status_of(ChainModelHandle::default(), "/get_agc_awards").await, 404);
    }

    /// The router serves the SAME handle the node fills, even when it is filled after the server is running (bootstrap.rs
    /// hands the server a clone of the handle; clones share one slot).
    #[tokio::test]
    async fn a_filled_handle_is_served_through_the_router() {
        let dir = tempfile::tempdir().unwrap();
        let handle = ChainModelHandle::default();
        let (addr, server) = serve(handle.clone()).await;

        let (code, body) = send(addr, "GET", "/get_agc_tip").await;
        assert_eq!(code, 200, "{body}");
        let before: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(before["agc"].as_bool(), Some(false), "the slot is still empty");

        handle.set(Arc::new(host(dir.path(), true)) as Arc<dyn ChainModelDriver>);

        let (code, body) = send(addr, "GET", "/get_agc_tip").await;
        assert_eq!(code, 200, "{body}");
        let tip: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(
            (tip["agc"].as_bool(), tip["has_tip"].as_bool(), tip["height"].as_u64()),
            (Some(true), Some(true), Some(0))
        );
        let (code, body) = send(addr, "GET", "/get_agc_hash_at?height=0").await;
        assert_eq!(code, 200, "{body}");
        let at0: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(at0["hash"], tip["hash"], "the genesis hash is the tip's hash");
        assert_eq!(
            send(addr, "GET", "/get_agc_hash_at?height=1").await.0,
            404,
            "above the tip"
        );
        assert_eq!(send(addr, "GET", "/get_agc_foundation").await.0, 200);
        let (code, body) = send(addr, "GET", "/get_agc_awards").await;
        assert_eq!(code, 200, "{body}");
        let awards: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(awards["has_tip"].as_bool(), Some(true));
        server.abort();
    }

    /// Every route Story 2.6w deleted is gone, with the method it was mounted on (`/json_rpc` was a POST), and so is the
    /// swagger UI. The 404 must be the router's own fallback (an empty body), not a handler's JSON `ErrorResponse`, so a
    /// legacy route that came back and answered 404 on an empty slot would still fail this test.
    #[tokio::test]
    async fn the_removed_legacy_routes_are_gone() {
        let removed = [
            ("GET", "/get_tip_info"),
            ("GET", "/get_header_by_height"),
            ("GET", "/get_height_at_time"),
            ("GET", "/get_utxos_mined_info"),
            ("GET", "/fetch_utxo"),
            ("GET", "/get_utxos_deleted_info"),
            ("GET", "/transactions"),
            ("GET", "/sync_utxos_by_block"),
            ("GET", "/get_utxos_by_block"),
            ("POST", "/json_rpc"),
            ("GET", "/generate_kernel_merkle_proof"),
            ("GET", "/get_mempool_fee_per_gram_stats"),
            ("GET", "/openapi.json"),
            ("GET", "/swagger-ui"),
        ];
        let (addr, server) = serve(ChainModelHandle::default()).await;
        for (method, path) in removed {
            assert_eq!(send(addr, method, path).await, (404, String::new()), "{method} {path}");
        }
        server.abort();
    }

    /// Story 16.14: every route the surface table lists answers on the real router (never 404, never 405) and refuses a body-carrying verb; a
    /// path that is not listed is 404. With `story_16_14_every_reachable_method_is_listed` this closes the route list from both sides.
    #[tokio::test]
    async fn story_16_14_every_listed_route_answers_a_get_and_an_unlisted_path_is_404() {
        let (addr, server) = serve(ChainModelHandle::default()).await;
        let listed = crate::surface::listed_http_routes();
        assert_eq!(listed.len(), 5, "the table lists the five GET routes");
        for path in listed {
            // A 404 from a HANDLER is an answer ("no Foundation here"); the route itself exists iff a body-carrying verb is 405, not 404.
            let (get, _) = send(addr, "GET", path).await;
            assert_ne!(get, 405, "GET {path} is refused as a method");
            for verb in ["POST", "PUT", "DELETE", "PATCH"] {
                assert_eq!(send(addr, verb, path).await.0, 405, "{verb} {path} must be refused");
            }
        }
        assert_eq!(send(addr, "GET", "/story_16_14_probe_not_a_route").await, (404, String::new()));
        server.abort();
    }
}
