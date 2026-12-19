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
use crate::protocol::HEADER_LENGTH;
use crate::protocol::ProtocolError;
use crate::tls;
use rustls::ClientConnection;
use rustls::StreamOwned;
use std::io;
use std::io::Read;
use std::io::Write;
use std::net::Shutdown;
use std::net::TcpStream;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;
use std::time::Duration;
use thiserror::Error;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(15);
const SHELL_READ_POLL: Duration = Duration::from_millis(100);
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

impl Transport {
    fn try_clone_tcp(&mut self) -> io::Result<TcpStream> {
        match self {
            Self::Plain(stream) => stream.try_clone(),
            Self::Tls(stream) => stream.get_mut().try_clone(),
        }
    }

    fn set_read_timeout(&mut self, timeout: Option<Duration>) -> io::Result<()> {
        match self {
            Self::Plain(stream) => stream.set_read_timeout(timeout),
            Self::Tls(stream) => stream.get_mut().set_read_timeout(timeout),
        }
    }

    fn set_write_timeout(&mut self, timeout: Option<Duration>) -> io::Result<()> {
        match self {
            Self::Plain(stream) => stream.set_write_timeout(timeout),
            Self::Tls(stream) => stream.get_mut().set_write_timeout(timeout),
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

        AdbMessage::new_with_cstring(A_CNXN, A_VERSION, A_MAXDATA, "host::").write_to(&mut tcp)?;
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
        let remote_id = self.open_shell_stream(command)?;
        Ok(ShellStream {
            client: self,
            remote_id,
            buffer: Vec::new(),
            offset: 0,
            closed: false,
        })
    }

    /// Opens `shell:<command>` and returns an owned [`OwnedShell`] that can outlive the client handle.
    ///
    /// The returned stream polls its socket with a short read timeout and carries a separate TCP
    /// handle, so its [`OwnedShell::closer`] can interrupt a blocked read from another thread.
    pub fn open_shell_owned(mut self, command: &str) -> Result<OwnedShell, AdbClientError> {
        // Bound the A_OPEN/A_OKAY exchange like the handshake, so a stalled `adbd` cannot block open.
        self.transport.set_read_timeout(Some(HANDSHAKE_TIMEOUT))?;
        self.transport.set_write_timeout(Some(HANDSHAKE_TIMEOUT))?;
        let remote_id = self.open_shell_stream(command)?;
        self.transport.set_write_timeout(None)?;
        self.transport.set_read_timeout(Some(SHELL_READ_POLL))?;
        let closer = self.transport.try_clone_tcp()?;
        Ok(OwnedShell {
            transport: self.transport,
            remote_id,
            incoming: Vec::new(),
            output: Vec::new(),
            output_offset: 0,
            closed: Arc::new(AtomicBool::new(false)),
            closer,
        })
    }

    fn open_shell_stream(&mut self, command: &str) -> Result<u32, AdbClientError> {
        let dest = format!("shell:{command}");
        AdbMessage::new_with_cstring(A_OPEN, LOCAL_ID, 0, &dest).write_to(&mut self.transport)?;
        let opened = AdbMessage::read_from(&mut self.transport)?;
        if opened.command != A_OKAY {
            return Err(AdbClientError::ShellRefused(
                AdbMessage::command_name(opened.command).into_owned(),
            ));
        }
        Ok(opened.arg0)
    }
}

fn read_shell_message(
    transport: &mut Transport,
    remote_id: u32,
    buffer: &mut Vec<u8>,
    offset: &mut usize,
    closed: &mut bool,
    out: &mut [u8],
) -> io::Result<usize> {
    loop {
        if *offset < buffer.len() {
            let n = out.len().min(buffer.len() - *offset);
            out[..n].copy_from_slice(&buffer[*offset..*offset + n]);
            *offset += n;
            if *offset == buffer.len() {
                buffer.clear();
                *offset = 0;
            }
            return Ok(n);
        }
        if *closed {
            return Ok(0);
        }

        let message = AdbMessage::read_from(transport).map_err(io::Error::other)?;
        match message.command {
            A_WRTE => {
                *buffer = message.data;
                *offset = 0;
                AdbMessage::new(A_OKAY, LOCAL_ID, remote_id, [])
                    .write_to(transport)
                    .map_err(io::Error::other)?;
            }
            A_CLSE => {
                let _ = AdbMessage::new(A_CLSE, LOCAL_ID, remote_id, []).write_to(transport);
                *closed = true;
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
        read_shell_message(
            &mut self.client.transport,
            self.remote_id,
            &mut self.buffer,
            &mut self.offset,
            &mut self.closed,
            buf,
        )
    }
}

/// A handle that interrupts a blocking read on an [`OwnedShell`] from another thread.
pub struct ShellCloser {
    tcp: TcpStream,
    closed: Arc<AtomicBool>,
}

impl ShellCloser {
    /// Marks the shell closed and shuts its socket down so a blocked read wakes promptly.
    pub fn close(&self) {
        self.closed.store(true, Ordering::Release);
        let _ = self.tcp.shutdown(Shutdown::Both);
    }
}

/// Owned streaming reader for an open `shell:<command>` ADB stream.
///
/// Unlike [`ShellStream`], this owns the connection and polls its socket with a short read timeout,
/// keeping a [`ShellCloser`] that another thread can use to interrupt a blocked [`Read`].
pub struct OwnedShell {
    transport: Transport,
    remote_id: u32,
    incoming: Vec<u8>,
    output: Vec<u8>,
    output_offset: usize,
    closed: Arc<AtomicBool>,
    closer: TcpStream,
}

impl OwnedShell {
    /// Marks the shell closed and shuts the underlying socket down, waking a blocked read.
    pub fn close(&self) {
        self.closed.store(true, Ordering::Release);
        let _ = self.closer.shutdown(Shutdown::Both);
    }

    /// Returns a handle that can interrupt a blocked read on this shell from another thread.
    pub fn closer(&self) -> io::Result<ShellCloser> {
        Ok(ShellCloser {
            tcp: self.closer.try_clone()?,
            closed: Arc::clone(&self.closed),
        })
    }

    fn take_message(&mut self) -> io::Result<Option<AdbMessage>> {
        if self.incoming.len() < HEADER_LENGTH {
            return Ok(None);
        }
        let payload = AdbMessage::header_payload_length(&self.incoming[..HEADER_LENGTH])
            .map_err(io::Error::other)?;
        let total = HEADER_LENGTH
            .checked_add(payload)
            .ok_or_else(|| io::Error::other("ADB message too large"))?;
        if self.incoming.len() < total {
            return Ok(None);
        }
        let mut slice = &self.incoming[..total];
        let message = AdbMessage::read_from(&mut slice).map_err(io::Error::other)?;
        self.incoming.drain(..total);
        Ok(Some(message))
    }
}

impl Read for OwnedShell {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        loop {
            if self.output_offset < self.output.len() {
                let count = buf.len().min(self.output.len() - self.output_offset);
                buf[..count]
                    .copy_from_slice(&self.output[self.output_offset..self.output_offset + count]);
                self.output_offset += count;
                if self.output_offset == self.output.len() {
                    self.output.clear();
                    self.output_offset = 0;
                }
                return Ok(count);
            }
            if self.closed.load(Ordering::Acquire) {
                return Ok(0);
            }
            if let Some(message) = self.take_message()? {
                match message.command {
                    A_WRTE => {
                        self.output = message.data;
                        self.output_offset = 0;
                        AdbMessage::new(A_OKAY, LOCAL_ID, self.remote_id, [])
                            .write_to(&mut self.transport)
                            .map_err(io::Error::other)?;
                    }
                    A_CLSE => {
                        let _ = AdbMessage::new(A_CLSE, LOCAL_ID, self.remote_id, [])
                            .write_to(&mut self.transport);
                        self.closed.store(true, Ordering::Release);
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
                continue;
            }

            let mut chunk = [0u8; 4096];
            match self.transport.read(&mut chunk) {
                Ok(0) => {
                    return Err(io::Error::new(
                        io::ErrorKind::UnexpectedEof,
                        "ADB connection closed",
                    ));
                }
                Ok(count) => self.incoming.extend_from_slice(&chunk[..count]),
                // Interrupted (EINTR) is not a connection loss; keep waiting unless the patcher closed us.
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::WouldBlock
                            | io::ErrorKind::TimedOut
                            | io::ErrorKind::Interrupted
                    ) =>
                {
                    if self.closed.load(Ordering::Acquire) {
                        return Ok(0);
                    }
                }
                Err(error) => return Err(error),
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

    fn serve_plain_shell(listener: TcpListener) {
        let (mut tcp, _) = listener.accept().expect("accept");
        let cnxn = AdbMessage::read_from(&mut tcp).expect("read CNXN");
        assert_eq!(cnxn.command, A_CNXN);
        AdbMessage::new_with_cstring(A_CNXN, A_VERSION, A_MAXDATA, "device::")
            .write_to(&mut tcp)
            .expect("write CNXN");
        serve_shell_stream(&mut tcp);
    }

    #[test]
    fn owned_plain_shell_streams_output() {
        let client_key = AdbKey::generate().expect("client key");
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let port = listener.local_addr().expect("local_addr").port();
        let handle = thread::spawn(move || serve_plain_shell(listener));

        let mut shell = AdbClient::connect("127.0.0.1", port, &client_key)
            .expect("connect")
            .open_shell_owned("id")
            .expect("open shell");
        let mut output = Vec::new();
        shell.read_to_end(&mut output).expect("read shell");
        assert_eq!(output, b"uid=2000(shell)\n");
        shell.close();
        handle.join().expect("server thread");
    }

    #[test]
    fn owned_tls_shell_streams_output() {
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

        let mut shell = AdbClient::connect("127.0.0.1", port, &client_key)
            .expect("connect")
            .open_shell_owned("id")
            .expect("open shell");
        let mut output = Vec::new();
        shell.read_to_end(&mut output).expect("read shell");
        assert_eq!(output, b"uid=2000(shell)\n");
        shell.close();
        handle.join().expect("server thread");
    }

    #[test]
    fn owned_shell_close_handle_wakes_blocked_read() {
        let client_key = AdbKey::generate().expect("client key");
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let port = listener.local_addr().expect("local_addr").port();
        let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
        let handle = thread::spawn(move || {
            let (mut tcp, _) = listener.accept().expect("accept");
            let cnxn = AdbMessage::read_from(&mut tcp).expect("read CNXN");
            assert_eq!(cnxn.command, A_CNXN);
            AdbMessage::new_with_cstring(A_CNXN, A_VERSION, A_MAXDATA, "device::")
                .write_to(&mut tcp)
                .expect("write CNXN");
            let open = AdbMessage::read_from(&mut tcp).expect("read OPEN");
            AdbMessage::new(A_OKAY, 99, open.arg0, [])
                .write_to(&mut tcp)
                .expect("write OKAY");
            let _ = release_rx.recv();
        });

        let shell = AdbClient::connect("127.0.0.1", port, &client_key)
            .expect("connect")
            .open_shell_owned("id")
            .expect("open shell");
        let closer = shell.closer().expect("closer");
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        let reader = thread::spawn(move || {
            let mut shell = shell;
            let mut buf = [0u8; 8];
            let outcome = shell.read(&mut buf);
            let _ = done_tx.send(outcome.is_err() || matches!(outcome, Ok(0)));
        });
        thread::sleep(std::time::Duration::from_millis(100));
        closer.close();
        assert!(
            done_rx
                .recv_timeout(std::time::Duration::from_secs(5))
                .expect("read should wake after close")
        );
        reader.join().expect("reader thread");
        release_tx.send(()).expect("release server");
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
