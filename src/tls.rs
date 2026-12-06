use ring::rand::SystemRandom;
use ring::signature::{Ed25519KeyPair, KeyPair};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
use rustls::{ClientConfig, DigitallySignedStruct, ServerConfig, SignatureScheme};
use std::sync::Arc;

#[derive(Debug)]
struct AcceptAnyLanCert;

impl ServerCertVerifier for AcceptAnyLanCert {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn verify_tls13_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        vec![
            SignatureScheme::ED25519,
            SignatureScheme::ECDSA_NISTP256_SHA256,
            SignatureScheme::ECDSA_NISTP384_SHA384,
            SignatureScheme::RSA_PSS_SHA256,
            SignatureScheme::RSA_PSS_SHA384,
            SignatureScheme::RSA_PSS_SHA512,
            SignatureScheme::RSA_PKCS1_SHA256,
            SignatureScheme::RSA_PKCS1_SHA384,
            SignatureScheme::RSA_PKCS1_SHA512,
        ]
    }
}

fn der_len(len: usize) -> Vec<u8> {
    if len < 128 {
        vec![len as u8]
    } else if len <= 0xFF {
        vec![0x81, len as u8]
    } else {
        vec![0x82, (len >> 8) as u8, (len & 0xFF) as u8]
    }
}

fn der_tlv(tag: u8, content: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(2 + content.len());
    out.push(tag);
    out.extend_from_slice(&der_len(content.len()));
    out.extend_from_slice(content);
    out
}

fn der_seq(items: &[&[u8]]) -> Vec<u8> {
    let mut body = Vec::new();
    for item in items {
        body.extend_from_slice(item);
    }
    der_tlv(0x30, &body)
}

fn der_set(items: &[&[u8]]) -> Vec<u8> {
    let mut body = Vec::new();
    for item in items {
        body.extend_from_slice(item);
    }
    der_tlv(0x31, &body)
}

/// Build a self-signed X.509 v3 Ed25519 certificate in DER format.
fn generate_self_signed_ed25519() -> Result<(CertificateDer<'static>, PrivateKeyDer<'static>), String> {
    let rng = SystemRandom::new();
    let pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng).map_err(|e| format!("Keygen failed: {e}"))?;
    let key_pair =
        Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).map_err(|e| format!("Key parse failed: {e}"))?;

    // OID 1.3.101.112 (Ed25519)
    let ed25519_alg = der_seq(&[&[0x06, 0x03, 0x2B, 0x65, 0x70]]);
    // Version v3: [0] EXPLICIT INTEGER 2
    let version = der_tlv(0xA0, &[0x02, 0x01, 0x02]);
    // Serial number
    let serial = [0x02, 0x04, 0x4A, 0x41, 0x58, 0x01];
    // Issuer & Subject: CN=Jax Send (OID 2.5.4.3 = 06 03 55 04 03)
    let cn_attr = der_seq(&[&[0x06, 0x03, 0x55, 0x04, 0x03], &der_tlv(0x0C, b"Jax Send")]);
    let name = der_seq(&[&der_set(&[&cn_attr])]);
    // Validity: 2024-01-01 to 2035-01-01 (UTCTime)
    let not_before = der_tlv(0x17, b"240101000000Z");
    let not_after = der_tlv(0x17, b"350101000000Z");
    let validity = der_seq(&[&not_before, &not_after]);
    // SubjectPublicKeyInfo: BIT STRING (0 unused bits + 32-byte Ed25519 pubkey)
    let mut pub_bits = Vec::with_capacity(33);
    pub_bits.push(0x00);
    pub_bits.extend_from_slice(key_pair.public_key().as_ref());
    let spki = der_seq(&[&ed25519_alg, &der_tlv(0x03, &pub_bits)]);

    let tbs_cert = der_seq(&[
        &version,
        &serial,
        &ed25519_alg,
        &name,
        &validity,
        &name,
        &spki,
    ]);

    let sig = key_pair.sign(&tbs_cert);
    let mut sig_bits = Vec::with_capacity(1 + sig.as_ref().len());
    sig_bits.push(0x00);
    sig_bits.extend_from_slice(sig.as_ref());

    let cert_der = der_seq(&[&tbs_cert, &ed25519_alg, &der_tlv(0x03, &sig_bits)]);
    let key_der = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(pkcs8.as_ref().to_vec()));
    Ok((CertificateDer::from(cert_der), key_der))
}

pub fn build_tls_configs() -> Result<(Arc<ServerConfig>, Arc<ClientConfig>), String> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let (cert, key) = generate_self_signed_ed25519()?;

    let server_cfg = ServerConfig::builder_with_provider(provider.clone())
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?
        .with_no_client_auth()
        .with_single_cert(vec![cert], key)
        .map_err(|e| e.to_string())?;

    let client_cfg = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(AcceptAnyLanCert))
        .with_no_client_auth();

    Ok((Arc::new(server_cfg), Arc::new(client_cfg)))
}
