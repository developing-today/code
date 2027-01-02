//! Broker TLS (BT-3 Phase 1, #14401; design of record
//! doc/2026-11-24T13-59-26Z_design_broker-tls §§4–6): TLS server
//! authentication on the queue broker's TCP leg, and trust-bundle
//! validation on the queue client's direct TCP leg. BT-6 adds an
//! opt-in Phase 2 verifier that requests, validates, and records an
//! optional broker-client leaf while leaving bearer-token auth intact.
//!
//! Posture, per the design's migration rules:
//! - **Certificates are component identity; the token is still
//!   the authorisation credential.** Nothing here touches token
//!   auth, and the UDS leg never takes TLS (decision D-UDS).
//! - **M1 — additive flags, permissive defaults.** The broker
//!   presents TLS only when `QUEUE_BROKER_TLS_CERT_FILE` and
//!   `QUEUE_BROKER_TLS_KEY_FILE` name a BT-1 `broker-server`
//!   leaf and its on-host key. The client validates only when
//!   `REPO_QUEUE_TLS_TRUST_STORE` names a BT-2 trust store.
//!   When `<BROKER>_TLS_CLIENT_TRUST_STORE` names an active BT-2
//!   trust store, the broker additionally requests an optional
//!   `broker-client` leaf on TLS connections.
//!   With neither set, both sides behave exactly as Phase 0.
//!   The secrets broker's leg carries the same posture under
//!   its own knobs (`SECRETS_BROKER_TLS_TRUST_STORE`,
//!   `SECRETS_BROKER_TLS_BREAK_GLASS=secrets-broker`): the
//!   queue broker's secrets client (`DirectSecrets`, #14400)
//!   validates and presents its bundle version the same way,
//!   so the secrets broker's health surface can record it.
//! - **M2 — the Phase 0 accept path stays.** A TLS-configured
//!   broker dual-accepts on the same port: a first byte of 0x16
//!   (a TLS handshake record) takes the TLS path; anything else
//!   is served as plaintext Phase 0, and the plaintext accept is
//!   logged so adoption is visible before any later phase makes
//!   TLS mandatory.
//! - **Fail closed on validation.** A client with a trust store
//!   refuses a broker whose leaf does not chain to the store's
//!   active anchors — no silent fallback to plaintext. The one
//!   escape is the named operator break-glass
//!   (`REPO_QUEUE_TLS_BREAK_GLASS=queue-broker`), which skips
//!   validation, still encrypts, and logs loudly on every use.

use std::io::{Read, Write};

/// A connected byte stream, plaintext or TLS — the transport
/// layer's exchanges are written against this trait object so a
/// roundtrip does not care which one it holds.
pub trait IoStream: Read + Write + Send {}

impl<T: Read + Write + Send> IoStream for T {}

/// The boxed stream the client roundtrips run over.
pub type BoxedStream = Box<dyn IoStream>;

#[cfg(feature = "client")]
pub use client::{BrokerTlsClient, BrokerTlsLeg};
#[cfg(any(feature = "queue-broker", feature = "secrets-broker"))]
pub use server::{BrokerStream, BrokerTlsServer};

#[cfg(any(feature = "queue-broker", feature = "secrets-broker"))]
mod server {
    use rustls::ServerConfig;
    use rustls::StreamOwned;
    use rustls::pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject};
    use rustls::server::{ServerConnection, WebPkiClientVerifier};
    use sha2::{Digest, Sha256};
    use std::io::{Read, Write};
    use std::net::TcpStream;
    use std::sync::Arc;

    /// The broker's Phase 1 server side: one rustls server
    /// configuration built from the `broker-server` leaf chain
    /// and its on-host private key (PEM files, the shape
    /// `fleet cert leaf issue --profile broker-server` delivers
    /// and the host's own key file holds).
    pub struct BrokerTlsServer {
        config: Arc<ServerConfig>,
        client_auth_optional: bool,
    }

    /// One accepted TCP connection after the Phase 1 sniff: TLS
    /// when the peer opened with a handshake record, plaintext
    /// Phase 0 otherwise.
    pub enum BrokerStream {
        Plain(TcpStream),
        Tls(Box<StreamOwned<ServerConnection, TcpStream>>),
    }

    impl BrokerStream {
        /// Server-observed transport metadata for the HTTP adapter.
        /// The peer address and certificate fingerprint come from the
        /// accepted socket and TLS handshake; clients cannot supply or
        /// override any of this transport metadata with HTTP headers.
        pub(crate) fn request_transport(&self) -> crate::uds_http::RequestTransport {
            let (kind, peer, client_cert_fingerprint) = match self {
                Self::Plain(stream) => (
                    crate::uds_http::RequestTransportKind::TcpPlain,
                    stream.peer_addr(),
                    None,
                ),
                Self::Tls(stream) => (
                    crate::uds_http::RequestTransportKind::TcpTls,
                    stream.sock.peer_addr(),
                    stream
                        .conn
                        .peer_certificates()
                        .and_then(|certs| certs.first())
                        .map(|cert| Sha256::digest(cert.as_ref()).into()),
                ),
            };
            crate::uds_http::RequestTransport {
                kind,
                peer_ip: peer.ok().map(|address| address.ip()),
                client_cert_fingerprint,
            }
        }
    }

    impl Read for BrokerStream {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            match self {
                BrokerStream::Plain(s) => s.read(buf),
                BrokerStream::Tls(s) => s.read(buf),
            }
        }
    }

    impl Write for BrokerStream {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            match self {
                BrokerStream::Plain(s) => s.write(buf),
                BrokerStream::Tls(s) => s.write(buf),
            }
        }
        fn flush(&mut self) -> std::io::Result<()> {
            match self {
                BrokerStream::Plain(s) => s.flush(),
                BrokerStream::Tls(s) => s.flush(),
            }
        }
    }

    impl Drop for BrokerStream {
        fn drop(&mut self) {
            // The broker's one-request-per-connection contract
            // (Connection: close) would otherwise end the TLS
            // session at the bare TCP layer, and rustls readers
            // treat that abrupt end as an error even after a
            // complete response. Send the close_notify alert on
            // the way out (best effort, never blocking on the
            // peer's answer).
            if let BrokerStream::Tls(tls) = self {
                tls.conn.send_close_notify();
                let _ = tls.conn.write_tls(&mut tls.sock);
                let _ = tls.sock.flush();
            }
        }
    }

    impl BrokerTlsServer {
        /// From the queue broker's environment: both
        /// `QUEUE_BROKER_TLS_CERT_FILE` and
        /// `QUEUE_BROKER_TLS_KEY_FILE` set → TLS on; neither →
        /// `Ok(None)` (Phase 0); exactly one, an unreadable
        /// file, or an unusable pair → a startup config error,
        /// named, so the broker refuses to start half-configured
        /// rather than silently serving plaintext. BT-6 client
        /// verification is additive and default-off; set
        /// `QUEUE_BROKER_TLS_CLIENT_TRUST_STORE` to the active BT-2
        /// store to request and optionally verify broker-client leaves.
        #[cfg(feature = "queue-broker")]
        pub fn from_env() -> Result<Option<Arc<Self>>, String> {
            let client_store = std::env::var("QUEUE_BROKER_TLS_CLIENT_TRUST_STORE")
                .ok()
                .filter(|value| !value.trim().is_empty());
            let Some(client_store) = client_store else {
                return Self::from_env_prefix("QUEUE_BROKER");
            };
            let Some((cert_name, key_name, cert_file, key_file, cert_pem, key_pem)) =
                Self::server_pair_from_env("QUEUE_BROKER")?
            else {
                return Err(
                    "QUEUE_BROKER_TLS_CLIENT_TRUST_STORE is set without QUEUE_BROKER_TLS_CERT_FILE and QUEUE_BROKER_TLS_KEY_FILE".into(),
                );
            };
            let (_bundle, client_roots_pem) = fleet_cert::trust::active_anchors(
                std::path::Path::new(client_store.trim()),
                fleet_cert::chain::TrustSelection::Classical,
            )
            .map_err(|error| {
                format!(
                    "QUEUE_BROKER_TLS_CLIENT_TRUST_STORE {}: {error}",
                    client_store.trim()
                )
            })?;
            let server = Self::from_pem_with_client_roots(&cert_pem, &key_pem, &client_roots_pem)
                .map_err(|error| {
                    format!(
                        "queue-broker TLS config ({cert_name} {cert_file}, {key_name} {key_file}): {error}"
                    )
                })?;
            Ok(Some(Arc::new(server)))
        }

        /// Broker-specific additive configuration; no process environment mutation.
        pub fn from_env_prefix(prefix: &str) -> Result<Option<Arc<Self>>, String> {
            let client_store_name = format!("{prefix}_TLS_CLIENT_TRUST_STORE");
            let client_store = std::env::var(&client_store_name)
                .ok()
                .filter(|value| !value.trim().is_empty());
            let Some((cert_name, key_name, cert_file, key_file, cert_pem, key_pem)) =
                Self::server_pair_from_env(prefix)?
            else {
                if client_store.is_some() {
                    return Err(format!(
                        "{client_store_name} is set without {prefix}_TLS_CERT_FILE and {prefix}_TLS_KEY_FILE"
                    ));
                }
                return Ok(None);
            };
            let server = match client_store.as_deref() {
                Some(store_path) => {
                    let (_bundle, client_roots_pem) = fleet_cert::trust::active_anchors(
                        std::path::Path::new(store_path.trim()),
                        fleet_cert::chain::TrustSelection::Classical,
                    )
                    .map_err(|error| {
                        format!("{client_store_name} {}: {error}", store_path.trim())
                    })?;
                    Self::from_pem_with_client_roots(&cert_pem, &key_pem, &client_roots_pem)
                }
                None => Self::from_pem(&cert_pem, &key_pem),
            };
            let server = server.map_err(|error| {
                format!(
                    "broker TLS config ({cert_name} {cert_file}, {key_name} {key_file}): {error}"
                )
            })?;
            Ok(Some(Arc::new(server)))
        }

        fn server_pair_from_env(
            prefix: &str,
        ) -> Result<Option<(String, String, String, String, Vec<u8>, Vec<u8>)>, String> {
            let cert_name = format!("{prefix}_TLS_CERT_FILE");
            let key_name = format!("{prefix}_TLS_KEY_FILE");
            let cert_file = std::env::var(&cert_name)
                .ok()
                .filter(|value| !value.trim().is_empty());
            let key_file = std::env::var(&key_name)
                .ok()
                .filter(|value| !value.trim().is_empty());
            match (cert_file, key_file) {
                (None, None) => Ok(None),
                (Some(cert_file), Some(key_file)) => {
                    let cert_pem = std::fs::read(&cert_file).map_err(|error| {
                        format!("{cert_name} {cert_file}: cannot read: {error}")
                    })?;
                    let key_pem = std::fs::read(&key_file)
                        .map_err(|error| format!("{key_name} {key_file}: cannot read: {error}"))?;
                    Ok(Some((
                        cert_name, key_name, cert_file, key_file, cert_pem, key_pem,
                    )))
                }
                (Some(_), None) => Err(format!(
                    "{cert_name} is set but {key_name} is not; broker TLS needs the leaf chain and its on-host key together"
                )),
                (None, Some(_)) => Err(format!(
                    "{key_name} is set but {cert_name} is not; broker TLS needs the leaf chain and its on-host key together"
                )),
            }
        }

        /// Build the server configuration from a PEM leaf chain
        /// (leaf first, then its issuers) and a PEM PKCS#8 key.
        pub fn from_pem(cert_chain_pem: &[u8], key_pem: &[u8]) -> Result<Self, String> {
            Self::from_pem_with_roots(cert_chain_pem, key_pem, None)
        }

        #[cfg(any(feature = "queue-broker", feature = "secrets-broker"))]
        pub fn from_pem_with_client_roots(
            cert_chain_pem: &[u8],
            key_pem: &[u8],
            client_roots_pem: &[u8],
        ) -> Result<Self, String> {
            Self::from_pem_with_roots(cert_chain_pem, key_pem, Some(client_roots_pem))
        }

        fn from_pem_with_roots(
            cert_chain_pem: &[u8],
            key_pem: &[u8],
            client_roots_pem: Option<&[u8]>,
        ) -> Result<Self, String> {
            let certs: Vec<CertificateDer<'static>> =
                CertificateDer::pem_slice_iter(cert_chain_pem)
                    .collect::<Result<_, _>>()
                    .map_err(|e| format!("cannot parse certificate chain PEM: {e}"))?;
            if certs.is_empty() {
                return Err("certificate chain PEM holds no certificates".to_string());
            }
            let key = PrivateKeyDer::from_pem_slice(key_pem)
                .map_err(|e| format!("cannot parse private key PEM: {e}"))?;
            let provider = Arc::new(rustls::crypto::ring::default_provider());
            let builder = ServerConfig::builder_with_provider(Arc::clone(&provider))
                .with_safe_default_protocol_versions()
                .map_err(|error| format!("TLS protocol versions: {error}"))?;
            let (builder, client_auth_optional) = if let Some(client_roots_pem) = client_roots_pem {
                let mut roots = rustls::RootCertStore::empty();
                for root in CertificateDer::pem_slice_iter(client_roots_pem) {
                    roots
                        .add(root.map_err(|error| {
                            format!("cannot parse client trust root PEM: {error}")
                        })?)
                        .map_err(|error| format!("client trust root is not usable: {error}"))?;
                }
                if roots.is_empty() {
                    return Err("client trust bundle holds no usable roots".into());
                }
                let verifier = WebPkiClientVerifier::builder_with_provider(
                    Arc::new(roots),
                    Arc::clone(&provider),
                )
                .allow_unauthenticated()
                .build()
                .map_err(|error| {
                    format!("cannot build optional client certificate verifier: {error}")
                })?;
                (builder.with_client_cert_verifier(verifier), true)
            } else {
                (builder.with_no_client_auth(), false)
            };
            let config = builder
                .with_single_cert(certs, key)
                .map_err(|e| format!("leaf chain + key do not form a server identity: {e}"))?;
            Ok(Self {
                config: Arc::new(config),
                client_auth_optional,
            })
        }

        pub fn client_auth_optional(&self) -> bool {
            self.client_auth_optional
        }

        /// Accept one connection: sniff the first byte (a TLS
        /// handshake record starts 0x16), drive the handshake to
        /// completion so a failure is logged here and drops the
        /// connection, or pass the stream through as plaintext
        /// Phase 0 with an adoption-evidence log line. `None`
        /// means the connection is dead and must be dropped.
        pub fn accept(&self, mut stream: TcpStream) -> Option<BrokerStream> {
            let mut first = [0u8; 1];
            match stream.peek(&mut first) {
                Ok(1) => {}
                Ok(_) => return None,
                Err(e) => {
                    crate::log::info(
                        "queue-broker",
                        &format!("TLS accept: cannot peek first byte: {e}"),
                    );
                    return None;
                }
            }
            if first[0] != 0x16 {
                crate::log::info(
                    "queue-broker",
                    "TLS accept: plaintext Phase 0 connection on the TLS-configured leg (dual-accept, design rule M2)",
                );
                return Some(BrokerStream::Plain(stream));
            }
            let conn = match ServerConnection::new(Arc::clone(&self.config)) {
                Ok(conn) => conn,
                Err(e) => {
                    crate::log::info(
                        "queue-broker",
                        &format!("TLS accept: cannot start server connection: {e}"),
                    );
                    return None;
                }
            };
            let mut tls = StreamOwned::new(conn, stream);
            if let Err(e) = tls.conn.complete_io(&mut tls.sock) {
                crate::log::info(
                    "queue-broker",
                    &format!("TLS accept: handshake failed: {e}"),
                );
                return None;
            }
            if let Some(peer_certs) = tls.conn.peer_certificates() {
                if let Some(leaf) = peer_certs.first()
                    && !is_broker_client_leaf(leaf.as_ref())
                {
                    crate::log::info(
                        "queue-broker",
                        "TLS accept: verified client certificate does not satisfy the broker-client profile",
                    );
                    return None;
                }
            }
            Some(BrokerStream::Tls(Box::new(tls)))
        }
    }

    /// The trust verifier checks the chain and clientAuth EKU. The
    /// profile-specific SAN rule is separate: a broker-client leaf must
    /// name an internal component and at least one tailnet address.
    pub(super) fn is_broker_client_leaf(der: &[u8]) -> bool {
        use x509_parser::extensions::{GeneralName, ParsedExtension};

        let Ok((_, cert)) = x509_parser::parse_x509_certificate(der) else {
            return false;
        };
        let Some(san) = cert
            .tbs_certificate
            .extensions()
            .iter()
            .find_map(|extension| match extension.parsed_extension() {
                ParsedExtension::SubjectAlternativeName(san) => Some(san),
                _ => None,
            })
        else {
            return false;
        };
        let mut dns_names = Vec::new();
        let mut ip_addresses = Vec::new();
        for name in &san.general_names {
            match name {
                GeneralName::DNSName(name) => dns_names.push((*name).to_owned()),
                GeneralName::IPAddress(bytes) => match bytes.len() {
                    4 => ip_addresses.push(std::net::IpAddr::from([
                        bytes[0], bytes[1], bytes[2], bytes[3],
                    ])),
                    16 => {
                        let octets: [u8; 16] = (*bytes).try_into().expect("length checked");
                        ip_addresses.push(std::net::IpAddr::from(octets));
                    }
                    _ => return false,
                },
                _ => {}
            }
        }
        fleet_cert::profile::check_broker_sans("broker-client", None, &dns_names, &ip_addresses)
            .is_ok()
    }
}

#[cfg(feature = "client")]
mod client {
    use super::BoxedStream;
    use fleet_cert::chain::TrustSelection;
    use fleet_cert::trust::{VersionRef, active_anchors};
    use rustls::ClientConfig;
    use rustls::StreamOwned;
    use rustls::client::ClientConnection;
    use rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName, pem::PemObject};
    use std::net::TcpStream;
    use std::path::Path;
    use std::sync::Arc;

    /// One broker leg a client can validate against a BT-2
    /// trust store. Each leg has its own environment knobs and
    /// its own named break-glass value, so configuring one
    /// broker's leg never silently changes another's (the BT-3
    /// queue-broker knobs predate the secrets-broker leg and
    /// keep their historical names).
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum BrokerTlsLeg {
        QueueBroker,
        SecretsBroker,
    }

    impl BrokerTlsLeg {
        /// The leg's name: the break-glass value an operator
        /// must set, and the display name in errors and logs.
        pub fn display(self) -> &'static str {
            match self {
                Self::QueueBroker => "queue-broker",
                Self::SecretsBroker => "secrets-broker",
            }
        }

        fn break_glass_var(self) -> &'static str {
            match self {
                Self::QueueBroker => "REPO_QUEUE_TLS_BREAK_GLASS",
                Self::SecretsBroker => "SECRETS_BROKER_TLS_BREAK_GLASS",
            }
        }

        fn trust_store_var(self) -> &'static str {
            match self {
                Self::QueueBroker => "REPO_QUEUE_TLS_TRUST_STORE",
                Self::SecretsBroker => "SECRETS_BROKER_TLS_TRUST_STORE",
            }
        }

        fn client_cert_var(self) -> &'static str {
            match self {
                Self::QueueBroker => "REPO_QUEUE_TLS_CLIENT_CERT_FILE",
                Self::SecretsBroker => "SECRETS_BROKER_TLS_CLIENT_CERT_FILE",
            }
        }

        fn client_key_var(self) -> &'static str {
            match self {
                Self::QueueBroker => "REPO_QUEUE_TLS_CLIENT_KEY_FILE",
                Self::SecretsBroker => "SECRETS_BROKER_TLS_CLIENT_KEY_FILE",
            }
        }
    }

    /// The client's Phase 1 posture for one direct TCP leg,
    /// resolved from the environment per connection (the trust
    /// store re-verifies on every read, so a rollover lands
    /// without a client restart — BT-2 §27.3 item 9 behaviour).
    pub enum BrokerTlsClient {
        /// No trust store configured: Phase 0 plaintext.
        Plain,
        /// Validate the broker leaf against the trust store's
        /// active classical anchors; fail closed on any error.
        Validate {
            config: Arc<ClientConfig>,
            bundle: VersionRef,
            leg: BrokerTlsLeg,
        },
        /// The named break-glass override: TLS with validation
        /// skipped, logged on every connection.
        BreakGlass {
            config: Arc<ClientConfig>,
            leg: BrokerTlsLeg,
        },
    }

    /// Accepts any server certificate. Only reachable through
    /// the named break-glass override; the signature checks
    /// still run (the leaf must prove possession of its key) —
    /// what is skipped is chain validation, not the handshake.
    #[derive(Debug)]
    struct AcceptAnyServerCert;

    impl rustls::client::danger::ServerCertVerifier for AcceptAnyServerCert {
        fn verify_server_cert(
            &self,
            _end_entity: &CertificateDer<'_>,
            _intermediates: &[CertificateDer<'_>],
            _server_name: &ServerName<'_>,
            _ocsp_response: &[u8],
            _now: rustls::pki_types::UnixTime,
        ) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
            Ok(rustls::client::danger::ServerCertVerified::assertion())
        }

        fn verify_tls12_signature(
            &self,
            _message: &[u8],
            _cert: &CertificateDer<'_>,
            _dss: &rustls::DigitallySignedStruct,
        ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
            Ok(rustls::client::danger::HandshakeSignatureValid::assertion())
        }

        fn verify_tls13_signature(
            &self,
            _message: &[u8],
            _cert: &CertificateDer<'_>,
            _dss: &rustls::DigitallySignedStruct,
        ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
            Ok(rustls::client::danger::HandshakeSignatureValid::assertion())
        }

        fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
            rustls::crypto::ring::default_provider()
                .signature_verification_algorithms
                .supported_schemes()
        }
    }

    impl BrokerTlsClient {
        /// Resolve the queue-broker leg's posture from the
        /// environment (see [`BrokerTlsClient::from_env_for`]).
        pub fn from_env() -> Result<Self, String> {
            Self::from_env_for(BrokerTlsLeg::QueueBroker)
        }

        /// Resolve one leg's posture from the environment:
        /// the leg's break-glass variable, set to the leg's own
        /// name (the named override; any other non-empty value
        /// is a config error, so a typo never silently disables
        /// or enables it), wins over the leg's trust-store
        /// variable, which wins over the Phase 0 default.
        pub fn from_env_for(leg: BrokerTlsLeg) -> Result<Self, String> {
            let client_identity = Self::client_identity_from_env(leg)?;
            let identity = client_identity
                .as_ref()
                .map(|(cert, key)| (cert.as_slice(), key.as_slice()));
            if let Ok(v) = std::env::var(leg.break_glass_var()) {
                let v = v.trim();
                if v == leg.display() {
                    return Self::break_glass_with_identity(leg, identity);
                }
                if !v.is_empty() {
                    return Err(format!(
                        "{}={v:?} is not the named break-glass override; \
                         set it to {:?} to skip broker TLS validation",
                        leg.break_glass_var(),
                        leg.display()
                    ));
                }
            }
            if let Ok(store) = std::env::var(leg.trust_store_var()) {
                if !store.trim().is_empty() {
                    return Self::validate_from_store_with_identity_for(
                        Path::new(store.trim()),
                        leg,
                        identity,
                    );
                }
            }
            if client_identity.is_some() {
                return Err(format!(
                    "{} and {} require {} or the named TLS break-glass setting",
                    leg.client_cert_var(),
                    leg.client_key_var(),
                    leg.trust_store_var()
                ));
            }
            Ok(Self::Plain)
        }

        fn client_identity_from_env(
            leg: BrokerTlsLeg,
        ) -> Result<Option<(Vec<u8>, Vec<u8>)>, String> {
            let cert = std::env::var(leg.client_cert_var())
                .ok()
                .filter(|value| !value.trim().is_empty());
            let key = std::env::var(leg.client_key_var())
                .ok()
                .filter(|value| !value.trim().is_empty());
            match (cert, key) {
                (None, None) => Ok(None),
                (Some(cert), Some(key)) => {
                    let cert_pem = std::fs::read(cert.trim()).map_err(|error| {
                        format!(
                            "{} {}: cannot read: {error}",
                            leg.client_cert_var(),
                            cert.trim()
                        )
                    })?;
                    let key_pem = std::fs::read(key.trim()).map_err(|error| {
                        format!(
                            "{} {}: cannot read: {error}",
                            leg.client_key_var(),
                            key.trim()
                        )
                    })?;
                    Ok(Some((cert_pem, key_pem)))
                }
                (Some(_), None) => Err(format!(
                    "{} is set but {}; broker client identity needs the leaf chain and key together",
                    leg.client_cert_var(),
                    leg.client_key_var()
                )),
                (None, Some(_)) => Err(format!(
                    "{} is set but {}; broker client identity needs the leaf chain and key together",
                    leg.client_key_var(),
                    leg.client_cert_var()
                )),
            }
        }

        /// Validate against the active anchors of the BT-2
        /// trust store at `store`, for the queue-broker leg
        /// (see [`BrokerTlsClient::validate_from_store_for`]).
        pub fn validate_from_store(store: &Path) -> Result<Self, String> {
            Self::validate_from_store_for(store, BrokerTlsLeg::QueueBroker)
        }

        /// Validate against the active anchors of the BT-2
        /// trust store at `store` (fleet-cert's store layout;
        /// `active_anchors` re-verifies the installed bundle
        /// against its recorded content hash on every read and
        /// fails closed on drift).
        pub fn validate_from_store_for(store: &Path, leg: BrokerTlsLeg) -> Result<Self, String> {
            Self::validate_from_store_with_identity_for(store, leg, None)
        }

        /// Validate the broker certificate and optionally present a
        /// machine-local broker-client leaf on the same TLS connection.
        pub fn validate_from_store_with_client_identity(
            store: &Path,
            leg: BrokerTlsLeg,
            cert_chain_pem: &[u8],
            key_pem: &[u8],
        ) -> Result<Self, String> {
            Self::validate_from_store_with_identity_for(store, leg, Some((cert_chain_pem, key_pem)))
        }

        fn validate_from_store_with_identity_for(
            store: &Path,
            leg: BrokerTlsLeg,
            identity: Option<(&[u8], &[u8])>,
        ) -> Result<Self, String> {
            let (bundle, anchors_pem) =
                active_anchors(store, TrustSelection::Classical).map_err(|e| {
                    format!("{} TLS trust store {}: {e}", leg.display(), store.display())
                })?;
            let mut roots = rustls::RootCertStore::empty();
            for cert in CertificateDer::pem_slice_iter(&anchors_pem) {
                let cert = cert.map_err(|e| {
                    format!(
                        "{} TLS trust store {}: cannot parse anchor PEM: {e}",
                        leg.display(),
                        store.display()
                    )
                })?;
                roots.add(cert).map_err(|e| {
                    format!(
                        "{} TLS trust store {}: anchor is not a usable trust root: {e}",
                        leg.display(),
                        store.display()
                    )
                })?;
            }
            if roots.is_empty() {
                return Err(format!(
                    "{} TLS trust store {}: the active bundle holds no classical anchors",
                    leg.display(),
                    store.display()
                ));
            }
            let provider = Arc::new(rustls::crypto::ring::default_provider());
            let builder = ClientConfig::builder_with_provider(provider)
                .with_safe_default_protocol_versions()
                .map_err(|e| format!("TLS protocol versions: {e}"))?
                .with_root_certificates(roots);
            let config = if let Some((cert_chain_pem, key_pem)) = identity {
                let certs = CertificateDer::pem_slice_iter(cert_chain_pem)
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|error| {
                        format!("cannot parse broker-client certificate PEM: {error}")
                    })?;
                if certs.is_empty() {
                    return Err("broker-client certificate chain is empty".into());
                }
                let key = PrivateKeyDer::from_pem_slice(key_pem).map_err(|error| {
                    format!("cannot parse broker-client private key PEM: {error}")
                })?;
                builder.with_client_auth_cert(certs, key).map_err(|error| {
                    format!("broker-client certificate and key do not match: {error}")
                })?
            } else {
                builder.with_no_client_auth()
            };
            Ok(Self::Validate {
                config: Arc::new(config),
                bundle,
                leg,
            })
        }

        /// The break-glass posture for the queue-broker leg:
        /// encrypt, validate nothing.
        pub fn break_glass() -> Self {
            Self::break_glass_for(BrokerTlsLeg::QueueBroker)
        }

        /// The break-glass posture for one leg: encrypt,
        /// validate nothing.
        pub fn break_glass_for(leg: BrokerTlsLeg) -> Self {
            Self::break_glass_with_identity(leg, None).expect("no client identity cannot fail")
        }

        fn break_glass_with_identity(
            leg: BrokerTlsLeg,
            identity: Option<(&[u8], &[u8])>,
        ) -> Result<Self, String> {
            let provider = Arc::new(rustls::crypto::ring::default_provider());
            let builder = ClientConfig::builder_with_provider(provider)
                .with_safe_default_protocol_versions()
                .map_err(|error| format!("TLS protocol versions: {error}"))?
                .dangerous()
                .with_custom_certificate_verifier(Arc::new(AcceptAnyServerCert));
            let config = if let Some((cert_chain_pem, key_pem)) = identity {
                let certs = CertificateDer::pem_slice_iter(cert_chain_pem)
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|error| {
                        format!("cannot parse broker-client certificate PEM: {error}")
                    })?;
                if certs.is_empty() {
                    return Err("broker-client certificate chain is empty".into());
                }
                let key = PrivateKeyDer::from_pem_slice(key_pem).map_err(|error| {
                    format!("cannot parse broker-client private key PEM: {error}")
                })?;
                builder.with_client_auth_cert(certs, key).map_err(|error| {
                    format!("broker-client certificate and key do not match: {error}")
                })?
            } else {
                builder.with_no_client_auth()
            };
            Ok(Self::BreakGlass {
                config: Arc::new(config),
                leg,
            })
        }

        /// The acknowledged trust-bundle stamp this posture
        /// validates against (design §6: the version a client
        /// presents is the rollover health signal — recorded
        /// here for the handshake/health surfaces that consume
        /// it with BT-4/BT-5).
        pub fn bundle_version(&self) -> Option<u32> {
            match self {
                Self::Validate { bundle, .. } => Some(bundle.version),
                _ => None,
            }
        }

        /// Wrap a connected TCP stream per the posture. For
        /// `Validate`, the handshake is driven to completion
        /// here so a wrong or untrusted broker leaf is refused
        /// at connect time with a named error — never discovered
        /// mid-request, never fallen back from.
        pub fn wrap(&self, stream: TcpStream, host: &str) -> Result<BoxedStream, String> {
            let (config, leg) = match self {
                Self::Plain => return Ok(Box::new(stream)),
                Self::Validate { config, leg, .. } => (config, *leg),
                Self::BreakGlass { config, leg } => {
                    crate::log::info(
                        leg.display(),
                        &format!(
                            "BREAK-GLASS: {}={} — connecting \
                             WITHOUT validating the broker certificate",
                            leg.break_glass_var(),
                            leg.display()
                        ),
                    );
                    (config, *leg)
                }
            };
            let name = ServerName::try_from(host.to_string()).map_err(|e| {
                format!(
                    "{} TLS: {host:?} is not a usable server name: {e}",
                    leg.display()
                )
            })?;
            let conn = ClientConnection::new(Arc::clone(config), name).map_err(|e| {
                format!("{} TLS: cannot start client connection: {e}", leg.display())
            })?;
            let mut tls = StreamOwned::new(conn, stream);
            if let Err(e) = tls.conn.complete_io(&mut tls.sock) {
                return Err(match self {
                    Self::Validate { bundle, .. } => format!(
                        "{} TLS validation failed for {host} against trust bundle \
                         version {} (content {}): {e} — connection refused, fail closed; \
                         if the broker leaf was re-issued, roll the trust bundle forward, \
                         or use the named break-glass {}={}",
                        leg.display(),
                        bundle.version,
                        bundle.content_sha256,
                        leg.break_glass_var(),
                        leg.display()
                    ),
                    _ => format!("{} TLS handshake with {host} failed: {e}", leg.display()),
                });
            }
            Ok(Box::new(tls))
        }
    }
}

#[cfg(all(test, feature = "queue-broker"))]
mod tests {
    //! The synthetic estate (design §5.2 Phase 1 acceptance):
    //! a fleet-cert root set → Base issuer → `broker-server`
    //! leaf issued from an on-host key + CSR → BT-2 trust bundle
    //! staged, acknowledged and activated — then the real
    //! `tcp_http::serve_tls` broker leg and the real client
    //! wrap, exercised over loopback.
    use super::{BrokerTlsClient, BrokerTlsLeg, BrokerTlsServer};
    use crate::tcp_http;
    use fleet_cert::algorithm::AlgorithmId;
    use fleet_cert::bundle::{load_bundle, read_artifact};
    use fleet_cert::chain::TrustSelection;
    use fleet_cert::engine;
    use fleet_cert::graph::CrossSigningMode;
    use fleet_cert::model::{
        IssuerCreateRequest, IssuerPurpose, LeafIssueRequest, RootCreateRequest, SignerSource,
    };
    use fleet_cert::timeparse::{CalendarDuration, Rfc3339};
    use fleet_cert::trust::{
        TrustExportRequest, acknowledge, activate, active_anchors, export_trust_bundle,
        stage_bundle,
    };
    use rcgen::{BasicConstraints, CertificateParams, ExtendedKeyUsagePurpose, IsCa, KeyPair};
    use rustls::client::ClientConnection;
    use rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName, pem::PemObject};
    use rustls::{ClientConfig, RootCertStore, StreamOwned};
    use sha2::{Digest, Sha256};
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use std::time::Duration;

    const NB: &str = "2026-01-01T00:00:00Z";
    const LEAF_NB: &str = "2026-11-01T00:00:00Z";
    const AT: &str = "2026-11-20T00:00:00Z";
    const BROKER_IP: &str = "100.99.113.103";
    const TOKEN: &str = "test-token";

    fn ts(s: &str) -> Rfc3339 {
        Rfc3339::parse(s).unwrap()
    }

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let dir = std::env::temp_dir().join(format!(
                "fleet-queue-broker-tls-{tag}-{}-{nanos}",
                std::process::id()
            ));
            std::fs::create_dir_all(&dir).unwrap();
            TempDir(dir)
        }
        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    struct Estate {
        /// Trust store with the estate's bundle activated.
        store: PathBuf,
        /// The exported trust bundle directory (for staging
        /// stores that never activate).
        bundle_dir: PathBuf,
        /// Leaf chain PEM (leaf + issuer) for the broker.
        chain_pem: Vec<u8>,
        /// The broker host's PKCS#8 key PEM.
        key_pem: String,
    }

    fn build_estate(tmp: &TempDir, tag: &str, org: &str) -> Estate {
        let root_dir = tmp.path().join(format!("{tag}-roots"));
        engine::create_root_set(
            &RootCreateRequest {
                set_name: None,
                base_domain: None,
                organization: org.into(),
                country: "US".into(),
                algorithms: vec![AlgorithmId::P256],
                generation: 1,
                partition: "A".into(),
                cross_signing: CrossSigningMode::Both,
                not_before: ts(NB),
                not_after: ts("2046-01-01T00:00:00Z"),
                cross_not_after: None,
                allow_legacy_root_strength: false,
                private_store: None,
            },
            &root_dir,
        )
        .unwrap();
        let issuer_dir = tmp.path().join(format!("{tag}-issuer"));
        engine::create_issuer_set(
            &IssuerCreateRequest {
                root_bundle: root_dir.clone(),
                root_signer: SignerSource {
                    key_dir: root_dir.join("private/keys"),
                },
                name: "Base".into(),
                purpose: IssuerPurpose::General,
                ou: None,
                slots: vec![(AlgorithmId::P256, "a".to_string())],
                cross_signing: CrossSigningMode::RootsOnly,
                not_before: ts(NB),
                not_after: ts("2031-01-01T00:00:00Z"),
                allow_legacy_root_strength: false,
                permitted_dns: vec![],
                private_store: None,
            },
            &issuer_dir,
        )
        .unwrap();

        // The broker host's own key + CSR (design §4: the key is
        // generated on the host that runs the broker and never
        // moves; the issuer only ever sees the CSR).
        let host_key = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).unwrap();
        let csr_params = rcgen::CertificateParams::new(Vec::<String>::new()).unwrap();
        let csr = csr_params.serialize_request(&host_key).unwrap();
        let csr_path = tmp.path().join(format!("{tag}-broker.csr.pem"));
        std::fs::write(&csr_path, csr.pem().unwrap()).unwrap();

        let leaf_dir = tmp.path().join(format!("{tag}-leaf"));
        engine::issue_leaf(
            &LeafIssueRequest {
                issuer_bundle: issuer_dir.clone(),
                issuer_signer: SignerSource {
                    key_dir: issuer_dir.join("private/keys"),
                },
                profile: "broker-server".into(),
                name: "queue-broker".into(),
                common_name: None,
                dns_names: vec!["queue-broker.internal".into()],
                ip_addresses: vec![BROKER_IP.parse().unwrap()],
                csr: Some(csr_path),
                key_algorithm: None,
                issuer_algorithm: Some(AlgorithmId::P256),
                issuer_partition: None,
                not_before: ts(LEAF_NB),
                not_after: CalendarDuration::days(90).add_to(ts(LEAF_NB)).unwrap(),
                private_store: None,
            },
            &leaf_dir,
        )
        .unwrap();

        // The chain the broker presents: its leaf, then the
        // issuing Base cert.
        let leaf_bundle = load_bundle(&leaf_dir).unwrap();
        let leaf_record = leaf_bundle
            .manifest
            .certificates
            .iter()
            .find(|r| r.role == "leaf")
            .unwrap();
        let mut chain_pem = read_artifact(&leaf_bundle, &leaf_record.cert_path).unwrap();
        let issuer_bundle = load_bundle(&issuer_dir).unwrap();
        for record in &issuer_bundle.manifest.certificates {
            if record.role == "issuer" {
                chain_pem.extend(read_artifact(&issuer_bundle, &record.cert_path).unwrap());
            }
        }

        // BT-2: export the trust bundle from the root set and
        // run the two-phase rollover into a client store.
        let bundle_dir = tmp.path().join(format!("{tag}-trust-bundle"));
        export_trust_bundle(
            &TrustExportRequest {
                root_bundles: vec![root_dir],
                version: 1,
                name: "Fleet Trust Bundle".into(),
                at: ts(AT),
            },
            &bundle_dir,
        )
        .unwrap();
        let store = tmp.path().join(format!("{tag}-store"));
        stage_bundle(&store, &bundle_dir).unwrap();
        acknowledge(&store, None, ts(AT)).unwrap();
        activate(&store, None).unwrap();

        Estate {
            store,
            bundle_dir,
            chain_pem,
            key_pem: host_key.serialize_pem(),
        }
    }

    /// Serve the estate's broker leg on a loopback port with
    /// the production precheck shape: the token gate runs
    /// before the handler, exactly as on the real broker.
    fn serve_estate(estate: &Estate) -> std::net::SocketAddr {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = Arc::new(
            BrokerTlsServer::from_pem(&estate.chain_pem, estate.key_pem.as_bytes()).unwrap(),
        );
        std::thread::spawn(move || {
            tcp_http::serve_tls(
                listener,
                server,
                |head| {
                    if head.header("X-Agent-Token") == Some(TOKEN) {
                        None
                    } else {
                        Some((401, b"{\"error\":\"bad token\"}".to_vec()))
                    }
                },
                |_| (200, b"{\"ok\":true}".to_vec()),
            );
        });
        addr
    }

    /// The same synthetic TLS server with the server-observed request
    /// transport captured by the handler (the parser's default alone is
    /// not evidence that the TLS adapter propagated the handshake).
    fn serve_estate_observing_transport(
        estate: &Estate,
        client_roots_pem: Option<&[u8]>,
        observed: std::sync::mpsc::Sender<(crate::uds_http::RequestTransport, Option<String>)>,
    ) -> std::net::SocketAddr {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = Arc::new(match client_roots_pem {
            Some(roots) => BrokerTlsServer::from_pem_with_client_roots(
                &estate.chain_pem,
                estate.key_pem.as_bytes(),
                roots,
            )
            .unwrap(),
            None => {
                BrokerTlsServer::from_pem(&estate.chain_pem, estate.key_pem.as_bytes()).unwrap()
            }
        });
        std::thread::spawn(move || {
            tcp_http::serve_tls(
                listener,
                server,
                |head| {
                    if head.header("X-Agent-Token") == Some(TOKEN) {
                        None
                    } else {
                        Some((401, b"{\"error\":\"bad token\"}".to_vec()))
                    }
                },
                move |req| {
                    let version = req
                        .header("X-Fleet-Trust-Bundle-Version")
                        .map(str::to_string);
                    let _ = observed.send((req.transport, version));
                    (200, b"{\"ok\":true}".to_vec())
                },
            );
        });
        addr
    }

    /// One client roundtrip in the shape of the direct TCP leg:
    /// connect, wrap per the posture, POST with the token,
    /// read the whole response.
    fn roundtrip(
        addr: std::net::SocketAddr,
        mode: &BrokerTlsClient,
        token: &str,
    ) -> Result<String, String> {
        let mut stream = TcpStream::connect(addr)
            .map_err(|e| format!("cannot connect to queue-broker at {addr}: {e}"))?;
        stream
            .set_read_timeout(Some(Duration::from_secs(30)))
            .unwrap();
        stream
            .set_write_timeout(Some(Duration::from_secs(30)))
            .unwrap();
        let mut stream = mode.wrap(stream, BROKER_IP)?;
        let body = b"{}";
        let bundle_version = mode
            .bundle_version()
            .map(|version| format!("X-Fleet-Trust-Bundle-Version: {version}\r\n"))
            .unwrap_or_default();
        let head = format!(
            "POST /healthz HTTP/1.1\r\nHost: {addr}\r\nX-Agent-Token: {token}\r\n{bundle_version}\
             Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        stream
            .write_all(head.as_bytes())
            .and_then(|_| stream.write_all(body))
            .map_err(|e| format!("queue-broker write failed: {e}"))?;
        let mut raw = Vec::new();
        stream
            .read_to_end(&mut raw)
            .map_err(|e| format!("queue-broker read failed: {e}"))?;
        Ok(String::from_utf8_lossy(&raw).to_string())
    }

    fn client_identity_material() -> (Vec<u8>, String, Vec<u8>, [u8; 32]) {
        let ca_key = KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).unwrap();
        let mut ca_params =
            CertificateParams::new(vec!["broker-client-issuer.internal".into()]).unwrap();
        ca_params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        let ca_cert = ca_params.self_signed(&ca_key).unwrap();
        let issuer = rcgen::Issuer::new(ca_params, &ca_key);

        let client_key = KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).unwrap();
        let mut client_params =
            CertificateParams::new(vec!["queue-client.fleet.internal".into()]).unwrap();
        client_params.is_ca = IsCa::ExplicitNoCa;
        client_params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ClientAuth];
        client_params
            .subject_alt_names
            .push(rcgen::SanType::IpAddress("100.99.113.104".parse().unwrap()));
        let client_cert = client_params.signed_by(&client_key, &issuer).unwrap();
        let fingerprint = Sha256::digest(client_cert.der().as_ref()).into();
        let mut chain_pem = client_cert.pem().into_bytes();
        chain_pem.extend(ca_cert.pem().as_bytes());
        (
            chain_pem,
            client_key.serialize_pem(),
            ca_cert.pem().into_bytes(),
            fingerprint,
        )
    }

    #[test]
    fn validated_roundtrip_and_token_gate_over_tls() {
        let tmp = TempDir::new("roundtrip");
        let estate = build_estate(&tmp, "a", "Test Org A LLC");
        let addr = serve_estate(&estate);
        let mode = BrokerTlsClient::validate_from_store(&estate.store).unwrap();
        assert_eq!(mode.bundle_version(), Some(1));

        let ok = roundtrip(addr, &mode, TOKEN).unwrap();
        assert!(ok.starts_with("HTTP/1.1 200"), "{ok}");
        assert!(ok.ends_with("{\"ok\":true}"), "{ok}");

        // Token auth is unchanged and still required: a wrong
        // token is refused by the precheck over the TLS leg.
        // Oracle (#16583): the refusal must arrive intact on every
        // roundtrip — closing the TLS leg with the pipelined body
        // unread used to reset the connection and discard the 401
        // before the client could read it (intermittent
        // "Connection reset by peer" at this unwrap).
        for _ in 0..25 {
            let refused = roundtrip(addr, &mode, "wrong-token").unwrap();
            assert!(refused.starts_with("HTTP/1.1 401"), "{refused}");
        }
    }

    #[test]
    fn validated_tls_request_preserves_server_observed_transport_and_peer() {
        // Oracle: after the real rustls handshake, the request handler sees
        // TLS provenance and the loopback peer IP; an HTTP header cannot
        // manufacture either value.
        let tmp = TempDir::new("transport-metadata");
        let estate = build_estate(&tmp, "a", "Test Org A LLC");
        let (tx, rx) = std::sync::mpsc::channel();
        let addr = serve_estate_observing_transport(&estate, None, tx);
        let mode = BrokerTlsClient::validate_from_store(&estate.store).unwrap();

        let response = roundtrip(addr, &mode, TOKEN).unwrap();
        assert!(response.starts_with("HTTP/1.1 200"), "{response}");
        let (transport, version) = rx
            .recv_timeout(Duration::from_secs(5))
            .expect("handler observes the accepted request");
        assert_eq!(
            transport.kind,
            crate::uds_http::RequestTransportKind::TcpTls
        );
        assert_eq!(transport.peer_ip, Some("127.0.0.1".parse().unwrap()));
        assert_eq!(version.as_deref(), Some("1"));
    }

    #[test]
    fn phase2_optional_client_certificate_is_observed_but_token_remains_required() {
        // Oracle: a verified broker-client certificate appears in the
        // server-observed transport metadata; a valid token with an as-yet
        // unpaired certificate identity is accepted, while the same
        // certificate without the required token is refused.
        let tmp = TempDir::new("phase2-client-identity");
        let estate = build_estate(&tmp, "server", "Test Org A LLC");
        let (client_chain_pem, client_key, client_roots, expected_fingerprint) =
            client_identity_material();
        let client_leaf = CertificateDer::pem_slice_iter(&client_chain_pem)
            .next()
            .unwrap()
            .unwrap();
        assert!(super::server::is_broker_client_leaf(client_leaf.as_ref()));

        // Oracle: an otherwise clientAuth-capable certificate lacking the
        // broker profile's tailnet IP SAN is not recorded as broker-client.
        let generic_key = KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).unwrap();
        let mut generic_params =
            CertificateParams::new(vec!["generic-client.internal".into()]).unwrap();
        generic_params.is_ca = IsCa::ExplicitNoCa;
        generic_params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ClientAuth];
        let generic = generic_params.self_signed(&generic_key).unwrap();
        assert!(!super::server::is_broker_client_leaf(
            generic.der().as_ref()
        ));

        let (tx, rx) = std::sync::mpsc::channel();
        let addr = serve_estate_observing_transport(&estate, Some(&client_roots), tx);

        // Anonymous TLS stays accepted by the Phase 2 verifier; a client
        // leaf augments the bearer token rather than replacing it.
        let no_client_cert = BrokerTlsClient::validate_from_store(&estate.store).unwrap();
        let anonymous = roundtrip(addr, &no_client_cert, TOKEN).unwrap();
        assert!(anonymous.starts_with("HTTP/1.1 200"), "{anonymous}");
        let (anonymous_transport, _) = rx
            .recv_timeout(Duration::from_secs(5))
            .expect("handler observes the anonymous TLS request");
        assert_eq!(anonymous_transport.client_cert_fingerprint, None);

        let config = BrokerTlsClient::validate_from_store_with_client_identity(
            &estate.store,
            BrokerTlsLeg::QueueBroker,
            &client_chain_pem,
            client_key.as_bytes(),
        )
        .unwrap();

        let accepted = roundtrip(addr, &config, TOKEN).unwrap();
        assert!(accepted.starts_with("HTTP/1.1 200"), "{accepted}");
        let (transport, _) = rx
            .recv_timeout(Duration::from_secs(5))
            .expect("authorized TLS handler observes the request");
        assert_eq!(
            transport.client_cert_fingerprint,
            Some(expected_fingerprint)
        );

        let cert_sha256 = expected_fingerprint
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        let token_sha256 = Sha256::digest(TOKEN.as_bytes())
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        eprintln!(
            "BT6_SYNTHETIC_EVIDENCE broker=queue-broker-tls-client-test-adapter cert_sha256={cert_sha256} token_sha256={token_sha256} valid_token=200 invalid_token=401"
        );

        let refused = roundtrip(addr, &config, "wrong-token").unwrap();
        assert!(refused.starts_with("HTTP/1.1 401"), "{refused}");
    }

    #[test]
    fn break_glass_tls_request_does_not_present_a_bundle_version() {
        // Oracle: break-glass still uses TLS, but BrokerTlsClient does not
        // present a trust-bundle version because it skipped validation.
        let tmp = TempDir::new("breakglass-version");
        let estate = build_estate(&tmp, "a", "Test Org A LLC");
        let (tx, rx) = std::sync::mpsc::channel();
        let addr = serve_estate_observing_transport(&estate, None, tx);
        let mode = BrokerTlsClient::break_glass();
        assert_eq!(mode.bundle_version(), None);

        let response = roundtrip(addr, &mode, TOKEN).unwrap();
        assert!(response.starts_with("HTTP/1.1 200"), "{response}");
        let (transport, version) = rx
            .recv_timeout(Duration::from_secs(5))
            .expect("handler observes the accepted request");
        assert_eq!(
            transport.kind,
            crate::uds_http::RequestTransportKind::TcpTls
        );
        assert_eq!(version, None);
    }

    #[test]
    fn untrusted_broker_leaf_is_refused_fail_closed() {
        let tmp = TempDir::new("untrusted");
        let estate_a = build_estate(&tmp, "a", "Test Org A LLC");
        let estate_b = build_estate(&tmp, "b", "Test Org B LLC");
        let addr = serve_estate(&estate_a);
        // The client trusts estate B's roots only; the broker
        // presents estate A's leaf.
        let mode = BrokerTlsClient::validate_from_store(&estate_b.store).unwrap();
        let err = roundtrip(addr, &mode, TOKEN).unwrap_err();
        assert!(
            err.contains("TLS validation failed") && err.contains("fail closed"),
            "{err}"
        );
    }

    #[test]
    fn break_glass_connects_without_validation() {
        let tmp = TempDir::new("breakglass");
        let estate = build_estate(&tmp, "a", "Test Org A LLC");
        let addr = serve_estate(&estate);
        let mode = BrokerTlsClient::break_glass();
        let ok = roundtrip(addr, &mode, TOKEN).unwrap();
        assert!(ok.starts_with("HTTP/1.1 200"), "{ok}");
    }

    #[test]
    fn plaintext_client_still_accepted_on_tls_configured_leg() {
        // Rule M2: the Phase 0 accept path remains in the
        // binary — a pre-TLS client keeps working on the same
        // port while capable clients take the verified path.
        let tmp = TempDir::new("dual");
        let estate = build_estate(&tmp, "a", "Test Org A LLC");
        let (tx, rx) = std::sync::mpsc::channel();
        let addr = serve_estate_observing_transport(&estate, None, tx);
        let mut stream = TcpStream::connect(addr).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(30)))
            .unwrap();
        stream
            .write_all(
                format!(
                    "POST /healthz HTTP/1.1\r\nHost: {addr}\r\nX-Agent-Token: {TOKEN}\r\n\
                     X-Fleet-Trust-Bundle-Version: 99\r\n\
                     Content-Length: 2\r\nConnection: close\r\n\r\n{{}}"
                )
                .as_bytes(),
            )
            .unwrap();
        let mut raw = String::new();
        stream.read_to_string(&mut raw).unwrap();
        assert!(raw.starts_with("HTTP/1.1 200"), "{raw}");
        let (transport, version) = rx
            .recv_timeout(Duration::from_secs(5))
            .expect("handler observes the accepted request");
        assert_eq!(
            transport.kind,
            crate::uds_http::RequestTransportKind::TcpPlain
        );
        assert_eq!(version.as_deref(), Some("99"));
    }

    #[test]
    fn validating_client_refuses_a_plaintext_broker() {
        // Fail closed cuts both ways: a client configured with
        // a trust store never silently talks plaintext to a
        // broker that has not enabled TLS.
        let tmp = TempDir::new("plainbroker");
        let estate = build_estate(&tmp, "a", "Test Org A LLC");
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            tcp_http::serve(listener, |_| None, |_| (200, b"{}".to_vec()));
        });
        let mode = BrokerTlsClient::validate_from_store(&estate.store).unwrap();
        let err = roundtrip(addr, &mode, TOKEN).unwrap_err();
        assert!(err.contains("TLS validation failed"), "{err}");
    }

    #[test]
    fn anchors_come_from_the_activated_bundle_only() {
        // A store whose bundle was staged but never
        // acknowledged/activated has no active anchors:
        // validation cannot be built from it (BT-2's rule that
        // rollover never activates without acknowledgements).
        let tmp = TempDir::new("staged");
        let estate = build_estate(&tmp, "a", "Test Org A LLC");
        let staged_store = tmp.path().join("staged-store");
        stage_bundle(&staged_store, &estate.bundle_dir).unwrap();
        let Err(err) = BrokerTlsClient::validate_from_store(&staged_store) else {
            panic!("a staged-only store must not yield a validating client");
        };
        assert!(err.contains("trust store"), "{err}");
    }
}
