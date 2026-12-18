//! AES-128-GCM pairing cipher keyed by HKDF-SHA256 over the SPAKE2 key material.
//!
//! Matches AOSP's `adb/pairing_auth/aes_128_gcm.cpp` and `PairingCipher` in `AdbPairing.kt`.

use aes_gcm::Aes128Gcm;
use aes_gcm::Nonce;
use aes_gcm::aead::Aead;
use hkdf::Hkdf;
use sha2::Sha256;
use thiserror::Error;

const KEY_BYTES: usize = 16;
const NONCE_BYTES: usize = 12;
const HKDF_INFO: &[u8] = b"adb pairing_auth aes-128-gcm key";

/// Errors produced by [`PairingCipher`] or [`hkdf_sha256`].
#[must_use]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum CipherError {
    /// Requested HKDF output length exceeds RFC 5869 limits.
    #[error("invalid HKDF output length")]
    InvalidHkdfLength,
    /// AES-128-GCM encryption failed.
    #[error("AES-128-GCM encryption failed")]
    EncryptFailed,
    /// AES-128-GCM authentication/decryption failed (typically a wrong pairing code).
    #[error("AES-128-GCM authentication failed")]
    AuthenticationFailed,
}

/// Derives `out.len()` bytes using RFC 5869 HKDF-SHA256.
pub fn hkdf_sha256(
    material: &[u8],
    salt: Option<&[u8]>,
    info: &[u8],
    out: &mut [u8],
) -> Result<(), CipherError> {
    let hkdf = Hkdf::<Sha256>::new(salt.filter(|s| !s.is_empty()), material);
    hkdf.expand(info, out)
        .map_err(|_| CipherError::InvalidHkdfLength)
}

/// Formats a 12-byte little-endian directional nonce from a 64-bit message counter.
#[must_use]
pub fn nonce(sequence: u64) -> [u8; NONCE_BYTES] {
    let mut out = [0u8; NONCE_BYTES]; // lgtm[rust/hard-coded-cryptographic-value] zero-filled counter nonce
    out[..8].copy_from_slice(&sequence.to_le_bytes());
    out
}

/// Stateful AES-128-GCM cipher with independent send/receive sequence counters.
pub struct PairingCipher {
    cipher: Aes128Gcm,
    encrypted: u64,
    decrypted: u64,
}

impl PairingCipher {
    /// Derives the AES-128-GCM key from the 64-byte SPAKE2 shared material.
    pub fn try_new(material: &[u8]) -> Result<Self, CipherError> {
        use aes_gcm::KeyInit as _;

        let mut key = [0u8; KEY_BYTES]; // lgtm[rust/hard-coded-cryptographic-value] overwritten by HKDF below
        hkdf_sha256(material, None, HKDF_INFO, &mut key)?;
        let cipher = Aes128Gcm::new_from_slice(&key).expect("16-byte AES-128 key");
        Ok(Self {
            cipher,
            encrypted: 0,
            decrypted: 0,
        })
    }

    /// Encrypts `plain` using the next outgoing sequence number.
    pub fn encrypt(&mut self, plain: &[u8]) -> Result<Vec<u8>, CipherError> {
        let iv = nonce(self.encrypted);
        let sealed = self
            .cipher
            .encrypt(Nonce::from_slice(&iv), plain)
            .map_err(|_| CipherError::EncryptFailed)?;
        self.encrypted += 1;
        Ok(sealed)
    }

    /// Decrypts and authenticates `sealed` using the next incoming sequence number.
    ///
    /// On authentication failure, the incoming counter is left unchanged.
    pub fn decrypt(&mut self, sealed: &[u8]) -> Result<Vec<u8>, CipherError> {
        let iv = nonce(self.decrypted);
        let plain = self
            .cipher
            .decrypt(Nonce::from_slice(&iv), sealed)
            .map_err(|_| CipherError::AuthenticationFailed)?;
        self.decrypted += 1;
        Ok(plain)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode_hex(hex: &str) -> Vec<u8> {
        (0..hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).expect("valid hex"))
            .collect()
    }

    #[test]
    fn hkdf_matches_rfc5869_vectors() {
        let mut out = [0u8; 42];
        hkdf_sha256(
            &[0x0b; 22],
            Some(&decode_hex("000102030405060708090a0b0c")),
            &decode_hex("f0f1f2f3f4f5f6f7f8f9"),
            &mut out,
        )
        .expect("rfc5869 case 1");
        assert_eq!(
            out.as_slice(),
            decode_hex(
                "3cb25f25faacd57a90434f64d0362f2a2d2d0a90cf1a5a4c5db02d56ecc4c5bf34007208d5b887185865"
            )
            .as_slice()
        );

        let mut out2 = [0u8; 42];
        hkdf_sha256(&[0x0b; 22], None, &[], &mut out2).expect("rfc5869 case 3");
        assert_eq!(
            out2.as_slice(),
            decode_hex(
                "8da4e775a563c18f715f802a063c5a31b8a11f5c5ee1879ec3454e5f3c738d2d9d201395faa4b61a96c8"
            )
            .as_slice()
        );
    }

    #[test]
    fn directional_nonces_and_wrong_code_rejection() {
        assert_eq!(nonce(1), decode_hex("010000000000000000000000").as_slice());

        let mut ours = PairingCipher::try_new(&[7u8; 64]).expect("ours");
        let mut theirs = PairingCipher::try_new(&[7u8; 64]).expect("theirs");
        let first = ours.encrypt(b"one").expect("encrypt one");
        let second = ours.encrypt(b"two").expect("encrypt two");
        assert_ne!(first, second);
        assert_eq!(theirs.decrypt(&first).expect("decrypt one"), b"one");
        assert_eq!(theirs.decrypt(&second).expect("decrypt two"), b"two");

        let mut wrong = PairingCipher::try_new(&[8u8; 64]).expect("wrong");
        let third = ours.encrypt(b"three").expect("encrypt three");
        assert_eq!(wrong.decrypt(&third), Err(CipherError::AuthenticationFailed));
    }
}
