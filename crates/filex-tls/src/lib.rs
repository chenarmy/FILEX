use std::{
    net::IpAddr,
    sync::{Arc, Mutex},
    time::Duration,
};

use base64::{Engine as _, engine::general_purpose::STANDARD_NO_PAD};
use rustls::{
    ClientConfig, DigitallySignedStruct, Error as RustlsError, SignatureScheme,
    client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    crypto::{CryptoProvider, verify_tls12_signature, verify_tls13_signature},
};
use rustls_pki_types::{CertificateDer, ServerName, UnixTime};
use sha2::{Digest, Sha256};
use thiserror::Error;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio_rustls::{TlsConnector, client::TlsStream};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PresentedTlsCertificate {
    pub fingerprint_sha256: String,
    pub algorithm: String,
    pub subject: Option<String>,
    pub not_after: Option<String>,
}

#[derive(Debug, Error)]
pub enum TlsTrustError {
    #[error("TLS handshake timed out")]
    Timeout,
    #[error("server did not present a TLS certificate")]
    CertificateMissing,
    #[error("server TLS certificate fingerprint did not match expected pinned fingerprint")]
    CertificateMismatch,
    #[error("invalid TLS server name")]
    InvalidServerName,
    #[error("TLS handshake failed: {0}")]
    Handshake(String),
}

pub fn fingerprint_der_sha256(der: &[u8]) -> String {
    let digest = Sha256::digest(der);
    format!("SHA256:{}", STANDARD_NO_PAD.encode(digest))
}

pub fn inspect_certificate_der(der: &[u8]) -> PresentedTlsCertificate {
    let fingerprint_sha256 = fingerprint_der_sha256(der);
    let (algorithm, subject, not_after) = parse_minimal_x509_metadata(der);
    PresentedTlsCertificate {
        fingerprint_sha256,
        algorithm,
        subject,
        not_after,
    }
}

#[derive(Debug)]
struct PinningCertVerifier {
    expected_fingerprint: Option<String>,
    presented: Arc<Mutex<Option<PresentedTlsCertificate>>>,
    provider: Arc<CryptoProvider>,
}

impl ServerCertVerifier for PinningCertVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, RustlsError> {
        let info = inspect_certificate_der(end_entity.as_ref());
        let matched = self
            .expected_fingerprint
            .as_deref()
            .is_none_or(|expected| expected == info.fingerprint_sha256);
        if let Ok(mut slot) = self.presented.lock() {
            *slot = Some(info);
        }
        if matched {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(RustlsError::General(
                "pinned_certificate_mismatch".to_owned(),
            ))
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, RustlsError> {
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
    ) -> Result<HandshakeSignatureValid, RustlsError> {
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

fn server_name_for_host(host: &str) -> Result<ServerName<'static>, TlsTrustError> {
    let trimmed = host.trim().trim_start_matches('[').trim_end_matches(']');
    if let Ok(ip) = trimmed.parse::<IpAddr>() {
        return Ok(ServerName::IpAddress(ip.into()));
    }
    ServerName::try_from(trimmed.to_owned()).map_err(|_| TlsTrustError::InvalidServerName)
}

pub async fn upgrade_tls_with_pin<S>(
    stream: S,
    host: &str,
    expected_fingerprint: Option<&str>,
    timeout: Duration,
) -> Result<(TlsStream<S>, PresentedTlsCertificate), TlsTrustError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let presented = Arc::new(Mutex::new(None));
    let verifier = Arc::new(PinningCertVerifier {
        expected_fingerprint: expected_fingerprint.map(ToOwned::to_owned),
        presented: presented.clone(),
        provider: provider.clone(),
    });
    let config = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|error| TlsTrustError::Handshake(error.to_string()))?
        .dangerous()
        .with_custom_certificate_verifier(verifier)
        .with_no_client_auth();
    let connector = TlsConnector::from(Arc::new(config));
    let server_name = server_name_for_host(host)?;

    let tls_stream =
        match tokio::time::timeout(timeout, connector.connect(server_name, stream)).await {
            Ok(Ok(stream)) => stream,
            Ok(Err(error)) => {
                if let Some(expected) = expected_fingerprint
                    && presented
                        .lock()
                        .ok()
                        .and_then(|slot| slot.clone())
                        .is_some_and(|cert| cert.fingerprint_sha256 != expected)
                {
                    return Err(TlsTrustError::CertificateMismatch);
                }
                return Err(TlsTrustError::Handshake(error.to_string()));
            }
            Err(_) => return Err(TlsTrustError::Timeout),
        };

    let cert = presented
        .lock()
        .ok()
        .and_then(|slot| slot.clone())
        .ok_or(TlsTrustError::CertificateMissing)?;
    Ok((tls_stream, cert))
}

fn read_der_tlv(input: &[u8]) -> Option<(u8, &[u8], &[u8])> {
    let &tag = input.first()?;
    let &first_len = input.get(1)?;
    let (len, header_len) = if first_len & 0x80 == 0 {
        (usize::from(first_len), 2_usize)
    } else {
        let count = usize::from(first_len & 0x7f);
        if count == 0 || count > 4 || input.len() < 2 + count {
            return None;
        }
        let mut len = 0_usize;
        for &byte in &input[2..2 + count] {
            len = (len << 8) | usize::from(byte);
        }
        (len, 2 + count)
    };
    let end = header_len.checked_add(len)?;
    if end > input.len() {
        return None;
    }
    Some((tag, &input[header_len..end], &input[end..]))
}

fn parse_minimal_x509_metadata(der: &[u8]) -> (String, Option<String>, Option<String>) {
    let default_alg = "x509-sha256".to_owned();
    let Some((0x30, cert_seq, _)) = read_der_tlv(der) else {
        return (default_alg, None, None);
    };
    let Some((0x30, tbs, _)) = read_der_tlv(cert_seq) else {
        return (default_alg, None, None);
    };
    let mut cursor = tbs;
    // Optional explicit [0] version
    if let Some((0xa0, _, rest)) = read_der_tlv(cursor) {
        cursor = rest;
    }
    // serialNumber
    let Some((_, _, rest)) = read_der_tlv(cursor) else {
        return (default_alg, None, None);
    };
    cursor = rest;
    // signature AlgorithmIdentifier
    let Some((_, _, rest)) = read_der_tlv(cursor) else {
        return (default_alg, None, None);
    };
    cursor = rest;
    // issuer Name
    let Some((_, _, rest)) = read_der_tlv(cursor) else {
        return (default_alg, None, None);
    };
    cursor = rest;
    // validity SEQUENCE { notBefore, notAfter }
    let Some((0x30, validity_seq, rest)) = read_der_tlv(cursor) else {
        return (default_alg, None, None);
    };
    cursor = rest;
    let not_after = read_der_tlv(validity_seq)
        .and_then(|(_, _, after_before)| read_der_tlv(after_before))
        .and_then(|(tag, val, _)| parse_asn1_time(tag, val));

    // subject Name
    let Some((0x30, subject_seq, rest)) = read_der_tlv(cursor) else {
        return (default_alg, None, not_after);
    };
    cursor = rest;
    let subject = extract_common_name(subject_seq);

    // subjectPublicKeyInfo SEQUENCE { algorithm SEQUENCE { oid }, ... }
    let algorithm = read_der_tlv(cursor)
        .filter(|(tag, _, _)| *tag == 0x30)
        .and_then(|(_, spki, _)| read_der_tlv(spki))
        .filter(|(tag, _, _)| *tag == 0x30)
        .and_then(|(_, alg_seq, _)| read_der_tlv(alg_seq))
        .filter(|(tag, _, _)| *tag == 0x06)
        .map(|(_, oid, _)| map_key_oid(oid))
        .unwrap_or(default_alg);

    (algorithm, subject, not_after)
}

fn parse_asn1_time(tag: u8, bytes: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(bytes).ok()?;
    match tag {
        // UTCTime: YYMMDDHHMMSSZ
        0x17 if text.len() >= 13 => {
            let yy: u16 = text[0..2].parse().ok()?;
            let year = if yy >= 50 { 1900 + yy } else { 2000 + yy };
            Some(format!(
                "{year:04}-{}-{}T{}:{}:{}Z",
                &text[2..4],
                &text[4..6],
                &text[6..8],
                &text[8..10],
                &text[10..12]
            ))
        }
        // GeneralizedTime: YYYYMMDDHHMMSSZ
        0x18 if text.len() >= 15 => Some(format!(
            "{}-{}-{}T{}:{}:{}Z",
            &text[0..4],
            &text[4..6],
            &text[6..8],
            &text[8..10],
            &text[10..12],
            &text[12..14]
        )),
        _ => None,
    }
}

fn extract_common_name(mut seq: &[u8]) -> Option<String> {
    const OID_CN: &[u8] = &[0x55, 0x04, 0x03];
    while let Some((tag, set_body, rest)) = read_der_tlv(seq) {
        seq = rest;
        if tag != 0x31 {
            continue;
        }
        let mut set_cursor = set_body;
        while let Some((seq_tag, atv, set_rest)) = read_der_tlv(set_cursor) {
            set_cursor = set_rest;
            if seq_tag != 0x30 {
                continue;
            }
            if let Some((0x06, oid, val_rest)) = read_der_tlv(atv)
                && oid == OID_CN
                && let Some((_, val_bytes, _)) = read_der_tlv(val_rest)
                && let Ok(cn) = std::str::from_utf8(val_bytes)
            {
                let trimmed = cn.trim();
                if !trimmed.is_empty() && trimmed.len() <= 253 {
                    return Some(trimmed.to_owned());
                }
            }
        }
    }
    None
}

fn map_key_oid(oid: &[u8]) -> String {
    match oid {
        [0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x01] => "x509-rsa".to_owned(),
        [0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01] => "x509-ecdsa".to_owned(),
        [0x2b, 0x65, 0x70] => "x509-ed25519".to_owned(),
        _ => "x509-sha256".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::{fingerprint_der_sha256, inspect_certificate_der};

    #[test]
    fn computes_ssh_compatible_sha256_fingerprint_format() {
        let fp = fingerprint_der_sha256(b"example-der-cert");
        assert!(fp.starts_with("SHA256:"));
        assert_eq!(fp.len(), "SHA256:".len() + 43);
        let inspected = inspect_certificate_der(b"example-der-cert");
        assert_eq!(inspected.fingerprint_sha256, fp);
        assert_eq!(inspected.algorithm, "x509-sha256");
    }
}
