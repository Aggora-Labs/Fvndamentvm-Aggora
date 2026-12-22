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

use std::sync::Arc;

use hickory_proto::rr::{IntoName, RData};
use hickory_resolver::{
    TokioResolver,
    config::{NameServerConfig, ResolverConfig, ResolverOpts},
    net::{DnsError, NetError},
};
use log::*;
use tari_common::DnsNameServer;

use super::DnsClientError;

const LOG_TARGET: &str = "tari::p2p::dns::client";

/// The longest CNAME chain followed from the name asked for.
const MAX_CNAME_HOPS: usize = 8;

#[derive(Clone)]
pub struct DnsClient {
    resolver: TokioResolver,
    /// When set, an answer that is not cryptographically proven authentic by DNSSEC is rejected rather than
    /// returned to the caller.
    require_dnssec: bool,
}

impl DnsClient {
    /// Connect to the given name server and perform DNSSEC validation on every answer.
    ///
    /// Validation is anchored on the built-in root DNSKEY trust anchors and is applied end-to-end, so it holds even
    /// if the recursive resolver we talk to is malicious. Answers that are not proven authentic are rejected (see
    /// [`DnsClient::query_txt`]). A `Custom` name server is additionally contacted over DNS-over-TLS; a `System` name
    /// server is contacted over whatever transport the operating system configured, which does not weaken the DNSSEC
    /// guarantee.
    pub fn connect_secure(name_server: DnsNameServer) -> Result<Self, DnsClientError> {
        let resolver = match name_server {
            DnsNameServer::System => TokioResolver::builder_tokio()?
                .with_options(Self::resolver_opts(true))
                .build()?,
            DnsNameServer::Custom { addr, dns_name } => {
                Self::create_resolver(NameServerConfig::tls(addr.ip(), Arc::from(dns_name.as_str())), true)?
            },
        };

        Ok(Self {
            resolver,
            require_dnssec: true,
        })
    }

    /// Connect to the given name server without any DNSSEC validation. Answers are trusted as-is, so a compromised
    /// or on-path resolver is able to forge them.
    pub fn connect(name_server: DnsNameServer) -> Result<Self, DnsClientError> {
        let resolver = match name_server {
            DnsNameServer::System => TokioResolver::builder_tokio()?
                .with_options(Self::resolver_opts(false))
                .build()?,
            DnsNameServer::Custom { addr, dns_name: _ } => {
                Self::create_resolver(NameServerConfig::udp(addr.ip()), false)?
            },
        };

        Ok(Self {
            resolver,
            require_dnssec: false,
        })
    }

    fn create_resolver(name_server: NameServerConfig, validate: bool) -> Result<TokioResolver, DnsClientError> {
        let mut conf = ResolverConfig::default();
        conf.add_name_server(name_server);

        Ok(TokioResolver::builder_with_config(conf, Default::default())
            .with_options(Self::resolver_opts(validate))
            .build()?)
    }

    fn resolver_opts(validate: bool) -> ResolverOpts {
        let mut opts = ResolverOpts::default();
        opts.edns0 = true;
        opts.try_tcp_on_error = true;
        opts.timeout = std::time::Duration::from_secs(1);
        // This is what actually walks the DNSSEC chain of trust. Without it the resolver never sets the DO bit and
        // every record comes back `Indeterminate`, i.e. unvalidated.
        opts.validate = validate;
        opts
    }

    /// Queries the TXT records for the given name.
    ///
    /// If this client was created with [`DnsClient::connect_secure`], any TXT record that is not proven authentic by
    /// DNSSEC causes the whole query to fail. Failing closed is deliberate: these records determine the peers a node
    /// bootstraps from, so silently accepting an unvalidated answer would hand that choice to whoever is able to
    /// answer the query.
    ///
    /// Story 20.27a: every TXT record must be owned by the name asked for (or the end of a CNAME chain that starts
    /// there), otherwise the whole query fails. A DNSSEC signature proves who signed a record, not that the record
    /// answers this question, so without this a validly signed record of any other zone could be slipped in. The name
    /// is queried fully qualified, so the system's search list is never applied to it.
    pub async fn query_txt<T: IntoName>(&mut self, name: T) -> Result<Vec<String>, DnsClientError> {
        let mut name = name.into_name()?;
        name.set_fqdn(true);
        let lookup = match self.resolver.txt_lookup(name.clone()).await {
            Ok(lookup) => lookup,
            // The resolver library fails a bogus answer itself, with an error that does not say which name it was
            Err(NetError::Dns(err @ (DnsError::DnssecBogus | DnsError::Nsec { .. }))) => {
                warn!(target: LOG_TARGET, "DNSSEC validation failed for `{name}`: {err}");
                let proof = match err {
                    DnsError::Nsec { proof, .. } => proof.to_string(),
                    _ => "Bogus".to_string(),
                };
                return Err(DnsClientError::DnssecValidationFailed {
                    name: name.to_string(),
                    proof,
                });
            },
            Err(err) => return Err(err.into()),
        };

        let mut asked = vec![name.clone()];
        for _ in 0..MAX_CNAME_HOPS {
            let next = lookup.answers().iter().find_map(|record| match &record.data {
                RData::CNAME(target)
                    if asked.last() == Some(&record.name) &&
                        !asked.contains(&target.0) &&
                        (!self.require_dnssec || record.proof.is_secure()) =>
                {
                    Some(target.0.clone())
                },
                _ => None,
            });
            match next {
                Some(target) => asked.push(target),
                None => break,
            }
        }

        let mut records = Vec::new();
        for record in lookup.answers() {
            let RData::TXT(txt) = &record.data else {
                // DNSSEC signature records are returned alongside the answer when validation is enabled.
                if !record.record_type().is_dnssec() && !matches!(record.data, RData::CNAME(_)) {
                    warn!(
                        target: LOG_TARGET,
                        "Unexpected record type in TXT lookup: {:?}",
                        record.data
                    );
                }
                continue;
            };

            if !asked.contains(&record.name) {
                warn!(
                    target: LOG_TARGET,
                    "Refusing the answer for `{name}`: it carries a TXT record for `{}`", record.name
                );
                return Err(DnsClientError::UnaskedName {
                    asked: name.to_string(),
                    got: record.name.to_string(),
                });
            }

            let proof = record.proof;
            if self.require_dnssec && !proof.is_secure() {
                warn!(
                    target: LOG_TARGET,
                    "DNSSEC validation failed for TXT record `{name}`: proof is {proof}"
                );
                return Err(DnsClientError::DnssecValidationFailed {
                    name: name.to_string(),
                    proof: proof.to_string(),
                });
            }

            let text = txt
                .txt_data
                .iter()
                .map(|chunk| String::from_utf8_lossy(chunk).to_string())
                .collect::<String>();
            if !text.is_empty() {
                records.push(text);
            }
        }

        Ok(records)
    }
}

#[cfg(test)]
mod test {
    use super::*;

    /// A name server that is never contacted. `Custom` is used rather than `System` so that these tests do not depend
    /// on the host having a usable `/etc/resolv.conf` — building a `System` resolver reads it and fails without one.
    fn test_name_server() -> DnsNameServer {
        DnsNameServer::custom("127.0.0.1:53".parse().unwrap(), "localhost".to_string())
    }

    /// Story 20.27a: a throw-away signed zone served by a UDP name server on loopback. No real network or name.
    mod story_20_27a {
        use std::{
            collections::HashMap,
            net::SocketAddr,
            time::{SystemTime, UNIX_EPOCH},
        };

        use hickory_proto::{
            dnssec::{
                PublicKey,
                SigningKey,
                TBS,
                TrustAnchors,
                crypto::Ed25519SigningKey,
                rdata::{DNSKEY, DNSSECRData, RRSIG, SigInput},
            },
            op::{Message, OpCode},
            rr::{
                DNSClass,
                Name,
                Record,
                RecordType,
                SerialNumber,
                rdata::{CNAME, TXT},
            },
        };
        use tokio::net::UdpSocket;

        use super::*;
        use crate::peer_seeds::DnsSeedResolver;

        const ZONE: &str = "agctest.";
        const SEED_NAME: &str = "seeds.agctest.";
        const OTHER_NAME: &str = "other.agctest.";
        const HONEST: &str =
            "06e98e9c5eb52bd504836edec1878eccf12eb9f26a5fe5ec0e279423156e657a::/ip4/192.0.2.1/tcp/18189";
        const FORGED: &str =
            "06e98e9c5eb52bd504836edec1878eccf12eb9f26a5fe5ec0e279423156e657a::/ip4/192.0.2.66/tcp/18189";

        type Records = HashMap<(Name, RecordType), Vec<Record>>;

        fn name(s: &str) -> Name {
            Name::from_ascii(s).unwrap()
        }

        struct Zone {
            key: Ed25519SigningKey,
        }

        impl Zone {
            fn new() -> Self {
                let pkcs8 = Ed25519SigningKey::generate_pkcs8().unwrap();
                Self {
                    key: Ed25519SigningKey::from_pkcs8(&pkcs8).unwrap(),
                }
            }

            fn dnskey(&self) -> DNSKEY {
                DNSKEY::from_key(&self.key.to_public_key().unwrap())
            }

            fn trust_anchor(&self) -> Arc<TrustAnchors> {
                let public_key = self.key.to_public_key().unwrap();
                let mut anchors = TrustAnchors::empty();
                anchors.insert_with_name(&public_key as &dyn PublicKey, (&name(ZONE)).into());
                Arc::new(anchors)
            }

            /// The RRSIG over one record, valid from `from` to `to` seconds relative to now.
            fn sign(&self, record: &Record, from: i64, to: i64) -> Record {
                let now = i64::try_from(SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs()).unwrap();
                let at = |offset: i64| SerialNumber::new(u32::try_from(now + offset).unwrap());
                let input = SigInput {
                    type_covered: record.record_type(),
                    algorithm: self.key.algorithm(),
                    num_labels: record.name.num_labels(),
                    original_ttl: record.ttl,
                    sig_expiration: at(to),
                    sig_inception: at(from),
                    key_tag: self.dnskey().calculate_key_tag().unwrap(),
                    signer_name: name(ZONE),
                };
                let tbs = TBS::from_input(&record.name, DNSClass::IN, &input, std::iter::once(record)).unwrap();
                let signature = self.key.sign(&tbs).unwrap();
                Record::from_rdata(
                    record.name.clone(),
                    record.ttl,
                    RData::DNSSEC(DNSSECRData::RRSIG(RRSIG::from_sig(input, signature))),
                )
            }

            fn signed(&self, record: Record) -> Vec<Record> {
                let rrsig = self.sign(&record, -3600, 3600);
                vec![record, rrsig]
            }

            /// The zone's own DNSKEY answer, which every case serves unchanged.
            fn records(&self) -> Records {
                let dnskey = Record::from_rdata(name(ZONE), 300, RData::DNSSEC(DNSSECRData::DNSKEY(self.dnskey())));
                HashMap::from([((name(ZONE), RecordType::DNSKEY), self.signed(dnskey))])
            }
        }

        fn txt(owner: &str, text: &str) -> Record {
            Record::from_rdata(name(owner), 300, RData::TXT(TXT::new(vec![text.to_string()])))
        }

        async fn serve(records: Records) -> SocketAddr {
            let socket = UdpSocket::bind("127.0.0.1:0").await.unwrap();
            let addr = socket.local_addr().unwrap();
            tokio::spawn(async move {
                let mut buf = vec![0u8; 4096];
                loop {
                    let Ok((len, peer)) = socket.recv_from(&mut buf).await else {
                        return;
                    };
                    let request = Message::from_vec(&buf[..len]).unwrap();
                    let query = request.queries.first().unwrap().clone();
                    let mut response = Message::response(request.id, OpCode::Query);
                    response.metadata.recursion_desired = true;
                    response.metadata.recursion_available = true;
                    response.add_query(query.clone());
                    if let Some(answers) = records.get(&(query.name().clone(), query.query_type())) {
                        response.add_answers(answers.clone());
                    }
                    let _result = socket.send_to(&response.to_vec().unwrap(), peer).await;
                }
            });
            addr
        }

        /// The client `connect_secure` / `connect` build, pointed at the test server (UDP, a free port). With
        /// validation, the test zone's key is the trust anchor in place of the root keys.
        fn client(addr: SocketAddr, trust_anchor: Option<Arc<TrustAnchors>>) -> DnsClient {
            let validate = trust_anchor.is_some();
            let mut name_server = NameServerConfig::udp(addr.ip());
            name_server.connections[0].port = addr.port();
            let mut conf = ResolverConfig::default();
            conf.add_name_server(name_server);
            let mut builder = TokioResolver::builder_with_config(conf, Default::default())
                .with_options(DnsClient::resolver_opts(validate));
            if let Some(anchor) = trust_anchor {
                builder = builder.with_trust_anchor(anchor);
            }
            DnsClient {
                resolver: builder.build().unwrap(),
                require_dnssec: validate,
            }
        }

        async fn resolve(
            records: Records,
            trust_anchor: Option<Arc<TrustAnchors>>,
        ) -> Result<Vec<String>, DnsClientError> {
            let addr = serve(records).await;
            let mut resolver = DnsSeedResolver::from_client(client(addr, trust_anchor));
            let peers = resolver.resolve(SEED_NAME).await?;
            Ok(peers.iter().map(ToString::to_string).collect())
        }

        fn with_answer(zone: &Zone, answers: Vec<Record>) -> Records {
            let mut records = zone.records();
            records.insert((name(SEED_NAME), RecordType::TXT), answers);
            records
        }

        fn assert_refused_by_name(result: Result<Vec<String>, DnsClientError>) {
            let err = result.expect_err("the answer must be refused");
            assert!(matches!(err, DnsClientError::DnssecValidationFailed { .. }), "{err:?}");
            assert!(err.to_string().contains("seeds.agctest"), "{err}");
        }

        #[tokio::test]
        async fn story_20_27a_signed_answer_is_accepted() {
            let zone = Zone::new();
            let records = with_answer(&zone, zone.signed(txt(SEED_NAME, HONEST)));
            let peers = resolve(records, Some(zone.trust_anchor())).await.unwrap();
            assert_eq!(peers, vec![HONEST.to_string()]);
        }

        #[tokio::test]
        async fn story_20_27a_answer_with_a_bad_signature_is_refused() {
            let zone = Zone::new();
            // the signature is the honest record's, the data is not
            let mut answers = zone.signed(txt(SEED_NAME, HONEST));
            answers[0] = txt(SEED_NAME, FORGED);
            let records = with_answer(&zone, answers);
            assert_refused_by_name(resolve(records.clone(), Some(zone.trust_anchor())).await);
            // control: with DNSSEC off the forged peer is delivered, so the refusal above is the validation
            assert_eq!(resolve(records, None).await.unwrap(), vec![FORGED.to_string()]);
        }

        #[tokio::test]
        async fn story_20_27a_answer_signed_by_another_key_is_refused() {
            let zone = Zone::new();
            let attacker = Zone::new();
            let records = with_answer(&zone, attacker.signed(txt(SEED_NAME, FORGED)));
            assert_refused_by_name(resolve(records, Some(zone.trust_anchor())).await);
        }

        #[tokio::test]
        async fn story_20_27a_expired_signature_is_refused() {
            let zone = Zone::new();
            let record = txt(SEED_NAME, HONEST);
            let rrsig = zone.sign(&record, -7200, -3600);
            let records = with_answer(&zone, vec![record, rrsig]);
            assert_refused_by_name(resolve(records, Some(zone.trust_anchor())).await);
        }

        #[tokio::test]
        async fn story_20_27a_unsigned_answer_for_a_signed_zone_is_refused() {
            // this is also what a resolver that strips signatures looks like: the node cannot validate
            let zone = Zone::new();
            let records = with_answer(&zone, vec![txt(SEED_NAME, FORGED)]);
            assert_refused_by_name(resolve(records.clone(), Some(zone.trust_anchor())).await);
            assert_eq!(resolve(records, None).await.unwrap(), vec![FORGED.to_string()]);
        }

        #[tokio::test]
        async fn story_20_27a_signed_cname_is_followed_and_an_unsigned_one_is_not() {
            let zone = Zone::new();
            let cname = Record::from_rdata(name(SEED_NAME), 300, RData::CNAME(CNAME(name(OTHER_NAME))));
            let mut answers = zone.signed(cname.clone());
            answers.extend(zone.signed(txt(OTHER_NAME, HONEST)));
            let records = with_answer(&zone, answers);
            let peers = resolve(records, Some(zone.trust_anchor())).await.unwrap();
            assert_eq!(peers, vec![HONEST.to_string()]);

            // anyone on the path can write a CNAME that points at a record the zone did sign
            let mut answers = vec![cname];
            answers.extend(zone.signed(txt(OTHER_NAME, FORGED)));
            let records = with_answer(&zone, answers);
            resolve(records, Some(zone.trust_anchor()))
                .await
                .expect_err("an unsigned CNAME must not redirect the seed");
        }

        #[tokio::test]
        async fn story_20_27a_answer_for_a_name_not_asked_is_refused() {
            let zone = Zone::new();
            // validly signed, but for another name
            let records = with_answer(&zone, zone.signed(txt(OTHER_NAME, FORGED)));
            resolve(records, Some(zone.trust_anchor()))
                .await
                .expect_err("a record for another name must not seed this node");

            // slipped in beside the honest record: both validate, only one answers the question
            let mut answers = zone.signed(txt(SEED_NAME, HONEST));
            answers.extend(zone.signed(txt(OTHER_NAME, FORGED)));
            let records = with_answer(&zone, answers);
            for anchor in [Some(zone.trust_anchor()), None] {
                match resolve(records.clone(), anchor).await {
                    // the resolver library may drop the stray record itself
                    Ok(peers) => assert_eq!(peers, vec![HONEST.to_string()]),
                    Err(err) => assert!(matches!(err, DnsClientError::UnaskedName { .. }), "{err:?}"),
                }
            }
        }
    }

    #[test]
    fn connect_secure_requires_dnssec() {
        let client = DnsClient::connect_secure(test_name_server()).unwrap();
        assert!(client.require_dnssec);
    }

    #[test]
    fn connect_does_not_require_dnssec() {
        let client = DnsClient::connect(test_name_server()).unwrap();
        assert!(!client.require_dnssec);
    }

    #[test]
    fn resolver_opts_only_validates_when_asked() {
        assert!(DnsClient::resolver_opts(true).validate);
        assert!(!DnsClient::resolver_opts(false).validate);
    }

    #[tokio::test]
    #[ignore = "Useful for developer testing but requires network access to DNSSEC signed zones."]
    async fn it_rejects_records_that_are_not_provably_authentic() {
        // github.com has TXT records but is not signed, so no chain of trust can be built for it
        let mut client = DnsClient::connect_secure(DnsNameServer::System).unwrap();
        assert!(matches!(
            client.query_txt("github.com").await.unwrap_err(),
            DnsClientError::DnssecValidationFailed { .. }
        ));

        // dnssec-failed.org is intentionally served with broken signatures
        let mut client = DnsClient::connect_secure(DnsNameServer::System).unwrap();
        client.query_txt("dnssec-failed.org").await.unwrap_err();

        // ...while the seed records are signed and validate
        let mut client = DnsClient::connect_secure(DnsNameServer::System).unwrap();
        assert!(!client.query_txt("seeds.esmeralda.tari.com").await.unwrap().is_empty());
    }
}
