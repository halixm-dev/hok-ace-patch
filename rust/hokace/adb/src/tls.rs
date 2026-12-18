//! Pure-Rust `rustls::crypto::CryptoProvider` and shared TLS 1.3 helpers for `hokace-adb`.
//!
//! Implements the minimal TLS 1.3 cipher suites, key exchange groups, RSA-2048 client signing,
//! and handshake signature verification needed for `adbd` pairing and `STLS` connections without
//! `rustls-rustcrypto` or `rsa` 0.9.

use crate::key::AdbKey;
use aes_gcm::Aes128Gcm;
use aes_gcm::Aes256Gcm;
use aes_gcm::aead::AeadInPlace;
use hmac::Mac as _;
use p256::SecretKey as P256SecretKey;
use p256::ecdsa::DerSignature as P256DerSignature;
use p256::ecdsa::VerifyingKey as P256VerifyingKey;
use rsa::PrivateKey;
use rsa::PublicKey;
use rsa::pkcs1v15;
use rsa::pss;
use rustls::CipherSuite;
use rustls::CipherSuiteCommon;
use rustls::ClientConfig;
use rustls::ClientConnection;
use rustls::ConnectionTrafficSecrets;
use rustls::ContentType;
use rustls::DigitallySignedStruct;
use rustls::NamedGroup;
use rustls::ProtocolVersion;
use rustls::SignatureAlgorithm;
use rustls::SignatureScheme;
use rustls::StreamOwned;
use rustls::SupportedCipherSuite;
use rustls::Tls13CipherSuite;
use rustls::client::danger::HandshakeSignatureValid;
use rustls::client::danger::ServerCertVerified;
use rustls::client::danger::ServerCertVerifier;
use rustls::crypto::ActiveKeyExchange;
use rustls::crypto::CryptoProvider;
use rustls::crypto::GetRandomFailed;
use rustls::crypto::KeyProvider;
use rustls::crypto::SecureRandom;
use rustls::crypto::SharedSecret;
use rustls::crypto::SupportedKxGroup;
use rustls::crypto::WebPkiSupportedAlgorithms;
use rustls::crypto::cipher::AeadKey;
use rustls::crypto::cipher::InboundOpaqueMessage;
use rustls::crypto::cipher::InboundPlainMessage;
use rustls::crypto::cipher::Iv;
use rustls::crypto::cipher::MessageDecrypter;
use rustls::crypto::cipher::MessageEncrypter;
use rustls::crypto::cipher::Nonce;
use rustls::crypto::cipher::OutboundOpaqueMessage;
use rustls::crypto::cipher::OutboundPlainMessage;
use rustls::crypto::cipher::PrefixedPayload;
use rustls::crypto::cipher::Tls13AeadAlgorithm;
use rustls::crypto::cipher::UnsupportedOperationError;
use rustls::crypto::cipher::make_tls13_aad;
use rustls::crypto::hash;
use rustls::crypto::hmac as rustls_hmac;
use rustls::crypto::tls13::HkdfUsingHmac;
use rustls::sign::Signer;
use rustls::sign::SigningKey;
use rustls_pki_types::AlgorithmIdentifier;
use rustls_pki_types::CertificateDer;
use rustls_pki_types::InvalidSignature;
use rustls_pki_types::PrivateKeyDer;
use rustls_pki_types::ServerName;
use rustls_pki_types::SignatureVerificationAlgorithm;
use rustls_pki_types::UnixTime;
use rustls_pki_types::alg_id;
use sha2::Digest as _;
use sha2::Sha256;
use sha2::Sha384;
use sha2::Sha512;
use std::io;
use std::net::IpAddr;
use std::net::Ipv4Addr;
use std::net::SocketAddr;
use std::net::TcpStream;
use std::sync::Arc;
use std::time::Duration;
use x25519_dalek::PublicKey as X25519PublicKey;
use x25519_dalek::StaticSecret as X25519StaticSecret;

const TLS13_TAG_LEN: usize = 16;
const TLS13_CONTENT_TYPE_LEN: usize = 1;

/// Returns our minimal pure-Rust TLS 1.3 [`CryptoProvider`].
#[must_use]
pub(crate) fn crypto_provider() -> CryptoProvider {
    CryptoProvider {
        cipher_suites: vec![
            SupportedCipherSuite::Tls13(&TLS13_AES_128_GCM_SHA256),
            SupportedCipherSuite::Tls13(&TLS13_AES_256_GCM_SHA384),
        ],
        kx_groups: vec![&X25519_GROUP, &SECP256R1_GROUP],
        signature_verification_algorithms: SUPPORTED_VERIFICATION_ALGORITHMS,
        secure_random: &GetrandomSecureRandom,
        key_provider: &AdbKeyProvider,
    }
}

/// Resolves `host:port` and opens a TCP connection with nodelay and timeouts configured.
pub(crate) fn connect_tcp(
    host: &str,
    port: u16,
    connect_timeout: Duration,
    io_timeout: Duration,
) -> io::Result<TcpStream> {
    let addr = resolve_first(host, port)?;
    let tcp = TcpStream::connect_timeout(&addr, connect_timeout)?;
    tcp.set_nodelay(true)?;
    tcp.set_read_timeout(Some(io_timeout))?;
    tcp.set_write_timeout(Some(io_timeout))?;
    Ok(tcp)
}

/// Completes a synchronous TLS 1.3 client handshake over `tcp` using `key` for client auth.
pub(crate) fn connect_tls(
    mut tcp: TcpStream,
    host: &str,
    key: &AdbKey,
) -> Result<StreamOwned<ClientConnection, TcpStream>, rustls::Error> {
    let config = build_client_config(key)?;
    let mut conn = ClientConnection::new(Arc::new(config), server_name_for(host))?;
    while conn.is_handshaking() {
        conn.complete_io(&mut tcp)
            .map_err(|err| rustls::Error::General(err.to_string()))?;
    }
    Ok(StreamOwned::new(conn, tcp))
}

/// Builds a TLS 1.3 [`ClientConfig`] accepting any `adbd` server certificate while verifying
/// handshake signatures and presenting `key` as the client certificate.
pub(crate) fn build_client_config(key: &AdbKey) -> Result<ClientConfig, rustls::Error> {
    let provider = Arc::new(crypto_provider());
    let verifier = Arc::new(AcceptAnyServerCert::new(&provider));
    ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .dangerous()
        .with_custom_certificate_verifier(verifier)
        .with_client_auth_cert(vec![key.to_certificate_der()], key.to_private_key_der())
}

fn resolve_first(host: &str, port: u16) -> io::Result<SocketAddr> {
    use std::net::ToSocketAddrs as _;

    (host, port).to_socket_addrs()?.next().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::AddrNotAvailable,
            format!("could not resolve address {host}:{port}"),
        )
    })
}

fn server_name_for(host: &str) -> ServerName<'static> {
    if let Ok(ip) = host.parse::<IpAddr>() {
        return ServerName::IpAddress(ip.into());
    }
    ServerName::try_from(host.to_owned())
        .unwrap_or_else(|_| ServerName::IpAddress(IpAddr::V4(Ipv4Addr::LOCALHOST).into()))
}

/// Accepts any self-signed `adbd` server certificate while still verifying TLS 1.3 signatures.
#[derive(Debug)]
struct AcceptAnyServerCert {
    supported_algorithms: WebPkiSupportedAlgorithms,
}

impl AcceptAnyServerCert {
    fn new(provider: &CryptoProvider) -> Self {
        Self {
            supported_algorithms: provider.signature_verification_algorithms,
        }
    }
}

impl ServerCertVerifier for AcceptAnyServerCert {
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

// --- SecureRandom -----------------------------------------------------------------------------

#[derive(Debug)]
struct GetrandomSecureRandom;

impl SecureRandom for GetrandomSecureRandom {
    fn fill(&self, buf: &mut [u8]) -> Result<(), GetRandomFailed> {
        getrandom::fill(buf).map_err(|_| GetRandomFailed)
    }
}

// --- Hash & HMAC ------------------------------------------------------------------------------

struct Sha256Hash;
struct Sha384Hash;

const SHA256_PROVIDER: Sha256Hash = Sha256Hash;
const SHA384_PROVIDER: Sha384Hash = Sha384Hash;

impl hash::Hash for Sha256Hash {
    fn start(&self) -> Box<dyn hash::Context> {
        Box::new(Sha256Context(Sha256::new()))
    }

    fn hash(&self, data: &[u8]) -> hash::Output {
        hash::Output::new(&Sha256::digest(data))
    }

    fn output_len(&self) -> usize {
        32
    }

    fn algorithm(&self) -> hash::HashAlgorithm {
        hash::HashAlgorithm::SHA256
    }
}

struct Sha256Context(Sha256);

impl hash::Context for Sha256Context {
    fn fork_finish(&self) -> hash::Output {
        hash::Output::new(&self.0.clone().finalize())
    }

    fn fork(&self) -> Box<dyn hash::Context> {
        Box::new(Self(self.0.clone()))
    }

    fn finish(self: Box<Self>) -> hash::Output {
        hash::Output::new(&self.0.finalize())
    }

    fn update(&mut self, data: &[u8]) {
        self.0.update(data);
    }
}

impl hash::Hash for Sha384Hash {
    fn start(&self) -> Box<dyn hash::Context> {
        Box::new(Sha384Context(Sha384::new()))
    }

    fn hash(&self, data: &[u8]) -> hash::Output {
        hash::Output::new(&Sha384::digest(data))
    }

    fn output_len(&self) -> usize {
        48
    }

    fn algorithm(&self) -> hash::HashAlgorithm {
        hash::HashAlgorithm::SHA384
    }
}

struct Sha384Context(Sha384);

impl hash::Context for Sha384Context {
    fn fork_finish(&self) -> hash::Output {
        hash::Output::new(&self.0.clone().finalize())
    }

    fn fork(&self) -> Box<dyn hash::Context> {
        Box::new(Self(self.0.clone()))
    }

    fn finish(self: Box<Self>) -> hash::Output {
        hash::Output::new(&self.0.finalize())
    }

    fn update(&mut self, data: &[u8]) {
        self.0.update(data);
    }
}

struct HmacSha256;
struct HmacSha384;

const HMAC_SHA256: HmacSha256 = HmacSha256;
const HMAC_SHA384: HmacSha384 = HmacSha384;

impl rustls_hmac::Hmac for HmacSha256 {
    fn with_key(&self, key: &[u8]) -> Box<dyn rustls_hmac::Key> {
        use hmac::KeyInit as _;

        Box::new(HmacSha256Key(
            hmac::Hmac::<Sha256>::new_from_slice(key).expect("HMAC accepts any key length"),
        ))
    }

    fn hash_output_len(&self) -> usize {
        32
    }
}

struct HmacSha256Key(hmac::Hmac<Sha256>);

impl rustls_hmac::Key for HmacSha256Key {
    fn sign_concat(&self, first: &[u8], middle: &[&[u8]], last: &[u8]) -> rustls_hmac::Tag {
        let mut mac = self.0.clone();
        mac.update(first);
        for chunk in middle {
            mac.update(chunk);
        }
        mac.update(last);
        rustls_hmac::Tag::new(&mac.finalize().into_bytes())
    }

    fn tag_len(&self) -> usize {
        32
    }
}

impl rustls_hmac::Hmac for HmacSha384 {
    fn with_key(&self, key: &[u8]) -> Box<dyn rustls_hmac::Key> {
        use hmac::KeyInit as _;

        Box::new(HmacSha384Key(
            hmac::Hmac::<Sha384>::new_from_slice(key).expect("HMAC accepts any key length"),
        ))
    }

    fn hash_output_len(&self) -> usize {
        48
    }
}

struct HmacSha384Key(hmac::Hmac<Sha384>);

impl rustls_hmac::Key for HmacSha384Key {
    fn sign_concat(&self, first: &[u8], middle: &[&[u8]], last: &[u8]) -> rustls_hmac::Tag {
        let mut mac = self.0.clone();
        mac.update(first);
        for chunk in middle {
            mac.update(chunk);
        }
        mac.update(last);
        rustls_hmac::Tag::new(&mac.finalize().into_bytes())
    }

    fn tag_len(&self) -> usize {
        48
    }
}

// --- TLS 1.3 Cipher Suites (AES-128-GCM & AES-256-GCM) ----------------------------------------

static TLS13_AES_128_GCM_SHA256: Tls13CipherSuite = Tls13CipherSuite {
    common: CipherSuiteCommon {
        suite: CipherSuite::TLS13_AES_128_GCM_SHA256,
        hash_provider: &SHA256_PROVIDER,
        confidentiality_limit: 1 << 23,
    },
    hkdf_provider: &HkdfUsingHmac(&HMAC_SHA256),
    aead_alg: &Aes128GcmAlg,
    quic: None,
};

static TLS13_AES_256_GCM_SHA384: Tls13CipherSuite = Tls13CipherSuite {
    common: CipherSuiteCommon {
        suite: CipherSuite::TLS13_AES_256_GCM_SHA384,
        hash_provider: &SHA384_PROVIDER,
        confidentiality_limit: 1 << 23,
    },
    hkdf_provider: &HkdfUsingHmac(&HMAC_SHA384),
    aead_alg: &Aes256GcmAlg,
    quic: None,
};

struct Aes128GcmAlg;
struct Aes256GcmAlg;

impl Tls13AeadAlgorithm for Aes128GcmAlg {
    fn encrypter(&self, key: AeadKey, iv: Iv) -> Box<dyn MessageEncrypter> {
        use aes_gcm::KeyInit as _;

        let cipher = Aes128Gcm::new_from_slice(key.as_ref()).expect("16-byte AES-128 key");
        Box::new(GcmCrypter { cipher, iv })
    }

    fn decrypter(&self, key: AeadKey, iv: Iv) -> Box<dyn MessageDecrypter> {
        use aes_gcm::KeyInit as _;

        let cipher = Aes128Gcm::new_from_slice(key.as_ref()).expect("16-byte AES-128 key");
        Box::new(GcmCrypter { cipher, iv })
    }

    fn key_len(&self) -> usize {
        16
    }

    fn extract_keys(
        &self,
        key: AeadKey,
        iv: Iv,
    ) -> Result<ConnectionTrafficSecrets, UnsupportedOperationError> {
        Ok(ConnectionTrafficSecrets::Aes128Gcm { key, iv })
    }
}

impl Tls13AeadAlgorithm for Aes256GcmAlg {
    fn encrypter(&self, key: AeadKey, iv: Iv) -> Box<dyn MessageEncrypter> {
        use aes_gcm::KeyInit as _;

        let cipher = Aes256Gcm::new_from_slice(key.as_ref()).expect("32-byte AES-256 key");
        Box::new(GcmCrypter { cipher, iv })
    }

    fn decrypter(&self, key: AeadKey, iv: Iv) -> Box<dyn MessageDecrypter> {
        use aes_gcm::KeyInit as _;

        let cipher = Aes256Gcm::new_from_slice(key.as_ref()).expect("32-byte AES-256 key");
        Box::new(GcmCrypter { cipher, iv })
    }

    fn key_len(&self) -> usize {
        32
    }

    fn extract_keys(
        &self,
        key: AeadKey,
        iv: Iv,
    ) -> Result<ConnectionTrafficSecrets, UnsupportedOperationError> {
        Ok(ConnectionTrafficSecrets::Aes256Gcm { key, iv })
    }
}

struct GcmCrypter<C> {
    cipher: C,
    iv: Iv,
}

impl<C: AeadInPlace + Send + Sync> MessageEncrypter for GcmCrypter<C> {
    fn encrypt(
        &mut self,
        msg: OutboundPlainMessage<'_>,
        seq: u64,
    ) -> Result<OutboundOpaqueMessage, rustls::Error> {
        let total_len = self.encrypted_payload_len(msg.payload.len());
        let mut payload = PrefixedPayload::with_capacity(total_len);
        payload.extend_from_chunks(&msg.payload);
        payload.extend_from_slice(&msg.typ.to_array());

        let nonce = Nonce::new(&self.iv, seq);
        let aad = make_tls13_aad(total_len);
        let tag = self
            .cipher
            .encrypt_in_place_detached(
                aes_gcm::Nonce::from_slice(&nonce.0),
                &aad,
                payload.as_mut(),
            )
            .map_err(|_| rustls::Error::EncryptError)?;
        payload.extend_from_slice(tag.as_slice());

        Ok(OutboundOpaqueMessage::new(
            ContentType::ApplicationData,
            ProtocolVersion::TLSv1_2,
            payload,
        ))
    }

    fn encrypted_payload_len(&self, payload_len: usize) -> usize {
        payload_len + TLS13_CONTENT_TYPE_LEN + TLS13_TAG_LEN
    }
}

impl<C: AeadInPlace + Send + Sync> MessageDecrypter for GcmCrypter<C> {
    fn decrypt<'a>(
        &mut self,
        mut msg: InboundOpaqueMessage<'a>,
        seq: u64,
    ) -> Result<InboundPlainMessage<'a>, rustls::Error> {
        let payload = &mut msg.payload;
        if payload.len() < TLS13_TAG_LEN {
            return Err(rustls::Error::DecryptError);
        }
        let aad = make_tls13_aad(payload.len());
        let split = payload.len() - TLS13_TAG_LEN;
        let (ciphertext, tag_bytes) = payload.split_at_mut(split);
        let nonce = Nonce::new(&self.iv, seq);
        self.cipher
            .decrypt_in_place_detached(
                aes_gcm::Nonce::from_slice(&nonce.0),
                &aad,
                ciphertext,
                aes_gcm::Tag::from_slice(tag_bytes),
            )
            .map_err(|_| rustls::Error::DecryptError)?;
        payload.truncate(split);
        msg.into_tls13_unpadded_message()
    }
}

// --- Key Exchange Groups (X25519 & P-256) -----------------------------------------------------

#[derive(Debug)]
struct X25519Group;
#[derive(Debug)]
struct Secp256r1Group;

const X25519_GROUP: X25519Group = X25519Group;
const SECP256R1_GROUP: Secp256r1Group = Secp256r1Group;

impl SupportedKxGroup for X25519Group {
    fn start(&self) -> Result<Box<dyn ActiveKeyExchange>, rustls::Error> {
        let mut seed = [0u8; 32];
        getrandom::fill(&mut seed).map_err(|_| rustls::Error::from(GetRandomFailed))?;
        let secret = X25519StaticSecret::from(seed);
        let public = X25519PublicKey::from(&secret);
        Ok(Box::new(X25519Active {
            secret,
            public_bytes: public.to_bytes(),
        }))
    }

    fn name(&self) -> NamedGroup {
        NamedGroup::X25519
    }
}

struct X25519Active {
    secret: X25519StaticSecret,
    public_bytes: [u8; 32],
}

impl ActiveKeyExchange for X25519Active {
    fn complete(self: Box<Self>, peer_pub_key: &[u8]) -> Result<SharedSecret, rustls::Error> {
        let peer_bytes: [u8; 32] = peer_pub_key
            .try_into()
            .map_err(|_| rustls::Error::PeerMisbehaved(rustls::PeerMisbehaved::InvalidKeyShare))?;
        let shared = self.secret.diffie_hellman(&X25519PublicKey::from(peer_bytes));
        Ok(SharedSecret::from(shared.as_bytes().as_slice()))
    }

    fn pub_key(&self) -> &[u8] {
        &self.public_bytes
    }

    fn group(&self) -> NamedGroup {
        NamedGroup::X25519
    }
}

impl SupportedKxGroup for Secp256r1Group {
    fn start(&self) -> Result<Box<dyn ActiveKeyExchange>, rustls::Error> {
        use p256::elliptic_curve::sec1::ToEncodedPoint as _;

        let mut bytes = [0u8; 32];
        let secret = loop {
            getrandom::fill(&mut bytes).map_err(|_| rustls::Error::from(GetRandomFailed))?;
            if let Ok(key) = P256SecretKey::from_slice(&bytes) {
                break key;
            }
        };
        let public_bytes = secret.public_key().to_encoded_point(false).as_bytes().to_vec();
        Ok(Box::new(Secp256r1Active {
            secret,
            public_bytes,
        }))
    }

    fn name(&self) -> NamedGroup {
        NamedGroup::secp256r1
    }
}

struct Secp256r1Active {
    secret: P256SecretKey,
    public_bytes: Vec<u8>,
}

impl ActiveKeyExchange for Secp256r1Active {
    fn complete(self: Box<Self>, peer_pub_key: &[u8]) -> Result<SharedSecret, rustls::Error> {
        let peer_public = p256::PublicKey::from_sec1_bytes(peer_pub_key)
            .map_err(|_| rustls::Error::PeerMisbehaved(rustls::PeerMisbehaved::InvalidKeyShare))?;
        let shared = p256::ecdh::diffie_hellman(
            self.secret.to_nonzero_scalar(),
            peer_public.as_affine(),
        );
        Ok(SharedSecret::from(shared.raw_secret_bytes().as_slice()))
    }

    fn pub_key(&self) -> &[u8] {
        &self.public_bytes
    }

    fn group(&self) -> NamedGroup {
        NamedGroup::secp256r1
    }
}

// --- KeyProvider & RSA SigningKey -------------------------------------------------------------

#[derive(Debug)]
struct AdbKeyProvider;

impl KeyProvider for AdbKeyProvider {
    fn load_private_key(
        &self,
        key_der: PrivateKeyDer<'static>,
    ) -> Result<Arc<dyn SigningKey>, rustls::Error> {
        use rsa::pkcs8::DecodePrivateKey as _;

        let PrivateKeyDer::Pkcs8(pkcs8) = key_der else {
            return Err(rustls::Error::General(
                "only PKCS#8 RSA private keys are supported".to_owned(),
            ));
        };
        let private_key = PrivateKey::from_pkcs8_der(pkcs8.secret_pkcs8_der())
            .map_err(|err| rustls::Error::General(format!("invalid PKCS#8 RSA key: {err}")))?;
        Ok(Arc::new(RsaSigningKey(Arc::new(private_key))))
    }
}

#[derive(Debug)]
struct RsaSigningKey(Arc<PrivateKey>);

impl SigningKey for RsaSigningKey {
    fn choose_scheme(&self, offered: &[SignatureScheme]) -> Option<Box<dyn Signer>> {
        const PREFERRED: &[SignatureScheme] = &[
            SignatureScheme::RSA_PSS_SHA256,
            SignatureScheme::RSA_PSS_SHA384,
            SignatureScheme::RSA_PSS_SHA512,
            SignatureScheme::RSA_PKCS1_SHA256,
        ];
        for &scheme in PREFERRED {
            if offered.contains(&scheme) {
                return Some(Box::new(RsaSigner {
                    key: Arc::clone(&self.0),
                    scheme,
                }));
            }
        }
        None
    }

    fn algorithm(&self) -> SignatureAlgorithm {
        SignatureAlgorithm::RSA
    }
}

#[derive(Debug)]
struct RsaSigner {
    key: Arc<PrivateKey>,
    scheme: SignatureScheme,
}

impl Signer for RsaSigner {
    fn sign(&self, message: &[u8]) -> Result<Vec<u8>, rustls::Error> {
        use rsa::signature::RandomizedSigner as _;
        use rsa::signature::SignatureEncoding as _;
        use rsa::signature::Signer as _;

        let key = (*self.key).clone();
        match self.scheme {
            SignatureScheme::RSA_PSS_SHA256 => {
                let mut rng = GetrandomTryRng;
                pss::SigningKey::<Sha256>::new(key)
                    .try_sign_with_rng(&mut rng, message)
                    .map(|sig| sig.to_vec())
                    .map_err(|err| rustls::Error::General(err.to_string()))
            }
            SignatureScheme::RSA_PSS_SHA384 => {
                let mut rng = GetrandomTryRng;
                pss::SigningKey::<Sha384>::new(key)
                    .try_sign_with_rng(&mut rng, message)
                    .map(|sig| sig.to_vec())
                    .map_err(|err| rustls::Error::General(err.to_string()))
            }
            SignatureScheme::RSA_PSS_SHA512 => {
                let mut rng = GetrandomTryRng;
                pss::SigningKey::<Sha512>::new(key)
                    .try_sign_with_rng(&mut rng, message)
                    .map(|sig| sig.to_vec())
                    .map_err(|err| rustls::Error::General(err.to_string()))
            }
            SignatureScheme::RSA_PKCS1_SHA256 => pkcs1v15::SigningKey::<Sha256>::new(key)
                .try_sign(message)
                .map(|sig| sig.to_vec())
                .map_err(|err| rustls::Error::General(err.to_string())),
            _ => Err(rustls::Error::General("unsupported RSA signature scheme".to_owned())),
        }
    }

    fn scheme(&self) -> SignatureScheme {
        self.scheme
    }
}

struct GetrandomTryRng;

impl rand_core::TryRng for GetrandomTryRng {
    type Error = getrandom::Error;

    fn try_next_u32(&mut self) -> Result<u32, Self::Error> {
        let mut buf = [0u8; 4];
        self.try_fill_bytes(&mut buf)?;
        Ok(u32::from_le_bytes(buf))
    }

    fn try_next_u64(&mut self) -> Result<u64, Self::Error> {
        let mut buf = [0u8; 8];
        self.try_fill_bytes(&mut buf)?;
        Ok(u64::from_le_bytes(buf))
    }

    fn try_fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), Self::Error> {
        getrandom::fill(dest)
    }
}

impl rand_core::TryCryptoRng for GetrandomTryRng {}

// --- Handshake Signature Verification ---------------------------------------------------------

static SUPPORTED_VERIFICATION_ALGORITHMS: WebPkiSupportedAlgorithms = WebPkiSupportedAlgorithms {
    all: &[
        RSA_PSS_SHA256,
        RSA_PSS_SHA384,
        RSA_PSS_SHA512,
        RSA_PKCS1_SHA256,
        RSA_PKCS1_SHA384,
        RSA_PKCS1_SHA512,
        ECDSA_P256_SHA256,
    ],
    mapping: &[
        (SignatureScheme::RSA_PSS_SHA256, &[RSA_PSS_SHA256]),
        (SignatureScheme::RSA_PSS_SHA384, &[RSA_PSS_SHA384]),
        (SignatureScheme::RSA_PSS_SHA512, &[RSA_PSS_SHA512]),
        (SignatureScheme::RSA_PKCS1_SHA256, &[RSA_PKCS1_SHA256]),
        (SignatureScheme::RSA_PKCS1_SHA384, &[RSA_PKCS1_SHA384]),
        (SignatureScheme::RSA_PKCS1_SHA512, &[RSA_PKCS1_SHA512]),
        (SignatureScheme::ECDSA_NISTP256_SHA256, &[ECDSA_P256_SHA256]),
    ],
};

#[derive(Debug)]
struct RsaPssSha256Verifier;
#[derive(Debug)]
struct RsaPssSha384Verifier;
#[derive(Debug)]
struct RsaPssSha512Verifier;
#[derive(Debug)]
struct RsaPkcs1Sha256Verifier;
#[derive(Debug)]
struct RsaPkcs1Sha384Verifier;
#[derive(Debug)]
struct RsaPkcs1Sha512Verifier;
#[derive(Debug)]
struct EcdsaP256Sha256Verifier;

const RSA_PSS_SHA256: &dyn SignatureVerificationAlgorithm = &RsaPssSha256Verifier;
const RSA_PSS_SHA384: &dyn SignatureVerificationAlgorithm = &RsaPssSha384Verifier;
const RSA_PSS_SHA512: &dyn SignatureVerificationAlgorithm = &RsaPssSha512Verifier;
const RSA_PKCS1_SHA256: &dyn SignatureVerificationAlgorithm = &RsaPkcs1Sha256Verifier;
const RSA_PKCS1_SHA384: &dyn SignatureVerificationAlgorithm = &RsaPkcs1Sha384Verifier;
const RSA_PKCS1_SHA512: &dyn SignatureVerificationAlgorithm = &RsaPkcs1Sha512Verifier;
const ECDSA_P256_SHA256: &dyn SignatureVerificationAlgorithm = &EcdsaP256Sha256Verifier;

fn verify_rsa_pss<D>(
    public_key: &[u8],
    message: &[u8],
    signature: &[u8],
) -> Result<(), InvalidSignature>
where
    D: rsa::sha2::Digest + rsa::sha2::digest::FixedOutputReset + rsa::pkcs8::AssociatedOid,
{
    use rsa::pkcs1::DecodeRsaPublicKey as _;
    use rsa::signature::Verifier as _;

    let key = PublicKey::from_pkcs1_der(public_key).map_err(|_| InvalidSignature)?;
    let sig = pss::Signature::try_from(signature).map_err(|_| InvalidSignature)?;
    pss::VerifyingKey::<D>::new(key)
        .verify(message, &sig)
        .map_err(|_| InvalidSignature)
}

fn verify_rsa_pkcs1<D>(
    public_key: &[u8],
    message: &[u8],
    signature: &[u8],
) -> Result<(), InvalidSignature>
where
    D: rsa::sha2::Digest + rsa::sha2::digest::FixedOutputReset + rsa::pkcs8::AssociatedOid,
{
    use rsa::pkcs1::DecodeRsaPublicKey as _;
    use rsa::signature::Verifier as _;

    let key = PublicKey::from_pkcs1_der(public_key).map_err(|_| InvalidSignature)?;
    let sig = pkcs1v15::Signature::try_from(signature).map_err(|_| InvalidSignature)?;
    pkcs1v15::VerifyingKey::<D>::new(key)
        .verify(message, &sig)
        .map_err(|_| InvalidSignature)
}

impl SignatureVerificationAlgorithm for RsaPssSha256Verifier {
    fn public_key_alg_id(&self) -> AlgorithmIdentifier {
        alg_id::RSA_ENCRYPTION
    }

    fn signature_alg_id(&self) -> AlgorithmIdentifier {
        alg_id::RSA_PSS_SHA256
    }

    fn verify_signature(
        &self,
        public_key: &[u8],
        message: &[u8],
        signature: &[u8],
    ) -> Result<(), InvalidSignature> {
        verify_rsa_pss::<Sha256>(public_key, message, signature)
    }
}

impl SignatureVerificationAlgorithm for RsaPssSha384Verifier {
    fn public_key_alg_id(&self) -> AlgorithmIdentifier {
        alg_id::RSA_ENCRYPTION
    }

    fn signature_alg_id(&self) -> AlgorithmIdentifier {
        alg_id::RSA_PSS_SHA384
    }

    fn verify_signature(
        &self,
        public_key: &[u8],
        message: &[u8],
        signature: &[u8],
    ) -> Result<(), InvalidSignature> {
        verify_rsa_pss::<Sha384>(public_key, message, signature)
    }
}

impl SignatureVerificationAlgorithm for RsaPssSha512Verifier {
    fn public_key_alg_id(&self) -> AlgorithmIdentifier {
        alg_id::RSA_ENCRYPTION
    }

    fn signature_alg_id(&self) -> AlgorithmIdentifier {
        alg_id::RSA_PSS_SHA512
    }

    fn verify_signature(
        &self,
        public_key: &[u8],
        message: &[u8],
        signature: &[u8],
    ) -> Result<(), InvalidSignature> {
        verify_rsa_pss::<Sha512>(public_key, message, signature)
    }
}

impl SignatureVerificationAlgorithm for RsaPkcs1Sha256Verifier {
    fn public_key_alg_id(&self) -> AlgorithmIdentifier {
        alg_id::RSA_ENCRYPTION
    }

    fn signature_alg_id(&self) -> AlgorithmIdentifier {
        alg_id::RSA_PKCS1_SHA256
    }

    fn verify_signature(
        &self,
        public_key: &[u8],
        message: &[u8],
        signature: &[u8],
    ) -> Result<(), InvalidSignature> {
        verify_rsa_pkcs1::<Sha256>(public_key, message, signature)
    }
}

impl SignatureVerificationAlgorithm for RsaPkcs1Sha384Verifier {
    fn public_key_alg_id(&self) -> AlgorithmIdentifier {
        alg_id::RSA_ENCRYPTION
    }

    fn signature_alg_id(&self) -> AlgorithmIdentifier {
        alg_id::RSA_PKCS1_SHA384
    }

    fn verify_signature(
        &self,
        public_key: &[u8],
        message: &[u8],
        signature: &[u8],
    ) -> Result<(), InvalidSignature> {
        verify_rsa_pkcs1::<Sha384>(public_key, message, signature)
    }
}

impl SignatureVerificationAlgorithm for RsaPkcs1Sha512Verifier {
    fn public_key_alg_id(&self) -> AlgorithmIdentifier {
        alg_id::RSA_ENCRYPTION
    }

    fn signature_alg_id(&self) -> AlgorithmIdentifier {
        alg_id::RSA_PKCS1_SHA512
    }

    fn verify_signature(
        &self,
        public_key: &[u8],
        message: &[u8],
        signature: &[u8],
    ) -> Result<(), InvalidSignature> {
        verify_rsa_pkcs1::<Sha512>(public_key, message, signature)
    }
}

impl SignatureVerificationAlgorithm for EcdsaP256Sha256Verifier {
    fn public_key_alg_id(&self) -> AlgorithmIdentifier {
        alg_id::ECDSA_P256
    }

    fn signature_alg_id(&self) -> AlgorithmIdentifier {
        alg_id::ECDSA_SHA256
    }

    fn verify_signature(
        &self,
        public_key: &[u8],
        message: &[u8],
        signature: &[u8],
    ) -> Result<(), InvalidSignature> {
        use p256::ecdsa::signature::Verifier as _;

        let key = P256VerifyingKey::from_sec1_bytes(public_key).map_err(|_| InvalidSignature)?;
        let sig = P256DerSignature::from_bytes(signature).map_err(|_| InvalidSignature)?;
        key.verify(message, &sig).map_err(|_| InvalidSignature)
    }
}
