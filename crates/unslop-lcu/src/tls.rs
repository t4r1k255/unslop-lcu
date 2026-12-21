//! Loopback-only self-signed TLS configuration for LCU REST & WAMP WebSocket.
//!
//! Security boundary: self-signed certificate acceptance is STRICTLY scoped to
//! `127.0.0.1` and `localhost` on the dedicated LCU clients. It is never
//! enabled globally or reused for external HTTPS requests (such as Data Dragon).

use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream};
use std::sync::{Arc, Once};
use std::time::Duration;

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, Error as RustlsError, SignatureScheme};
use thiserror::Error;
use tungstenite::client::IntoClientRequest;
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Connector, WebSocket};
use unslop_proto::LockfileInfo;

static CRYPTO_INIT: Once = Once::new();

/// Errors produced by loopback TLS validation or connection setup.
#[derive(Debug, Error)]
pub enum TlsError {
    #[error("refusing non-loopback host for LCU TLS: {0}")]
    NonLoopbackHost(String),
    #[error("invalid URL for LCU TLS: {0}")]
    InvalidUrl(String),
    #[error("TCP connection failed: {0}")]
    Io(#[from] std::io::Error),
    #[error("HTTP request build failed: {0}")]
    Http(#[from] http::Error),
    #[error("WebSocket TLS handshake failed: {0}")]
    WebSocket(String),
}

/// Returns `true` strictly for `127.0.0.1` or `localhost` (case-insensitive).
pub fn is_loopback_host(host: &str) -> bool {
    let trimmed = host.trim();
    trimmed == "127.0.0.1" || trimmed.eq_ignore_ascii_case("localhost")
}

/// Asserts that `host` is strictly `127.0.0.1` or `localhost`.
pub fn ensure_loopback_host(host: &str) -> Result<(), TlsError> {
    if is_loopback_host(host) {
        Ok(())
    } else {
        Err(TlsError::NonLoopbackHost(host.to_string()))
    }
}

/// Extracts the host portion of an `https://` or `wss://` URL and asserts it
/// is strictly `127.0.0.1` or `localhost`.
pub fn ensure_loopback_url(url: &str) -> Result<(), TlsError> {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("wss://"))
        .or_else(|| url.strip_prefix("http://"))
        .or_else(|| url.strip_prefix("ws://"))
        .ok_or_else(|| TlsError::InvalidUrl(url.to_string()))?;

    let authority = rest.split('/').next().unwrap_or(rest);
    let authority = authority.split('?').next().unwrap_or(authority);
    let host_port = authority
        .rsplit_once('@')
        .map(|(_, hp)| hp)
        .unwrap_or(authority);

    let host = if host_port.starts_with('[') {
        // IPv6 literal — not in our strict `127.0.0.1` / `localhost` allowlist.
        return Err(TlsError::NonLoopbackHost(host_port.to_string()));
    } else {
        host_port
            .split_once(':')
            .map(|(h, _)| h)
            .unwrap_or(host_port)
    };

    ensure_loopback_host(host)
}

/// Install the `ring` crypto provider for `rustls` once per process.
pub fn install_crypto_provider() {
    CRYPTO_INIT.call_once(|| {
        let _ = rustls::crypto::ring::default_provider().install_default();
    });
}

/// Verify that a `rustls::pki_types::ServerName` refers strictly to loopback
/// `127.0.0.1` or `localhost`.
fn is_loopback_server_name(server_name: &ServerName<'_>) -> bool {
    match server_name {
        ServerName::DnsName(dns) => dns.as_ref().eq_ignore_ascii_case("localhost"),
        ServerName::IpAddress(ip) => {
            let addr: IpAddr = (*ip).into();
            addr == IpAddr::V4(Ipv4Addr::LOCALHOST)
        }
        _ => false,
    }
}

/// Custom `rustls` verifier that accepts self-signed LCU certificates ONLY
/// when the TLS `ServerName` is strictly `127.0.0.1` or `localhost`.
#[derive(Debug)]
struct LoopbackCertVerifier;

impl ServerCertVerifier for LoopbackCertVerifier {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, RustlsError> {
        if !is_loopback_server_name(server_name) {
            return Err(RustlsError::General(format!(
                "refusing self-signed certificate for non-loopback server: {server_name:?}"
            )));
        }
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, RustlsError> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn verify_tls13_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, RustlsError> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        rustls::crypto::ring::default_provider()
            .signature_verification_algorithms
            .supported_schemes()
    }
}

/// Build a persistent keep-alive `ureq::Agent` strictly scoped to the loopback
/// LCU REST client.
pub fn build_loopback_agent() -> ureq::Agent {
    install_crypto_provider();
    let tls_config = ureq::tls::TlsConfig::builder()
        .disable_verification(true)
        .build();
    ureq::Agent::config_builder()
        .tls_config(tls_config)
        .proxy(None)
        .max_redirects(0)
        .timeout_connect(Some(Duration::from_secs(3)))
        .timeout_global(Some(Duration::from_secs(5)))
        .http_status_as_error(false)
        .build()
        .into()
}

/// Build a `rustls::ClientConfig` with our loopback-only `ServerCertVerifier`
/// backed explicitly by the `ring` crypto provider.
pub fn build_loopback_rustls_config() -> Arc<rustls::ClientConfig> {
    install_crypto_provider();
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .expect("safe default TLS versions")
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(LoopbackCertVerifier))
        .with_no_client_auth();
    Arc::new(config)
}

/// Open a TLS WAMP WebSocket connection strictly to `wss://127.0.0.1:<port>/`
/// with HTTP Basic Auth (`riot:<token>`).
pub fn connect_loopback_ws(
    lockfile: &LockfileInfo,
) -> Result<
    (
        WebSocket<MaybeTlsStream<TcpStream>>,
        tungstenite::handshake::client::Response,
    ),
    TlsError,
> {
    let url = lockfile.base_wss_url();
    ensure_loopback_url(&url)?;

    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, lockfile.port));
    let tcp = TcpStream::connect_timeout(&addr, Duration::from_secs(3))?;
    tcp.set_nodelay(true)?;
    // Short read timeout so the listener thread can react promptly to shutdown
    // or lockfile-override signals.
    tcp.set_read_timeout(Some(Duration::from_millis(250)))?;
    tcp.set_write_timeout(Some(Duration::from_secs(3)))?;

    let mut request = url
        .into_client_request()
        .map_err(|e| TlsError::WebSocket(e.to_string()))?;
    let auth_value = http::HeaderValue::from_str(&lockfile.basic_auth_header())
        .map_err(|e| TlsError::InvalidUrl(format!("invalid auth header: {e}")))?;
    request
        .headers_mut()
        .insert(http::header::AUTHORIZATION, auth_value);

    let tls_config = build_loopback_rustls_config();
    tungstenite::client_tls_with_config(request, tcp, None, Some(Connector::Rustls(tls_config)))
        .map_err(|e| TlsError::WebSocket(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustls::pki_types::DnsName;

    #[test]
    fn loopback_host_allowlist_is_strict() {
        assert!(is_loopback_host("127.0.0.1"));
        assert!(is_loopback_host("localhost"));
        assert!(is_loopback_host("LOCALHOST"));

        assert!(!is_loopback_host("127.0.0.2"));
        assert!(!is_loopback_host("0.0.0.0"));
        assert!(!is_loopback_host("192.168.1.1"));
        assert!(!is_loopback_host("ddragon.leagueoflegends.com"));
        assert!(!is_loopback_host("evil-localhost.com"));
    }

    #[test]
    fn loopback_url_guard_accepts_only_loopback() {
        assert!(ensure_loopback_url("https://127.0.0.1:2999/lol-login/v1/session").is_ok());
        assert!(ensure_loopback_url("wss://localhost:2999/").is_ok());
        assert!(ensure_loopback_url("https://LOCALHOST:8443/riotclient/launch-ux").is_ok());

        assert!(ensure_loopback_url("https://example.com:443/").is_err());
        assert!(ensure_loopback_url("wss://10.0.0.1:2999/").is_err());
        assert!(ensure_loopback_url("https://[::1]:2999/").is_err());
        assert!(ensure_loopback_url("ftp://127.0.0.1:21/").is_err());
    }

    #[test]
    fn verifier_rejects_non_loopback_server_name() {
        let verifier = LoopbackCertVerifier;
        let dummy_cert = CertificateDer::from(vec![0u8; 4]);
        let now = UnixTime::now();

        let localhost = ServerName::DnsName(DnsName::try_from("localhost").unwrap());
        assert!(verifier
            .verify_server_cert(&dummy_cert, &[], &localhost, &[], now)
            .is_ok());

        let ipv4_loopback = ServerName::IpAddress(Ipv4Addr::LOCALHOST.into());
        assert!(verifier
            .verify_server_cert(&dummy_cert, &[], &ipv4_loopback, &[], now)
            .is_ok());

        let external = ServerName::DnsName(DnsName::try_from("example.com").unwrap());
        assert!(verifier
            .verify_server_cert(&dummy_cert, &[], &external, &[], now)
            .is_err());

        let non_loopback_ip = ServerName::IpAddress(Ipv4Addr::new(192, 168, 0, 1).into());
        assert!(verifier
            .verify_server_cert(&dummy_cert, &[], &non_loopback_ip, &[], now)
            .is_err());
    }

    #[test]
    fn builders_initialize_without_panic() {
        let _agent = build_loopback_agent();
        let _cfg = build_loopback_rustls_config();
    }
}
