use crate::error::{LandropError, Result};
use rcgen::{CertificateParams, DnType, KeyPair, SanType};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
#[allow(deprecated)]
fn ring_crypto_provider() -> Arc<CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}
use rustls::crypto::{verify_tls12_signature, verify_tls13_signature, CryptoProvider};
use rustls::{ClientConfig, DigitallySignedStruct, ServerConfig, SignatureScheme};
use rustls_pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
use sha2::{Digest, Sha256};
use std::net::IpAddr;
use std::sync::{Arc, Mutex};

/// Holds an ephemeral self-signed TLS certificate & private key generated in memory.
#[derive(Clone)]
pub struct EphemeralTlsIdentity {
    pub cert_der: Vec<u8>,
    pub key_der: Vec<u8>,
    pub fingerprint: String,
    pub server_config: Arc<ServerConfig>,
}

impl std::fmt::Debug for EphemeralTlsIdentity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EphemeralTlsIdentity")
            .field("fingerprint", &self.fingerprint)
            .finish()
    }
}

impl EphemeralTlsIdentity {
    pub fn generate(alias: &str, local_ip: Option<IpAddr>) -> Result<Self> {
        let mut params = CertificateParams::new(vec!["localhost".to_string()])
            .map_err(|e| LandropError::Security(format!("rcgen params failed: {}", e)))?;
        params
            .distinguished_name
            .push(DnType::CommonName, format!("LANDrop-{}", alias));
        params
            .subject_alt_names
            .push(SanType::IpAddress(IpAddr::V4(std::net::Ipv4Addr::LOCALHOST)));
        if let Some(ip) = local_ip {
            params.subject_alt_names.push(SanType::IpAddress(ip));
        }

        let key_pair = KeyPair::generate()
            .map_err(|e| LandropError::Security(format!("ECDSA keygen failed: {}", e)))?;
        let cert = params
            .self_signed(&key_pair)
            .map_err(|e| LandropError::Security(format!("Self-signed cert failed: {}", e)))?;

        let cert_der = cert.der().to_vec();
        let key_der = key_pair.serialize_der();
        let fingerprint = cert_sha256_hex(&cert_der);

        let provider = ring_crypto_provider();
        let mut server_config = ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(|e| LandropError::Security(format!("TLS protocol version error: {}", e)))?
            .with_no_client_auth()
            .with_single_cert(
                vec![CertificateDer::from(cert_der.clone())],
                PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key_der.clone())),
            )
            .map_err(|e| LandropError::Security(format!("TLS server config error: {}", e)))?;

        server_config.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];

        Ok(Self {
            cert_der,
            key_der,
            fingerprint,
            server_config: Arc::new(server_config),
        })
    }
}

pub fn cert_sha256_hex(cert_der: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(cert_der);
    hex::encode(hasher.finalize())
}

/// Computes a deterministic 6-digit Short Authentication String (SAS) bound to both peers'
/// ephemeral TLS certificate fingerprints and the unique transfer ID.
/// Displayed identically on sender and receiver during the handshake so users can spot MITM.
pub fn compute_verification_code(fp_a: &str, fp_b: &str, transfer_id: &str) -> String {
    let (first, second) = if fp_a <= fp_b {
        (fp_a, fp_b)
    } else {
        (fp_b, fp_a)
    };
    let mut hasher = Sha256::new();
    hasher.update(b"LANDROP-SAS-V1:");
    hasher.update(first.as_bytes());
    hasher.update(b":");
    hasher.update(second.as_bytes());
    hasher.update(b":");
    hasher.update(transfer_id.as_bytes());
    let digest = hasher.finalize();
    let num = u32::from_be_bytes([digest[0], digest[1], digest[2], digest[3]]) % 1_000_000;
    format!("{:03} {:03}", num / 1000, num % 1000)
}

/// Custom TLS verifier for ephemeral LAN self-signed certificates.
/// - Verifies cryptographic handshake signatures via `ring`.
/// - If `expected_fingerprint` is present (from discovery, QR, or pinned session), strictly
///   enforces that the peer certificate matches it.
/// - Records the observed peer certificate SHA-256 fingerprint into `observed_fingerprint`.
#[derive(Debug)]
struct EphemeralPeerVerifier {
    expected_fingerprint: Option<String>,
    observed_fingerprint: Arc<Mutex<Option<String>>>,
    provider: Arc<CryptoProvider>,
}

impl ServerCertVerifier for EphemeralPeerVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> std::result::Result<ServerCertVerified, rustls::Error> {
        let actual_fp = cert_sha256_hex(end_entity.as_ref());
        if let Some(expected) = &self.expected_fingerprint {
            if !actual_fp.eq_ignore_ascii_case(expected) {
                return Err(rustls::Error::General(format!(
                    "TLS certificate fingerprint mismatch: expected {}, observed {}",
                    expected, actual_fp
                )));
            }
        }
        if let Ok(mut guard) = self.observed_fingerprint.lock() {
            *guard = Some(actual_fp);
        }
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls12_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}

/// Builds a TLS client config supporting HTTP/2 ALPN and optional certificate fingerprint pinning.
/// Returns both the `ClientConfig` and a handle that captures the observed peer cert fingerprint.
pub fn build_tls_client_config(
    expected_fingerprint: Option<String>,
) -> Result<(Arc<ClientConfig>, Arc<Mutex<Option<String>>>)> {
    let provider = ring_crypto_provider();
    let observed = Arc::new(Mutex::new(None));
    let verifier = Arc::new(EphemeralPeerVerifier {
        expected_fingerprint,
        observed_fingerprint: observed.clone(),
        provider: provider.clone(),
    });

    let mut cfg = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| LandropError::Security(format!("TLS client config error: {}", e)))?
        .dangerous()
        .with_custom_certificate_verifier(verifier)
        .with_no_client_auth();

    cfg.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
    Ok((Arc::new(cfg), observed))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sas_code_is_symmetric_and_six_digits() {
        let c1 = compute_verification_code("aaaa1111", "bbbb2222", "tx-123");
        let c2 = compute_verification_code("bbbb2222", "aaaa1111", "tx-123");
        assert_eq!(c1, c2);
        assert_eq!(c1.len(), 7); // "NNN NNN"
        let c3 = compute_verification_code("aaaa1111", "cccc3333", "tx-123");
        assert_ne!(c1, c3);
    }

    #[test]
    fn generates_valid_ephemeral_identity() {
        let id = EphemeralTlsIdentity::generate("TestBox", None).unwrap();
        assert_eq!(id.fingerprint.len(), 64);
        assert!(!id.cert_der.is_empty());
    }
}
