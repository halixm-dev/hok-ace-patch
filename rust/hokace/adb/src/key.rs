//! RSA-2048 ADB identity key (`adbkey.pk8`), AOSP public key encoding, and X.509 certificate.

use crate::der;
use rand_core::TryCryptoRng;
use rand_core::TryRng;
use rsa::BoxedUint;
use rsa::Pkcs1v15Sign;
use rsa::PrivateKey;
use rsa::PublicKey;
use rsa::traits::PublicKeyParts;
use rustls_pki_types::CertificateDer;
use rustls_pki_types::PrivateKeyDer;
use rustls_pki_types::PrivatePkcs8KeyDer;
use sha1::Sha1;
use sha2::Sha256;
use std::fs;
use std::io;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use thiserror::Error;

static LOAD_LOCK: Mutex<()> = Mutex::new(());
static PARTIAL_SEQUENCE: AtomicU64 = AtomicU64::new(0);

/// Key name shown in Android's Wireless debugging paired devices list.
pub const DEFAULT_NAME: &str = "hokace-patcher";

const FILE_NAME: &str = "adbkey.pk8";
const MODULUS_BITS: usize = 2048;
const MODULUS_BYTES: usize = MODULUS_BITS / 8;
const PUBLIC_KEY_STRUCT_BYTES: usize = 524;

/// Errors produced when loading, generating, encoding, or signing with [`AdbKey`].
#[must_use]
#[derive(Debug, Error)]
pub enum KeyError {
    #[error("I/O error: {0}")]
    Io(#[from] io::Error),
    #[error("RSA operation failed: {0}")]
    Rsa(#[from] rsa::Error),
    #[error("PKCS#8 encoding failed: {0}")]
    Pkcs8(#[from] rsa::pkcs8::Error),
    #[error("SPKI encoding failed: {0}")]
    Spki(#[from] rsa::pkcs8::spki::Error),
    #[error("RSA modulus exceeds 2048 bits")]
    InvalidModulusSize,
}

/// An RSA-2048 ADB key pair.
#[derive(Clone)]
pub struct AdbKey {
    private_key: PrivateKey,
    public_key: PublicKey,
    adb_public_key: Vec<u8>,
    certificate_der: CertificateDer<'static>,
    pkcs8_der: Vec<u8>,
}

impl AdbKey {
    /// Returns whether `adbkey.pk8` already exists in `directory`.
    #[must_use]
    pub fn exists(directory: &Path) -> bool {
        directory.join(FILE_NAME).is_file()
    }

    /// Loads `adbkey.pk8` from `directory`, or generates and persists a new RSA-2048 key pair.
    pub fn load(directory: &Path) -> Result<Self, KeyError> {
        use rsa::pkcs8::DecodePrivateKey as _;

        // Serialize first-time generation so overlapping pairing threads in one process
        // (Android inline replies) share the key that ends up on disk.
        let _guard = LOAD_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let path = directory.join(FILE_NAME);
        if path.is_file()
            && let Ok(bytes) = fs::read(&path)
            && let Ok(private_key) = PrivateKey::from_pkcs8_der(&bytes)
        {
            return Self::try_from_private_key(private_key);
        }

        let key = Self::generate()?;
        fs::create_dir_all(directory)?;
        let partial = directory.join(format!(
            "{FILE_NAME}.{}.{}.new",
            std::process::id(),
            PARTIAL_SEQUENCE.fetch_add(1, Ordering::Relaxed)
        ));
        fs::write(&partial, &key.pkcs8_der)?;
        // On Windows `fs::rename` fails if the destination exists (e.g., a corrupt `adbkey.pk8`).
        // On Unix it replaces the destination atomically.
        #[cfg(windows)]
        if path.exists() {
            fs::remove_file(&path)?;
        }
        if let Err(error) = fs::rename(&partial, &path) {
            let _ = fs::remove_file(&partial);
            return Err(error.into());
        }
        Ok(key)
    }

    /// Generates an ephemeral in-memory RSA-2048 key pair (useful for tests).
    pub fn generate() -> Result<Self, KeyError> {
        let mut rng = GetrandomRng;
        let private_key = PrivateKey::new(&mut rng, MODULUS_BITS)?;
        Self::try_from_private_key(private_key)
    }

    /// Wraps an existing RSA-2048 private key.
    pub fn try_from_private_key(private_key: PrivateKey) -> Result<Self, KeyError> {
        use rsa::pkcs8::EncodePrivateKey as _;

        let public_key = PublicKey::from(&private_key);
        let adb_public_key = encode_adb_public_key(&public_key, DEFAULT_NAME)?;
        let certificate_der = build_self_signed_certificate(&public_key, &private_key)?;
        let pkcs8_der = private_key.to_pkcs8_der()?.as_bytes().to_vec();
        Ok(Self {
            private_key,
            public_key,
            adb_public_key,
            certificate_der,
            pkcs8_der,
        })
    }

    /// Returns the RSA public key.
    #[must_use]
    pub fn public_key(&self) -> &PublicKey {
        &self.public_key
    }

    /// Returns the AOSP `android_pubkey_encode` Base64 payload (`"<b64> hokace-patcher\0"`).
    #[must_use]
    pub fn adb_public_key(&self) -> &[u8] {
        &self.adb_public_key
    }

    /// Returns a cloned minimal self-signed X.509 v3 DER certificate for TLS 1.3 client auth.
    #[must_use]
    pub fn to_certificate_der(&self) -> CertificateDer<'static> {
        self.certificate_der.clone()
    }

    /// Returns a cloned PKCS#8 private key for `rustls`.
    #[must_use]
    pub fn to_private_key_der(&self) -> PrivateKeyDer<'static> {
        PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(self.pkcs8_der.clone()))
    }

    /// Signs a 20-byte legacy ADB `AUTH` token with RSASSA-PKCS1-v1_5 SHA-1 padding.
    pub fn sign_auth_token(&self, token: &[u8]) -> Result<Vec<u8>, KeyError> {
        let sig = self
            .private_key
            .sign(Pkcs1v15Sign::new::<Sha1>(), token)?;
        Ok(sig)
    }
}

/// Encodes `public_key` in AOSP's `android_pubkey_encode` format: 524-byte LE struct, Base64,
/// followed by `" <name>\0"`.
pub fn encode_adb_public_key(public_key: &PublicKey, name: &str) -> Result<Vec<u8>, KeyError> {
    use base64::Engine as _;
    use base64::engine::general_purpose::STANDARD;

    let modulus = public_key.n();
    let n_le = boxed_uint_to_le_256(modulus)?;

    // n0inv = -(n^-1) mod 2^32 using Newton's method.
    let n0 = u32::from_le_bytes([n_le[0], n_le[1], n_le[2], n_le[3]]);
    let mut inv = 1u32;
    for _ in 0..5 {
        inv = inv.wrapping_mul(2u32.wrapping_sub(n0.wrapping_mul(inv)));
    }
    let n0inv = inv.wrapping_neg();

    // rr = (2^2048)^2 mod n = 2^4096 mod n.
    let rr = two_to_4096_mod(modulus)?;
    let rr_le = boxed_uint_to_le_256(&rr)?;

    let exponent_bytes = public_key.e().to_le_bytes();
    let mut exponent = 0u32;
    for (i, &b) in exponent_bytes.iter().take(4).enumerate() {
        exponent |= u32::from(b) << (8 * i);
    }

    let mut raw = Vec::with_capacity(PUBLIC_KEY_STRUCT_BYTES);
    raw.extend_from_slice(&((MODULUS_BYTES / 4) as u32).to_le_bytes());
    raw.extend_from_slice(&n0inv.to_le_bytes());
    raw.extend_from_slice(&n_le);
    raw.extend_from_slice(&rr_le);
    raw.extend_from_slice(&exponent.to_le_bytes());
    debug_assert_eq!(raw.len(), PUBLIC_KEY_STRUCT_BYTES);

    let mut out = STANDARD.encode(&raw).into_bytes();
    out.push(b' ');
    out.extend_from_slice(name.as_bytes());
    out.push(0);
    Ok(out)
}

fn boxed_uint_to_le_256(value: &BoxedUint) -> Result<[u8; MODULUS_BYTES], KeyError> {
    let bytes = value.to_le_bytes_trimmed_vartime();
    if bytes.len() > MODULUS_BYTES {
        return Err(KeyError::InvalidModulusSize);
    }
    let mut out = [0u8; MODULUS_BYTES];
    out[..bytes.len()].copy_from_slice(&bytes);
    Ok(out)
}

fn two_to_4096_mod(modulus: &BoxedUint) -> Result<BoxedUint, KeyError> {
    // 2^4096 requires 4097 bits; round up to 4160 bits (520 bytes, multiple of 64-bit limb).
    const WIDE_BYTES: usize = 520;
    const WIDE_BITS: u32 = (WIDE_BYTES * 8) as u32;
    let mut two_4096_be = [0u8; WIDE_BYTES];
    two_4096_be[WIDE_BYTES - 513] = 1;
    let dividend = BoxedUint::from_be_slice(&two_4096_be, WIDE_BITS)
        .map_err(|_| KeyError::InvalidModulusSize)?;
    let divisor = BoxedUint::from_le_slice(&modulus.to_le_bytes(), WIDE_BITS)
        .map_err(|_| KeyError::InvalidModulusSize)?
        .to_nz()
        .into_option()
        .ok_or(KeyError::InvalidModulusSize)?;
    Ok(dividend.rem_vartime(&divisor))
}

fn build_self_signed_certificate(
    public_key: &PublicKey,
    private_key: &PrivateKey,
) -> Result<CertificateDer<'static>, KeyError> {
    use rsa::pkcs8::EncodePublicKey as _;
    use sha2::Digest as _;

    // sha256WithRSAEncryption: 1.2.840.113549.1.1.11, NULL
    let algorithm = der::sequence(&[
        &der::oid(&[1, 2, 840, 113_549, 1, 1, 11]),
        &der::NULL,
    ]);
    // CN=00
    let name = der::sequence(&[&der::set(&[&der::sequence(&[
        &der::oid(&[2, 5, 4, 3]),
        &der::utf8("00"),
    ])])]);
    // 1970 to 2047, matching AdbKey.kt (adbd ignores certificate dates).
    let validity = der::sequence(&[
        &der::utc_time("700101000000Z"),
        &der::generalized_time("20470101000000Z"),
    ]);
    let spki = public_key.to_public_key_der()?;

    let tbs = der::sequence(&[
        &der::explicit(0, &der::integer_u64(2)),
        &der::integer_u64(1),
        &algorithm,
        &name,
        &validity,
        &name,
        spki.as_bytes(),
    ]);

    let digest: [u8; 32] = Sha256::digest(&tbs).into();
    let signature = private_key.sign(Pkcs1v15Sign::new::<Sha256>(), &digest)?;
    let cert_der = der::sequence(&[&tbs, &algorithm, &der::bit_string(&signature)]);
    Ok(CertificateDer::from(cert_der))
}

struct GetrandomRng;

impl TryRng for GetrandomRng {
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

impl TryCryptoRng for GetrandomRng {}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine as _;
    use base64::engine::general_purpose::STANDARD;
    use rsa::traits::PublicKeyParts;

    #[test]
    fn adb_public_key_matches_aosp_struct() {
        let key = AdbKey::generate().expect("generate");
        let encoded = key.adb_public_key();
        let text = std::str::from_utf8(encoded).expect("utf8");
        assert!(text.ends_with(&format!(" {DEFAULT_NAME}\0")));

        let b64 = text.split(' ').next().expect("b64");
        let raw = STANDARD.decode(b64).expect("decode b64");
        assert_eq!(raw.len(), 524);

        let words = u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]);
        assert_eq!(words, 64);

        let n0inv = u32::from_le_bytes([raw[4], raw[5], raw[6], raw[7]]);
        let mod_le = &raw[8..8 + 256];
        assert_eq!(mod_le, key.public_key().n().to_le_bytes().as_ref());

        // n0inv * n mod 2^32 == -1 (0xffffffff).
        let n0 = u32::from_le_bytes([mod_le[0], mod_le[1], mod_le[2], mod_le[3]]);
        assert_eq!(n0inv.wrapping_mul(n0), u32::MAX);

        // rr = 2^4096 mod n.
        let rr_expected = two_to_4096_mod(key.public_key().n()).expect("rr");
        let rr_expected_le = boxed_uint_to_le_256(&rr_expected).expect("rr_le");
        assert_eq!(&raw[264..520], &rr_expected_le);

        let exp = u32::from_le_bytes([raw[520], raw[521], raw[522], raw[523]]);
        assert_eq!(exp, 65537);
    }

    #[test]
    fn auth_signature_verifies_raw_sha1_pkcs1_v15() {
        let key = AdbKey::generate().expect("generate");
        let token: Vec<u8> = (0u8..20).collect();
        let sig = key.sign_auth_token(&token).expect("sign");
        assert_eq!(sig.len(), 256);
        key.public_key()
            .verify(Pkcs1v15Sign::new::<Sha1>(), &token, &sig)
            .expect("verify sha1 pkcs1v15");
    }

    #[test]
    fn key_persists_reloads_and_replaces_corrupt_file() {
        let dir = std::env::temp_dir().join(format!(
            "hokace_adb_key_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        assert!(!AdbKey::exists(&dir));
        let first = AdbKey::load(&dir).expect("first load");
        assert!(AdbKey::exists(&dir));
        let second = AdbKey::load(&dir).expect("second load");
        assert_eq!(first.public_key().n(), second.public_key().n());
        assert_eq!(first.to_certificate_der(), second.to_certificate_der());

        // Overwrite with corrupt bytes and verify load replaces it cleanly even on Windows.
        fs::write(dir.join(FILE_NAME), b"not-a-valid-pkcs8-key").expect("corrupt write");
        let replaced = AdbKey::load(&dir).expect("replace corrupt key");
        assert_ne!(replaced.public_key().n(), first.public_key().n());
        let reloaded = AdbKey::load(&dir).expect("reload replaced key");
        assert_eq!(replaced.public_key().n(), reloaded.public_key().n());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn concurrent_loads_share_one_key() {
        let dir =
            std::env::temp_dir().join(format!("hokace_adb_key_concurrent_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let handles: Vec<_> = (0..4)
            .map(|_| {
                let dir = dir.clone();
                std::thread::spawn(move || {
                    AdbKey::load(&dir)
                        .expect("concurrent load")
                        .to_certificate_der()
                })
            })
            .collect();
        let certs: Vec<_> = handles
            .into_iter()
            .map(|handle| handle.join().expect("join"))
            .collect();
        assert!(certs.windows(2).all(|pair| pair[0] == pair[1]));
        let reloaded = AdbKey::load(&dir).expect("reload");
        assert_eq!(reloaded.to_certificate_der(), certs[0]);
        let _ = fs::remove_dir_all(&dir);
    }
}
