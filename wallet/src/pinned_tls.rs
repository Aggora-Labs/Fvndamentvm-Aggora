//! **Story 21.24b (D-835, T18): TLS to the user's own node, with the node's certificate PINNED.** `[CANDIDATE]`; nothing here clears I-9.
//!
//! The node's gRPC server already speaks TLS (a self-signed certificate that names only `localhost`, `127.0.0.1` and `0.0.0.0`) and checks one basic username
//! and password. A wallet on another device reaches it by a LAN address no such certificate names, so a NAME cannot be checked and a CHAIN does not exist.
//! What the user can hold is the certificate itself: the wallet is given the SHA-256 of the node's certificate (its DER bytes), and THAT is the whole check.
//! **No name, no chain, no expiry is judged; only the pin.** The handshake's own signature is still verified under the certificate's key, so the peer
//! must hold the private half of the pinned certificate. A certificate that differs from the pin fails the handshake, so the wallet has sent no request.
//!
//! What the pin protects: a listener on the path that is not the node, and a reader on the path. What it does not: an attacker who holds the node's
//! private key, and a pin lost or stale after the node's certificate is made again (the wallet then refuses, and says so; the user reads the new pin
//! from the node). The wallet reconnects per call and pins again each time (DW-270's other clause, not this story's).
//!
//! The node's credentials are held here, sent only on a connection that passed the pin check ([`PinnedTls::auth`] is read by the TLS path alone), and never
//! printed.
use std::sync::{Arc, Mutex, OnceLock};

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::CryptoProvider;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, SignatureScheme};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use zeroize::Zeroizing;

/// The user's pin and, optionally, the node's basic credentials.
#[derive(Clone)]
pub struct PinnedTls {
    /// SHA-256 of the node's certificate, DER.
    pub pin: [u8; 32],
    /// The whole `Authorization` header value (`Basic ...`), wiped on drop. Never `Debug`-printed.
    auth: Option<Arc<Zeroizing<String>>>,
}

impl std::fmt::Debug for PinnedTls {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "PinnedTls {{ pin: {}, auth: {} }}", hex(&self.pin), if self.auth.is_some() { "(set)" } else { "(none)" })
    }
}

impl PinnedTls {
    /// A pin and, when the node asks for a username and password, `user:password` (the text of the file or variable the user named).
    pub fn new(pin: [u8; 32], user_and_password: Option<&str>) -> Result<PinnedTls, String> {
        let auth = match user_and_password {
            None => None,
            Some(up) => {
                if up.contains(['\n', '\r']) || up.split_once(':').map_or(true, |(u, _)| u.is_empty()) {
                    return Err(crate::words::NODE_AUTH_SHAPE.into());
                }
                Some(Arc::new(basic_header(up)))
            }
        };
        Ok(PinnedTls { pin, auth })
    }

    /// The `Authorization` value to send: read only by the pinned channel's request path.
    pub(crate) fn auth(&self) -> Option<&str> {
        self.auth.as_deref().map(|a| a.as_str())
    }
}

static NODE_TLS: OnceLock<PinnedTls> = OnceLock::new();

/// The command line's pin for this process (set once, by `main`). While it is set, every node address must be `https://` and is held to the pin.
pub fn set_node_tls(tls: PinnedTls) -> Result<(), String> {
    NODE_TLS.set(tls).map_err(|_| "the node's pin was already set".to_string())
}

/// The pin this process was started with, if any.
pub fn node_tls() -> Option<&'static PinnedTls> {
    NODE_TLS.get()
}

/// Lower-case hex.
pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// A pin as the user types it: 64 hex characters, case ignored, with or without `:` between bytes (the form `openssl x509 -fingerprint -sha256` prints, after
/// its `sha256 Fingerprint=`).
pub fn parse_pin(text: &str) -> Result<[u8; 32], String> {
    let digits: String = text.trim().chars().filter(|c| *c != ':').collect();
    let bad = || crate::words::pin_shape(text);
    if digits.len() != 64 || !digits.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(bad());
    }
    let mut out = [0u8; 32];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&digits[2 * i..2 * i + 2], 16).map_err(|_| bad())?;
    }
    Ok(out)
}

/// `Basic base64(user:password)`.
fn basic_header(user_and_password: &str) -> Zeroizing<String> {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let bytes = Zeroizing::new(user_and_password.as_bytes().to_vec());
    let mut out = Zeroizing::new(String::from("Basic "));
    for chunk in bytes.chunks(3) {
        let n = (u32::from(chunk[0]) << 16) | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8) | u32::from(*chunk.get(2).unwrap_or(&0));
        out.push(A[(n >> 18) as usize & 63] as char);
        out.push(A[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { A[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { A[n as usize & 63] as char } else { '=' });
    }
    out
}

/// The text of `Basic base64(user:password)` for a test.
#[doc(hidden)]
pub fn basic_header_for_test(user_and_password: &str) -> String {
    basic_header(user_and_password).to_string()
}

/// Where a failed pin check leaves its words, for the transport to say (the handshake error alone is a library's sentence).
pub type Why = Arc<Mutex<Option<String>>>;

#[derive(Debug)]
struct PinVerifier {
    pin: [u8; 32],
    provider: Arc<CryptoProvider>,
    why: Why,
}

impl ServerCertVerifier for PinVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        let seen: [u8; 32] = Sha256::digest(end_entity.as_ref()).into();
        if bool::from(seen.ct_eq(&self.pin)) {
            return Ok(ServerCertVerified::assertion());
        }
        let words = crate::words::pin_mismatch(&hex(&self.pin), &hex(&seen));
        *self.why.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(words.clone());
        Err(rustls::Error::General(words))
    }

    fn verify_tls12_signature(&self, message: &[u8], cert: &CertificateDer<'_>, dss: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn verify_tls13_signature(&self, message: &[u8], cert: &CertificateDer<'_>, dss: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider.signature_verification_algorithms.supported_schemes()
    }
}

/// A client configuration that accepts exactly the certificate whose SHA-256 is `pin`, and speaks HTTP/2. `why` receives the words of a mismatch.
pub fn client_config(pin: [u8; 32], why: Why) -> Result<Arc<rustls::ClientConfig>, String> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let verifier = Arc::new(PinVerifier { pin, provider: provider.clone(), why });
    let mut config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| format!("cannot set up TLS: {e}"))?
        .dangerous()
        .with_custom_certificate_verifier(verifier)
        .with_no_client_auth();
    config.alpn_protocols = vec![b"h2".to_vec()];
    Ok(Arc::new(config))
}
