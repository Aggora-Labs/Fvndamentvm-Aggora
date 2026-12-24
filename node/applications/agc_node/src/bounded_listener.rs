// Copyright 2026. The AggoraCoin Project
//
// The listener of the node's own services: the HTTP read server, gRPC and the merge-mining port.
//
// A connection costs the process one open file, whether or not it ever asks for anything, and most systems allow a process 1,024. The peer network,
// the block store and these services share that number. Without a bound, whoever can reach one of these ports (loopback, unless the operator names
// another address) can hold connections until the node can neither accept a peer nor open its own files. So each service holds at most
// [`MAX_SERVICE_CONNECTIONS`]; one more is closed at once, never queued.
//
// A serving policy, never consensus.

use std::{
    io,
    net::SocketAddr,
    pin::Pin,
    sync::Arc,
    task::{Context, Poll, ready},
    time::Duration,
};

use futures::Stream;
use log::{error, warn};
use tokio::{
    io::{AsyncRead, AsyncWrite, ReadBuf},
    net::{TcpListener, TcpStream},
    sync::{OwnedSemaphorePermit, Semaphore},
    time::{Instant, Sleep, sleep},
};
use tonic::transport::server::{Connected, TcpConnectInfo};

const LOG_TARGET: &str = "agc::bounded_listener";

/// Connections one service holds at once. The three services together, the peer network's own bounds and the node's files stay under 1,024: see the
/// test `the_node_s_bounds_fit_in_the_usual_limit_on_open_files`.
pub const MAX_SERVICE_CONNECTIONS: usize = 64;
/// How long the HTTP services wait for a client, so that idle ones do not keep the others out.
pub const HTTP_PATIENCE: Patience = Patience { next_request: Duration::from_secs(10), in_request: Duration::from_secs(180) };
/// At most one line in this time says that connections were refused.
const REFUSED_LOG_EVERY: Duration = Duration::from_secs(60);
/// After an accept that failed because the process is out of files or memory.
const ACCEPT_RETRY: Duration = Duration::from_secs(1);

/// How long a connection may say nothing before it is closed.
#[derive(Debug, Clone, Copy)]
pub struct Patience {
    /// Before a request, and after an answer: it is the client's turn.
    pub next_request: Duration,
    /// Once a request has begun. The node may be at work on it, so this is longer than any request may take.
    pub in_request: Duration,
}

pub struct BoundedListener {
    inner: TcpListener,
    service: &'static str,
    slots: Arc<Semaphore>,
    patience: Option<Patience>,
    refused: u64,
    last_said: Option<Instant>,
}

impl BoundedListener {
    /// `service` names the listener in the log. With `patience`, a connection that says nothing for too long is closed.
    pub fn new(inner: TcpListener, service: &'static str, patience: Option<Patience>) -> Self {
        Self::with_slots(inner, service, patience, MAX_SERVICE_CONNECTIONS)
    }

    fn with_slots(inner: TcpListener, service: &'static str, patience: Option<Patience>, slots: usize) -> Self {
        Self { inner, service, slots: Arc::new(Semaphore::new(slots)), patience, refused: 0, last_said: None }
    }

    /// The next connection there is room for. One there is no room for is closed.
    async fn next(&mut self) -> (BoundedStream, SocketAddr) {
        loop {
            let (stream, addr) = match self.inner.accept().await {
                Ok(accepted) => accepted,
                // The client went away before it was accepted
                Err(e) if matches!(e.kind(), io::ErrorKind::ConnectionRefused | io::ErrorKind::ConnectionAborted | io::ErrorKind::ConnectionReset) => {
                    continue;
                },
                Err(e) => {
                    error!(target: LOG_TARGET, "{}: cannot accept a connection: {e}", self.service);
                    sleep(ACCEPT_RETRY).await;
                    continue;
                },
            };
            let Ok(slot) = self.slots.clone().try_acquire_owned() else {
                drop(stream);
                self.say_refused();
                continue;
            };
            if let Err(e) = stream.set_nodelay(true) {
                warn!(target: LOG_TARGET, "{}: cannot set TCP_NODELAY: {e}", self.service);
            }
            let silence = self.patience.map(|patience| (patience, Box::pin(sleep(patience.next_request))));
            return (BoundedStream { stream, silence, _slot: slot }, addr);
        }
    }

    fn say_refused(&mut self) {
        self.refused += 1;
        if self.last_said.is_none_or(|t| t.elapsed() >= REFUSED_LOG_EVERY) {
            warn!(
                target: LOG_TARGET,
                "{}: every connection slot is in use, {} connection(s) refused since the last such line", self.service, self.refused
            );
            self.last_said = Some(Instant::now());
            self.refused = 0;
        }
    }

    /// The connections as the stream that tonic serves.
    pub fn into_stream(self) -> impl Stream<Item = io::Result<BoundedStream>> {
        futures::stream::unfold(self, |mut listener| async move {
            let (stream, _) = listener.next().await;
            Some((Ok(stream), listener))
        })
    }
}

impl axum::serve::Listener for BoundedListener {
    type Addr = SocketAddr;
    type Io = BoundedStream;

    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        self.next().await
    }

    fn local_addr(&self) -> io::Result<Self::Addr> {
        self.inner.local_addr()
    }
}

/// A connection and the slot it holds until it is dropped.
pub struct BoundedStream {
    stream: TcpStream,
    silence: Option<(Patience, Pin<Box<Sleep>>)>,
    _slot: OwnedSemaphorePermit,
}

impl BoundedStream {
    /// After an answer it is the client's turn again.
    fn answered(&mut self, written: &Poll<io::Result<usize>>) {
        if let (Some((patience, timer)), Poll::Ready(Ok(_))) = (&mut self.silence, written) {
            timer.as_mut().reset(Instant::now() + patience.next_request);
        }
    }
}

impl AsyncRead for BoundedStream {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<io::Result<()>> {
        let this = &mut *self;
        let read = Pin::new(&mut this.stream).poll_read(cx, buf);
        if let Some((patience, timer)) = &mut this.silence {
            if read.is_ready() {
                timer.as_mut().reset(Instant::now() + patience.in_request);
            } else {
                ready!(timer.as_mut().poll(cx));
                return Poll::Ready(Err(io::ErrorKind::TimedOut.into()));
            }
        }
        read
    }
}

impl AsyncWrite for BoundedStream {
    fn poll_write(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &[u8]) -> Poll<io::Result<usize>> {
        let written = Pin::new(&mut self.stream).poll_write(cx, buf);
        self.answered(&written);
        written
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_shutdown(cx)
    }

    fn poll_write_vectored(mut self: Pin<&mut Self>, cx: &mut Context<'_>, bufs: &[io::IoSlice<'_>]) -> Poll<io::Result<usize>> {
        let written = Pin::new(&mut self.stream).poll_write_vectored(cx, bufs);
        self.answered(&written);
        written
    }

    fn is_write_vectored(&self) -> bool {
        self.stream.is_write_vectored()
    }
}

impl Connected for BoundedStream {
    type ConnectInfo = TcpConnectInfo;

    fn connect_info(&self) -> Self::ConnectInfo {
        self.stream.connect_info()
    }
}

#[cfg(test)]
mod tests {
    use axum::{Router, routing::get};
    use tari_comms::connection_manager::ConnectionManagerConfig;
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        time::timeout,
    };

    use super::*;

    const WAIT: Duration = Duration::from_secs(30);

    async fn listener(slots: usize, patience: Option<Patience>) -> (BoundedListener, SocketAddr) {
        let inner = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = inner.local_addr().unwrap();
        (BoundedListener::with_slots(inner, "test", patience, slots), addr)
    }

    async fn serve(slots: usize, patience: Option<Patience>) -> SocketAddr {
        let (listener, addr) = listener(slots, patience).await;
        tokio::spawn(async move { axum::serve(listener, Router::new().route("/", get(|| async { "here" })).route("/slow", get(slow))).await });
        addr
    }

    const QUICK: Patience = Patience { next_request: Duration::from_secs(2), in_request: Duration::from_secs(20) };

    /// An answer that takes the node longer than a client may be silent between two requests.
    async fn slow() -> &'static str {
        sleep(QUICK.next_request * 2).await;
        "late"
    }

    async fn ask(stream: &mut TcpStream) -> Option<String> {
        ask_for(stream, "/").await
    }

    /// Asks on an open connection and keeps it open; the reply, or None when the server closed the connection.
    async fn ask_for(stream: &mut TcpStream, path: &str) -> Option<String> {
        stream.write_all(format!("GET {path} HTTP/1.1\r\nHost: x\r\n\r\n").as_bytes()).await.ok()?;
        let mut buf = [0u8; 1024];
        match timeout(WAIT, stream.read(&mut buf)).await.expect("no answer and not closed") {
            Ok(0) | Err(_) => None,
            Ok(n) => Some(String::from_utf8_lossy(&buf[..n]).to_string()),
        }
    }

    async fn is_closed(stream: &mut TcpStream) -> bool {
        matches!(timeout(WAIT, stream.read(&mut [0u8; 1])).await.expect("still open"), Ok(0) | Err(_))
    }

    #[tokio::test]
    async fn one_connection_too_many_is_closed_and_a_slot_comes_back() {
        let addr = serve(2, None).await;
        let mut held = [TcpStream::connect(addr).await.unwrap(), TcpStream::connect(addr).await.unwrap()];
        for s in &mut held {
            assert!(ask(s).await.unwrap().ends_with("here"));
        }
        let mut third = TcpStream::connect(addr).await.unwrap();
        assert!(is_closed(&mut third).await);
        // The two that are held are not disturbed
        for s in &mut held {
            assert!(ask(s).await.unwrap().ends_with("here"));
        }

        drop(held);
        timeout(WAIT, async {
            loop {
                let mut again = TcpStream::connect(addr).await.unwrap();
                if ask(&mut again).await.is_some() {
                    break;
                }
                sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("the slots did not come back");
    }

    #[tokio::test]
    async fn a_connection_that_sends_nothing_is_closed_and_one_that_asks_is_not() {
        let addr = serve(4, Some(QUICK)).await;
        let mut silent = TcpStream::connect(addr).await.unwrap();
        let mut asks = TcpStream::connect(addr).await.unwrap();
        let start = Instant::now();
        while start.elapsed() < QUICK.next_request * 2 {
            assert!(ask(&mut asks).await.is_some(), "closed after {:?}, though it asks all the time", start.elapsed());
            sleep(QUICK.next_request / 10).await;
        }
        assert!(is_closed(&mut silent).await);
    }

    #[tokio::test]
    async fn a_client_that_waits_for_a_slow_answer_gets_it() {
        let addr = serve(4, Some(QUICK)).await;
        let mut waits = TcpStream::connect(addr).await.unwrap();
        assert!(ask_for(&mut waits, "/slow").await.expect("closed while the node was at work").ends_with("late"));
        // and then it is the client's turn again
        let start = Instant::now();
        assert!(is_closed(&mut waits).await);
        assert!(start.elapsed() < QUICK.in_request / 2, "{:?}", start.elapsed());
    }

    #[test]
    fn the_node_s_slowest_request_fits() {
        assert!(HTTP_PATIENCE.in_request > Duration::from_secs(crate::merge_mining_rpc::SUBMIT_TIMEOUT_SECS + 30));
    }

    #[tokio::test]
    async fn the_stream_for_grpc_holds_a_slot_for_each_connection() {
        use futures::StreamExt;
        let (listener, addr) = listener(1, None).await;
        let slots = listener.slots.clone();
        let mut incoming = Box::pin(listener.into_stream());
        let client = TcpStream::connect(addr).await.unwrap();
        let served = incoming.next().await.unwrap().unwrap();
        assert_eq!(served.connect_info().remote_addr(), Some(client.local_addr().unwrap()));
        assert_eq!(slots.available_permits(), 0);
        drop(served);
        assert_eq!(slots.available_permits(), 1);
    }

    /// What the node may hold at its default settings, against the 1,024 open files most systems allow a process.
    #[test]
    fn the_node_s_bounds_fit_in_the_usual_limit_on_open_files() {
        /// Measured: a node with nine peers has 87 to 89 files open, its peers included
        const THE_NODES_OWN: usize = 90;
        /// The HTTP server, gRPC and the merge-mining port
        const SERVICES: usize = 3;
        let peers = ConnectionManagerConfig::default();
        let most = THE_NODES_OWN +
            peers.max_inbound_connections +
            peers.max_simultaneous_inbound_connects +
            SERVICES * MAX_SERVICE_CONNECTIONS;
        assert!(most < 1_024, "{most}");
    }

    /// Each of the three services takes its connections from here.
    #[test]
    fn every_service_uses_it() {
        for (file, text) in [
            ("http/server.rs", include_str!("http/server.rs")),
            ("merge_mining_rpc.rs", include_str!("merge_mining_rpc.rs")),
            ("lib.rs", include_str!("lib.rs")),
        ] {
            assert!(text.contains("BoundedListener::new("), "{file}");
        }
        assert!(!include_str!("lib.rs").contains(".serve_with_shutdown("), "gRPC binds its own listener again");
    }
}
