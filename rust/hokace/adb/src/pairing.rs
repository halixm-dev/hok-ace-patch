//! ADB wireless debugging pairing client over TLS 1.3 + SPAKE2 + AES-128-GCM.

use crate::cipher::CipherError;
use crate::cipher::PairingCipher;
use crate::key::AdbKey;
use crate::spake2::ADB_PAIR_CLIENT_NAME;
use crate::spake2::ADB_PAIR_SERVER_NAME;
use crate::spake2::Role;
use crate::spake2::Spake2;
use crate::spake2::Spake2Error;
use crate::tls;
use std::io;
use std::time::Duration;
use thiserror::Error;

const HEADER_VERSION: u8 = 1;
const PACKET_SPAKE2_MSG: u8 = 0;
const PACKET_PEER_INFO: u8 = 1;
const HEADER_BYTES: usize = 6;
const PEER_INFO_BYTES: usize = 8192;
const MAX_PAYLOAD: usize = PEER_INFO_BYTES * 2;
const EXPORTED_LABEL: &[u8] = b"adb-label\0";
const EXPORTED_BYTES: usize = 64;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const IO_TIMEOUT: Duration = Duration::from_secs(15);

/// Errors returned by [`AdbPairingClient::pair`].
#[must_use]
#[derive(Debug, Error)]
pub enum PairingError {
    /// The six-digit pairing code did not match the one shown on the device.
    #[error("wrong wireless debugging pairing code")]
    WrongPairingCode,
    #[error("I/O error: {0}")]
    Io(#[from] io::Error),
    #[error("TLS error: {0}")]
    Tls(#[from] rustls::Error),
    #[error("SPAKE2 error: {0}")]
    Spake2(#[from] Spake2Error),
    #[error("cipher error: {0}")]
    Cipher(#[from] CipherError),
    #[error("ADB public key too long for pairing")]
    PublicKeyTooLong,
    #[error("unexpected pairing header version {0}")]
    BadHeaderVersion(u8),
    #[error("unexpected pairing packet type {got}, expected {expected}")]
    UnexpectedPacketType { got: u8, expected: u8 },
    #[error("invalid pairing payload size {0}")]
    BadPayloadSize(usize),
    #[error("invalid peer info size {0}")]
    InvalidPeerInfoSize(usize),
}

/// Pairs once with `adbd` over wireless debugging so it trusts `key` on future connections.
pub struct AdbPairingClient<'client> {
    host: &'client str,
    port: u16,
    code: &'client str,
    key: &'client AdbKey,
}

impl<'client> AdbPairingClient<'client> {
    /// Creates a pairing client for `host:port` using `code` and `key`.
    #[must_use]
    pub fn new(
        host: &'client str,
        port: u16,
        code: &'client str,
        key: &'client AdbKey,
    ) -> Self {
        Self {
            host,
            port,
            code,
            key,
        }
    }

    /// Formats the 8192-byte peer info block (`ADB_RSA_PUB_KEY` type 0 + public key, zero-padded).
    pub fn peer_info(adb_public_key: &[u8]) -> Result<[u8; PEER_INFO_BYTES], PairingError> {
        if adb_public_key.len() >= PEER_INFO_BYTES {
            return Err(PairingError::PublicKeyTooLong);
        }
        let mut out = [0u8; PEER_INFO_BYTES];
        out[1..1 + adb_public_key.len()].copy_from_slice(adb_public_key);
        Ok(out)
    }

    /// Executes the TLS 1.3 + SPAKE2 + AES-128-GCM pairing exchange with `adbd`.
    pub fn pair(&self) -> Result<(), PairingError> {
        let tcp = tls::connect_tcp(self.host, self.port, CONNECT_TIMEOUT, IO_TIMEOUT)?;
        let mut tls = tls::connect_tls(tcp, self.host, self.key)?;

        let mut exported = [0u8; EXPORTED_BYTES];
        tls.conn
            .export_keying_material(&mut exported, EXPORTED_LABEL, None)?;

        let mut pairing_material = Vec::with_capacity(self.code.len() + EXPORTED_BYTES);
        pairing_material.extend_from_slice(self.code.as_bytes());
        pairing_material.extend_from_slice(&exported);

        let spake2 = Spake2::try_new(
            Role::Alice,
            ADB_PAIR_CLIENT_NAME,
            ADB_PAIR_SERVER_NAME,
            &pairing_material,
        )?;
        write_packet(&mut tls, PACKET_SPAKE2_MSG, spake2.message())?;
        let their_spake2 = read_packet(&mut tls, PACKET_SPAKE2_MSG)?;
        let material = spake2
            .process(&their_spake2)
            .map_err(|_| PairingError::WrongPairingCode)?;

        let mut cipher = PairingCipher::try_new(&material)?;
        let our_info = Self::peer_info(self.key.adb_public_key())?;
        let sealed_info = cipher.encrypt(&our_info)?;
        write_packet(&mut tls, PACKET_PEER_INFO, &sealed_info)?;

        let their_sealed = read_packet(&mut tls, PACKET_PEER_INFO)?;
        let their_info = cipher
            .decrypt(&their_sealed)
            .map_err(|_| PairingError::WrongPairingCode)?;
        if their_info.len() != PEER_INFO_BYTES {
            return Err(PairingError::InvalidPeerInfoSize(their_info.len()));
        }

        Ok(())
    }
}

fn write_packet(
    writer: &mut impl io::Write,
    packet_type: u8,
    payload: &[u8],
) -> Result<(), PairingError> {
    let mut header = [0u8; HEADER_BYTES];
    header[0] = HEADER_VERSION;
    header[1] = packet_type;
    header[2..6].copy_from_slice(&(payload.len() as u32).to_be_bytes());
    writer.write_all(&header)?;
    writer.write_all(payload)?;
    writer.flush()?;
    Ok(())
}

fn read_packet(reader: &mut impl io::Read, expected_type: u8) -> Result<Vec<u8>, PairingError> {
    let mut header = [0u8; HEADER_BYTES];
    reader.read_exact(&mut header)?;
    let version = header[0];
    let packet_type = header[1];
    let size = u32::from_be_bytes([header[2], header[3], header[4], header[5]]) as usize;
    if version != HEADER_VERSION {
        return Err(PairingError::BadHeaderVersion(version));
    }
    if packet_type != expected_type {
        return Err(PairingError::UnexpectedPacketType {
            got: packet_type,
            expected: expected_type,
        });
    }
    if size == 0 || size > MAX_PAYLOAD {
        return Err(PairingError::BadPayloadSize(size));
    }
    let mut payload = vec![0u8; size];
    reader.read_exact(&mut payload)?;
    Ok(payload)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustls::DigitallySignedStruct;
    use rustls::DistinguishedName;
    use rustls::ServerConfig;
    use rustls::ServerConnection;
    use rustls::SignatureScheme;
    use rustls::StreamOwned;
    use rustls::client::danger::HandshakeSignatureValid;
    use rustls::crypto::WebPkiSupportedAlgorithms;
    use rustls::server::danger::ClientCertVerified;
    use rustls::server::danger::ClientCertVerifier;
    use rustls_pki_types::CertificateDer;
    use rustls_pki_types::UnixTime;
    use std::net::TcpListener;
    use std::sync::Arc;
    use std::thread;

    #[derive(Debug)]
    struct AcceptAnyClientCert {
        supported_algorithms: WebPkiSupportedAlgorithms,
    }

    impl ClientCertVerifier for AcceptAnyClientCert {
        fn root_hint_subjects(&self) -> &[DistinguishedName] {
            &[]
        }

        fn verify_client_cert(
            &self,
            _end_entity: &CertificateDer<'_>,
            _intermediates: &[CertificateDer<'_>],
            _now: UnixTime,
        ) -> Result<ClientCertVerified, rustls::Error> {
            Ok(ClientCertVerified::assertion())
        }

        fn verify_tls12_signature(
            &self,
            message: &[u8],
            cert: &CertificateDer<'_>,
            dss: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, rustls::Error> {
            rustls::crypto::verify_tls12_signature(message, cert, dss, &self.supported_algorithms)
        }

        fn verify_tls13_signature(
            &self,
            message: &[u8],
            cert: &CertificateDer<'_>,
            dss: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, rustls::Error> {
            rustls::crypto::verify_tls13_signature(message, cert, dss, &self.supported_algorithms)
        }

        fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
            self.supported_algorithms.supported_schemes()
        }
    }

    fn spawn_mock_adbd_pairing(server_key: AdbKey, server_code: &'static str) -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let port = listener.local_addr().expect("local_addr").port();

        thread::spawn(move || {
            let (mut tcp, _) = listener.accept().expect("accept");
            let provider = Arc::new(tls::crypto_provider());
            let client_verifier = Arc::new(AcceptAnyClientCert {
                supported_algorithms: provider.signature_verification_algorithms,
            });
            let server_config = ServerConfig::builder_with_provider(provider)
                .with_protocol_versions(&[&rustls::version::TLS13])
                .expect("tls13")
                .with_client_cert_verifier(client_verifier)
                .with_single_cert(
                    vec![server_key.to_certificate_der()],
                    server_key.to_private_key_der(),
                )
                .expect("server cert");

            let mut conn = ServerConnection::new(Arc::new(server_config)).expect("server conn");
            while conn.is_handshaking() {
                conn.complete_io(&mut tcp).expect("server handshake");
            }

            let mut exported = [0u8; EXPORTED_BYTES];
            conn.export_keying_material(&mut exported, EXPORTED_LABEL, None)
                .expect("export keying material");

            let mut tls = StreamOwned::new(conn, tcp);
            let mut pairing_material = Vec::with_capacity(server_code.len() + EXPORTED_BYTES);
            pairing_material.extend_from_slice(server_code.as_bytes());
            pairing_material.extend_from_slice(&exported);

            let spake2 = Spake2::try_new(
                Role::Bob,
                ADB_PAIR_SERVER_NAME,
                ADB_PAIR_CLIENT_NAME,
                &pairing_material,
            )
            .expect("bob spake2");
            let their_spake2 = read_packet(&mut tls, PACKET_SPAKE2_MSG).expect("read client spake2");
            write_packet(&mut tls, PACKET_SPAKE2_MSG, spake2.message())
                .expect("write server spake2");

            let material = spake2.process(&their_spake2).expect("bob process");
            let mut cipher = PairingCipher::try_new(&material).expect("bob cipher");

            let their_sealed = read_packet(&mut tls, PACKET_PEER_INFO).expect("read client info");
            if cipher.decrypt(&their_sealed).is_err() {
                // Wrong code: write garbage peer info or drop connection like adbd does.
                let _ = write_packet(&mut tls, PACKET_PEER_INFO, &[0u8; 32]);
                return;
            }
            let our_info = AdbPairingClient::peer_info(server_key.adb_public_key()).expect("info");
            let sealed_info = cipher.encrypt(&our_info).expect("encrypt info");
            write_packet(&mut tls, PACKET_PEER_INFO, &sealed_info).expect("write server info");
        });

        port
    }

    #[test]
    fn peer_info_is_type_zero_then_key_zero_filled() {
        let key = AdbKey::generate().expect("key");
        let info = AdbPairingClient::peer_info(key.adb_public_key()).expect("peer_info");
        assert_eq!(info.len(), 8192);
        assert_eq!(info[0], 0);
        assert_eq!(
            &info[1..1 + key.adb_public_key().len()],
            key.adb_public_key()
        );
        assert_eq!(info[8191], 0);
    }

    #[test]
    fn loopback_tls13_pairing_succeeds_and_rejects_wrong_code() {
        let client_key = AdbKey::generate().expect("client key");
        let server_key = AdbKey::generate().expect("server key");

        let ok_port = spawn_mock_adbd_pairing(server_key.clone(), "482910");
        AdbPairingClient::new("127.0.0.1", ok_port, "482910", &client_key)
            .pair()
            .expect("matching code should pair");

        let bad_port = spawn_mock_adbd_pairing(server_key, "482910");
        let err = AdbPairingClient::new("127.0.0.1", bad_port, "000000", &client_key)
            .pair()
            .unwrap_err();
        assert!(matches!(err, PairingError::WrongPairingCode));
    }
}
