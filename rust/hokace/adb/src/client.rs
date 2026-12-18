//! ADB wireless/TCP client (`CNXN`, `STLS` TLS 1.3 upgrade or legacy `AUTH`, `OPEN shell:...`).

use crate::key::AdbKey;
use crate::key::KeyError;
use crate::protocol::A_AUTH;
use crate::protocol::A_CLSE;
use crate::protocol::A_CNXN;
use crate::protocol::A_MAXDATA;
use crate::protocol::A_OKAY;
use crate::protocol::A_OPEN;
use crate::protocol::A_STLS;
use crate::protocol::A_STLS_VERSION;
use crate::protocol::A_VERSION;
use crate::protocol::A_WRTE;
use crate::protocol::ADB_AUTH_SIGNATURE;
use crate::protocol::ADB_AUTH_TOKEN;
use crate::protocol::AdbMessage;
use crate::protocol::ProtocolError;
use crate::tls;
use rustls::ClientConnection;
use rustls::StreamOwned;
use std::io;
use std::io::Read;
use std::io::Write;
use std::net::TcpStream;
use std::time::Duration;
use thiserror::Error;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(15);
const LOCAL_ID: u32 = 1;

/// Errors returned by [`AdbClient`].
#[must_use]
#[derive(Debug, Error)]
pub enum AdbClientError {
    /// `adbd` rejected our key (not paired, or pairing was forgotten).
    #[error("ADB did not accept the patcher's key: {0}")]
    NotPaired(String),
    #[error("I/O error: {0}")]
    Io(#[from] io::Error),
    #[error("protocol error: {0}")]
    Protocol(#[from] ProtocolError),
    #[error("TLS error: {0}")]
    Tls(#[from] rustls::Error),
    #[error("key error: {0}")]
    Key(#[from] KeyError),
    #[error("ADB answered {0}, expected CNXN")]
    UnexpectedHandshakeReply(String),
    #[error("ADB refused shell stream ({0})")]
    ShellRefused(String),
}

enum Transport {
    Plain(TcpStream),
    Tls(Box<StreamOwned<ClientConnection, TcpStream>>),
}

impl Read for Transport {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            Self::Plain(stream) => stream.read(buf),
            Self::Tls(stream) => stream.read(buf),
        }
    }
}

impl Write for Transport {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            Self::Plain(stream) => stream.write(buf),
            Self::Tls(stream) => stream.write(buf),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self {
            Self::Plain(stream) => stream.flush(),
            Self::Tls(stream) => stream.flush(),
        }
    }
}

/// One authenticated ADB connection to `adbd`.
pub struct AdbClient {
    transport: Transport,
}

impl AdbClient {
    /// Connects to `host:port` and authenticates using `key` via `STLS` (TLS 1.3) or legacy `AUTH`.
    pub fn connect(host: &str, port: u16, key: &AdbKey) -> Result<Self, AdbClientError> {
        let mut tcp = tls::connect_tcp(host, port, CONNECT_TIMEOUT, HANDSHAKE_TIMEOUT)?;

        AdbMessage::new_with_cstring(A_CNXN, A_VERSION, A_MAXDATA, "host::")
            .write_to(&mut tcp)?;
        let mut message = AdbMessage::read_from(&mut tcp)?;

        let mut transport = if message.command == A_STLS {
            AdbMessage::new(A_STLS, A_STLS_VERSION, 0, []).write_to(&mut tcp)?;
            let mut tls_stream = tls::connect_tls(tcp, host, key)
                .map_err(|err| AdbClientError::NotPaired(err.to_string()))?;
            // TLS 1.3 reports a refused client certificate on the first read, not in the handshake.
            message = AdbMessage::read_from(&mut tls_stream)
                .map_err(|err| AdbClientError::NotPaired(err.to_string()))?;
            Transport::Tls(Box::new(tls_stream))
        } else {
            if message.command == A_AUTH && message.arg0 == ADB_AUTH_TOKEN {
                let sig = key.sign_auth_token(&message.data)?;
                AdbMessage::new(A_AUTH, ADB_AUTH_SIGNATURE, 0, sig).write_to(&mut tcp)?;
                message = AdbMessage::read_from(&mut tcp)?;
                if message.command != A_CNXN {
                    return Err(AdbClientError::NotPaired(
                        AdbMessage::command_name(message.command).into_owned(),
                    ));
                }
            }
            Transport::Plain(tcp)
        };

        if message.command != A_CNXN {
            return Err(AdbClientError::UnexpectedHandshakeReply(
                AdbMessage::command_name(message.command).into_owned(),
            ));
        }

        let raw_tcp = match &mut transport {
            Transport::Plain(tcp) => tcp,
            Transport::Tls(tls_stream) => tls_stream.get_mut(),
        };
        raw_tcp.set_read_timeout(None)?;
        raw_tcp.set_write_timeout(None)?;

        Ok(Self { transport })
    }

    /// Runs `shell:<command>` and collects its output until `adbd` closes the stream.
    pub fn shell(&mut self, command: &str) -> Result<Vec<u8>, AdbClientError> {
        let mut stream = self.open_shell(command)?;
        let mut output = Vec::new();
        stream.read_to_end(&mut output)?;
        Ok(output)
    }

    /// Opens `shell:<command>` and returns a streaming [`ShellStream`].
    pub fn open_shell(&mut self, command: &str) -> Result<ShellStream<'_>, AdbClientError> {
        let dest = format!("shell:{command}");
        AdbMessage::new_with_cstring(A_OPEN, LOCAL_ID, 0, &dest).write_to(&mut self.transport)?;
        let opened = AdbMessage::read_from(&mut self.transport)?;
        if opened.command != A_OKAY {
            return Err(AdbClientError::ShellRefused(
                AdbMessage::command_name(opened.command).into_owned(),
            ));
        }
        Ok(ShellStream {
            client: self,
            remote_id: opened.arg0,
            buffer: Vec::new(),
            offset: 0,
            closed: false,
        })
    }
}

/// Streaming reader for an open `shell:<command>` ADB stream.
pub struct ShellStream<'conn> {
    client: &'conn mut AdbClient,
    remote_id: u32,
    buffer: Vec<u8>,
    offset: usize,
    closed: bool,
}

impl Read for ShellStream<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        loop {
            if self.offset < self.buffer.len() {
                let n = buf.len().min(self.buffer.len() - self.offset);
                buf[..n].copy_from_slice(&self.buffer[self.offset..self.offset + n]);
                self.offset += n;
                if self.offset == self.buffer.len() {
                    self.buffer.clear();
                    self.offset = 0;
                }
                return Ok(n);
            }
            if self.closed {
                return Ok(0);
            }

            let message = AdbMessage::read_from(&mut self.client.transport)
                .map_err(io::Error::other)?;
            match message.command {
                A_WRTE => {
                    self.buffer = message.data;
                    self.offset = 0;
                    AdbMessage::new(A_OKAY, LOCAL_ID, self.remote_id, [])
                        .write_to(&mut self.client.transport)
                        .map_err(io::Error::other)?;
                }
                A_CLSE => {
                    let _ = AdbMessage::new(A_CLSE, LOCAL_ID, self.remote_id, [])
                        .write_to(&mut self.client.transport);
                    self.closed = true;
                    return Ok(0);
                }
                A_OKAY => {}
                other => {
                    return Err(io::Error::other(format!(
                        "unexpected ADB message {}",
                        AdbMessage::command_name(other)
                    )));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rsa::Pkcs1v15Sign;
    use rustls::DigitallySignedStruct;
    use rustls::DistinguishedName;
    use rustls::ServerConfig;
    use rustls::ServerConnection;
    use rustls::SignatureScheme;
    use rustls::client::danger::HandshakeSignatureValid;
    use rustls::crypto::WebPkiSupportedAlgorithms;
    use rustls::server::danger::ClientCertVerified;
    use rustls::server::danger::ClientCertVerifier;
    use rustls_pki_types::CertificateDer;
    use rustls_pki_types::UnixTime;
    use sha1::Sha1;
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

    fn serve_shell_stream(stream: &mut (impl Read + Write)) {
        let open = AdbMessage::read_from(stream).expect("read OPEN");
        assert_eq!(open.command, A_OPEN);
        assert_eq!(open.data, b"shell:id\0");
        AdbMessage::new(A_OKAY, 99, open.arg0, [])
            .write_to(stream)
            .expect("write OKAY");

        AdbMessage::new(A_WRTE, 99, open.arg0, b"uid=2000(shell)\n".to_vec())
            .write_to(stream)
            .expect("write WRTE");
        let ack = AdbMessage::read_from(stream).expect("read WRTE OKAY");
        assert_eq!(ack.command, A_OKAY);

        AdbMessage::new(A_CLSE, 99, open.arg0, [])
            .write_to(stream)
            .expect("write CLSE");
        let clse_ack = AdbMessage::read_from(stream).expect("read CLSE ack");
        assert_eq!(clse_ack.command, A_CLSE);
    }

    #[test]
    fn loopback_stls_tls13_client_executes_shell() {
        let client_key = AdbKey::generate().expect("client key");
        let server_key = AdbKey::generate().expect("server key");
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let port = listener.local_addr().expect("local_addr").port();

        let handle = thread::spawn(move || {
            let (mut tcp, _) = listener.accept().expect("accept");
            let cnxn = AdbMessage::read_from(&mut tcp).expect("read CNXN");
            assert_eq!(cnxn.command, A_CNXN);

            AdbMessage::new(A_STLS, A_STLS_VERSION, 0, [])
                .write_to(&mut tcp)
                .expect("write STLS");
            let client_stls = AdbMessage::read_from(&mut tcp).expect("read client STLS");
            assert_eq!(client_stls.command, A_STLS);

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
            let mut tls = StreamOwned::new(conn, tcp);
            AdbMessage::new_with_cstring(A_CNXN, A_VERSION, A_MAXDATA, "device::")
                .write_to(&mut tls)
                .expect("write CNXN");

            serve_shell_stream(&mut tls);
        });

        let mut client = AdbClient::connect("127.0.0.1", port, &client_key).expect("connect");
        let out = client.shell("id").expect("shell");
        assert_eq!(out, b"uid=2000(shell)\n");
        handle.join().expect("server thread");
    }

    #[test]
    fn loopback_legacy_auth_client_executes_shell() {
        let client_key = AdbKey::generate().expect("client key");
        let expected_pub = client_key.public_key().clone();
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let port = listener.local_addr().expect("local_addr").port();

        let handle = thread::spawn(move || {
            let (mut tcp, _) = listener.accept().expect("accept");
            let cnxn = AdbMessage::read_from(&mut tcp).expect("read CNXN");
            assert_eq!(cnxn.command, A_CNXN);

            let token: Vec<u8> = (0u8..20).collect();
            AdbMessage::new(A_AUTH, ADB_AUTH_TOKEN, 0, token.clone())
                .write_to(&mut tcp)
                .expect("write AUTH token");

            let sig_msg = AdbMessage::read_from(&mut tcp).expect("read AUTH sig");
            assert_eq!(sig_msg.command, A_AUTH);
            assert_eq!(sig_msg.arg0, ADB_AUTH_SIGNATURE);
            expected_pub
                .verify(Pkcs1v15Sign::new::<Sha1>(), &token, &sig_msg.data)
                .expect("verify AUTH signature");

            AdbMessage::new_with_cstring(A_CNXN, A_VERSION, A_MAXDATA, "device::")
                .write_to(&mut tcp)
                .expect("write CNXN");

            serve_shell_stream(&mut tcp);
        });

        let mut client = AdbClient::connect("127.0.0.1", port, &client_key).expect("connect");
        let out = client.shell("id").expect("shell");
        assert_eq!(out, b"uid=2000(shell)\n");
        handle.join().expect("server thread");
    }
}
