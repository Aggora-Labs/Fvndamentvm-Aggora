// Copyright 2019, The Tari Project
//
// Redistribution and use in source and binary forms, with or without modification, are permitted provided that the
// following conditions are met:
//
// 1. Redistributions of source code must retain the above copyright notice, this list of conditions and the following
// disclaimer.
//
// 2. Redistributions in binary form must reproduce the above copyright notice, this list of conditions and the
// following disclaimer in the documentation and/or other materials provided with the distribution.
//
// 3. Neither the name of the copyright holder nor the names of its contributors may be used to endorse or promote
// products derived from this software without specific prior written permission.
//
// THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES,
// INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
// DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
// SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR
// SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY,
// WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE
// USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.

use std::{
    fmt::{Debug, Formatter},
    io,
    net::SocketAddr,
    sync::Arc,
};

use log::debug;
use tokio::net::TcpStream;

use crate::{
    multiaddr::Multiaddr,
    net_address::DialAddressPolicy,
    socks::{self, Socks5Client},
    transports::{Transport, dns::SystemDnsResolver, predicate::Predicate, tcp::TcpTransport},
    types::TransportProtocol,
    utils::network::supports_ipv6,
};

const LOG_TARGET: &str = "comms::transports::socks";

/// SOCKS proxy client config
#[derive(Clone)]
pub struct SocksConfig {
    pub proxy_address: Multiaddr,
    pub authentication: socks::Authentication,
    pub proxy_bypass_predicate: Arc<dyn Predicate<Multiaddr> + Send + Sync>,
}

impl Debug for SocksConfig {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SocksConfig")
            .field("proxy_address", &self.proxy_address)
            .field("authentication", &self.authentication)
            .field("proxy_bypass_predicate", &"...")
            .finish()
    }
}

/// Transport over the SOCKS5 protocol
#[derive(Clone)]
pub struct SocksTransport {
    socks_config: SocksConfig,
    tcp_transport: TcpTransport,
    supported_protocols: Vec<TransportProtocol>,
}

impl SocksTransport {
    pub fn new(socks_config: SocksConfig) -> Self {
        let mut supported_protocols = vec![TransportProtocol::Ipv4, TransportProtocol::Onion];
        // check if this machine has ipv6 address. If not it's means that we can't use ipv6
        if supports_ipv6() {
            supported_protocols.push(TransportProtocol::Ipv6);
        }
        Self {
            socks_config,
            tcp_transport: Self::create_socks_tcp_transport(),
            supported_protocols,
        }
    }

    pub fn create_socks_tcp_transport() -> TcpTransport {
        let mut tcp_transport = TcpTransport::new();
        tcp_transport.set_dns_resolver(SystemDnsResolver);
        tcp_transport
    }

    async fn socks_connect(
        tcp: TcpTransport,
        socks_config: &SocksConfig,
        dest_addr: &Multiaddr,
    ) -> io::Result<TcpStream> {
        // Create a new connection to the SOCKS proxy
        let socks_conn = tcp.dial(&socks_config.proxy_address).await?;
        let mut client = Socks5Client::new(socks_conn);

        client
            .with_authentication(socks_config.authentication.clone())
            .map_err(io::Error::other)?;

        client
            .connect(dest_addr)
            .await
            .map(|(socket, _)| socket)
            .map_err(io::Error::other)
    }
}

#[crate::async_trait]
impl Transport for SocksTransport {
    type Error = <TcpTransport as Transport>::Error;
    type Listener = <TcpTransport as Transport>::Listener;
    type Output = <TcpTransport as Transport>::Output;

    async fn listen(&self, addr: &Multiaddr) -> Result<(Self::Listener, Multiaddr), Self::Error> {
        self.tcp_transport.listen(addr).await
    }

    async fn dial(&self, addr: &Multiaddr) -> Result<Self::Output, Self::Error> {
        // Bypass the SOCKS proxy and connect to the address directly
        if self.socks_config.proxy_bypass_predicate.check(addr) {
            debug!(target: LOG_TARGET, "SOCKS proxy bypassed for '{addr}'. Using TCP.");
            return self.tcp_transport.dial(addr).await;
        }

        let socket = Self::socks_connect(self.tcp_transport.clone(), &self.socks_config, addr).await?;
        Ok(socket)
    }

    async fn dial_with_policy(
        &self,
        addr: &Multiaddr,
        policy: &DialAddressPolicy,
    ) -> Result<Self::Output, Self::Error> {
        if self.socks_config.proxy_bypass_predicate.check(addr) {
            debug!(target: LOG_TARGET, "SOCKS proxy bypassed for '{addr}'. Using TCP.");
            return self.tcp_transport.dial_with_policy(addr, policy).await;
        }

        // The proxy resolves DNS names, so the internal-range and exclusion checks of `policy` cannot be applied
        // here. With a generic SOCKS5 proxy (`TransportType::Socks5`) they rely on the proxy's own egress policy.
        let socket = Self::socks_connect(self.tcp_transport.clone(), &self.socks_config, addr).await?;
        Ok(socket)
    }

    async fn dial_reporting_resolved(
        &self,
        addr: &Multiaddr,
        policy: &DialAddressPolicy,
    ) -> Result<(Self::Output, Option<SocketAddr>), Self::Error> {
        if self.socks_config.proxy_bypass_predicate.check(addr) {
            debug!(target: LOG_TARGET, "SOCKS proxy bypassed for '{addr}'. Using TCP.");
            return self.tcp_transport.dial_reporting_resolved(addr, policy).await;
        }
        // The proxy resolves and connects, so what it reached is unknown here. The node does not look it up itself:
        // that would be a DNS query outside the proxy.
        let socket = self.dial_with_policy(addr, policy).await?;
        Ok((socket, None))
    }

    fn supported_protocols(&self) -> Vec<TransportProtocol> {
        self.supported_protocols.clone()
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::{socks::Authentication, transports::predicate::FalsePredicate};

    /// Records what the node asked its own resolver, and answers with the address itself
    struct RecordingResolver(Arc<std::sync::Mutex<Vec<Multiaddr>>>);

    impl crate::transports::dns::DnsResolver for RecordingResolver {
        fn resolve(
            &self,
            addr: Multiaddr,
        ) -> futures::future::BoxFuture<'static, Result<SocketAddr, crate::transports::dns::DnsResolverError>> {
            self.0.lock().unwrap().push(addr.clone());
            Box::pin(async move { SystemDnsResolver.resolve(addr).await })
        }
    }

    /// Story 20.3: a node behind a SOCKS5 proxy (Tor) hands the proxy a name and learns no address for it. Asking for
    /// the resolved address makes no lookup of the node's own.
    #[tokio::test]
    async fn story_20_3_a_proxied_name_is_not_resolved_by_the_node() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let proxy = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let proxy_port = proxy.local_addr().unwrap().port();
        let asked_of_proxy = tokio::spawn(async move {
            let (mut socket, _) = proxy.accept().await.unwrap();
            let mut greeting = [0u8; 3];
            socket.read_exact(&mut greeting).await.unwrap();
            socket.write_all(&[5, 0]).await.unwrap();
            // version, command, reserved, address type, name length
            let mut header = [0u8; 5];
            socket.read_exact(&mut header).await.unwrap();
            assert_eq!(header[3], 3, "not a domain name request");
            let mut name = vec![0u8; usize::from(header[4])];
            socket.read_exact(&mut name).await.unwrap();
            let mut port = [0u8; 2];
            socket.read_exact(&mut port).await.unwrap();
            socket.write_all(&[5, 0, 0, 1, 0, 0, 0, 0, 0, 0]).await.unwrap();
            (name, socket)
        });

        let proxy_address: Multiaddr = format!("/ip4/127.0.0.1/tcp/{proxy_port}").parse().unwrap();
        let mut transport = SocksTransport::new(SocksConfig {
            proxy_address: proxy_address.clone(),
            authentication: Default::default(),
            proxy_bypass_predicate: Arc::new(FalsePredicate::new()),
        });
        let lookups = Arc::new(std::sync::Mutex::new(Vec::new()));
        transport
            .tcp_transport
            .set_dns_resolver(RecordingResolver(lookups.clone()));
        let policy = DialAddressPolicy {
            allow_internal: false,
            excluded: vec![],
        };
        let addr = "/dns4/node.example.invalid/tcp/18189".parse().unwrap();
        let (_socket, resolved) = transport.dial_reporting_resolved(&addr, &policy).await.unwrap();

        assert_eq!(resolved, None);
        let (name, _proxy_socket) = asked_of_proxy.await.unwrap();
        assert_eq!(name, b"node.example.invalid".to_vec());
        assert_eq!(*lookups.lock().unwrap(), vec![proxy_address]);
    }

    struct FixedResolver(SocketAddr);

    impl crate::transports::dns::DnsResolver for FixedResolver {
        fn resolve(
            &self,
            _addr: Multiaddr,
        ) -> futures::future::BoxFuture<'static, Result<SocketAddr, crate::transports::dns::DnsResolverError>> {
            Box::pin(futures::future::ready(Ok(self.0)))
        }
    }

    /// Story 20.3: on the bypass branch the node connects itself, so it reports the address a name resolved to
    #[tokio::test]
    async fn story_20_3_a_bypassed_name_reports_the_address_it_resolved_to() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let target = listener.local_addr().unwrap();
        let mut transport = SocksTransport::new(SocksConfig {
            proxy_address: "/ip4/127.0.0.1/tcp/1".parse().unwrap(),
            authentication: Default::default(),
            proxy_bypass_predicate: Arc::new(|_: &Multiaddr| true),
        });
        transport.tcp_transport.set_dns_resolver(FixedResolver(target));
        let policy = DialAddressPolicy {
            allow_internal: true,
            excluded: vec![],
        };
        let addr = format!("/dns4/node.example.invalid/tcp/{}", target.port())
            .parse()
            .unwrap();
        let (_socket, resolved) = transport.dial_reporting_resolved(&addr, &policy).await.unwrap();
        assert_eq!(resolved, Some(target));
    }

    #[test]
    fn new() {
        let proxy_address = "/ip4/127.0.0.1/tcp/1234".parse::<Multiaddr>().unwrap();
        let transport = SocksTransport::new(SocksConfig {
            proxy_address: proxy_address.clone(),
            authentication: Default::default(),
            proxy_bypass_predicate: Arc::new(FalsePredicate::new()),
        });

        assert_eq!(transport.socks_config.proxy_address, proxy_address);
        assert_eq!(transport.socks_config.authentication, Authentication::None);
    }
}
