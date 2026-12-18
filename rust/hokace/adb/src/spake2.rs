//! Pure-Rust port of BoringSSL's `spake25519` SPAKE2 variant.
//!
//! ADB wireless pairing uses BoringSSL's `SPAKE2_CTX` with Curve25519, custom `M` and `N`
//! generator points, BoringSSL's cofactor-clearing password scalar adjustment, and 64-bit
//! little-endian length-prefixed SHA-512 transcript hashing.

use curve25519_dalek::edwards::CompressedEdwardsY;
use curve25519_dalek::edwards::EdwardsPoint;
use curve25519_dalek::scalar::Scalar;
use sha2::Sha512;
use thiserror::Error;

/// Client role name passed to `SPAKE2_CTX_new` by `adbd` and `AdbSpake2` (includes trailing NUL).
pub const ADB_PAIR_CLIENT_NAME: &[u8] = b"adb pair client\0";

/// Server role name passed to `SPAKE2_CTX_new` by `adbd` and `AdbSpake2` (includes trailing NUL).
pub const ADB_PAIR_SERVER_NAME: &[u8] = b"adb pair server\0";

/// Length of an encoded SPAKE2 message on Curve25519.
pub const MESSAGE_SIZE: usize = 32;

/// Length of the derived SPAKE2 key material (SHA-512 digest).
pub const KEY_SIZE: usize = 64;

// BoringSSL `crypto/curve25519/spake25519.cc`: encoded Edwards point N.
const N_BYTES: [u8; 32] = [
    0x10, 0xe3, 0xdf, 0x0a, 0xe3, 0x7d, 0x8e, 0x7a, 0x99, 0xb5, 0xfe, 0x74, 0xb4, 0x46, 0x72, 0x10,
    0x3d, 0xbd, 0xdc, 0xbd, 0x06, 0xaf, 0x68, 0x0d, 0x71, 0x32, 0x9a, 0x11, 0x69, 0x3b, 0xc7, 0x78,
];

// BoringSSL `crypto/curve25519/spake25519.cc`: encoded Edwards point M.
const M_BYTES: [u8; 32] = [
    0x5a, 0xda, 0x7e, 0x4b, 0xf6, 0xdd, 0xd9, 0xad, 0xb6, 0x62, 0x6d, 0x32, 0x13, 0x1c, 0x6b, 0x5c,
    0x51, 0xa1, 0xe3, 0x47, 0xa3, 0x47, 0x8f, 0x53, 0xcf, 0xcf, 0x44, 0x1b, 0x88, 0xee, 0xd1, 0x2e,
];

/// Role in a SPAKE2 key exchange.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// Initiator (`spake2_role_alice`, masks with `M`).
    Alice,
    /// Responder (`spake2_role_bob`, masks with `N`).
    Bob,
}

/// Errors produced by [`Spake2`].
#[must_use]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum Spake2Error {
    /// Failed to obtain OS randomness for the ephemeral scalar.
    #[error("failed to generate random ephemeral scalar")]
    RandomnessFailed,
    /// Peer's SPAKE2 message was not 32 bytes or did not decode to a valid Curve25519 point.
    #[error("invalid peer SPAKE2 message")]
    InvalidPeerMessage,
}

/// BoringSSL-compatible `spake25519` state machine.
#[derive(Debug, Clone)]
pub struct Spake2 {
    role: Role,
    my_name: Vec<u8>,
    their_name: Vec<u8>,
    ephemeral_scalar: Scalar,
    password_div_8: Scalar,
    password_hash: [u8; KEY_SIZE],
    my_msg: [u8; MESSAGE_SIZE],
}

impl Spake2 {
    /// Starts a new SPAKE2 exchange using OS randomness for the ephemeral scalar.
    pub fn try_new(
        role: Role,
        my_name: &[u8],
        their_name: &[u8],
        password: &[u8],
    ) -> Result<Self, Spake2Error> {
        let mut ephemeral = [0u8; 64];
        getrandom::fill(&mut ephemeral).map_err(|_| Spake2Error::RandomnessFailed)?;
        Ok(Self::new_with_ephemeral(
            role, my_name, their_name, password, &ephemeral,
        ))
    }

    /// Starts a new SPAKE2 exchange with an explicit 64-byte ephemeral seed.
    ///
    /// Intended for deterministic test vectors; production callers should use [`Spake2::try_new`].
    #[must_use]
    pub fn new_with_ephemeral(
        role: Role,
        my_name: &[u8],
        their_name: &[u8],
        password: &[u8],
        ephemeral_seed: &[u8; 64],
    ) -> Self {
        use sha2::Digest as _;

        let ephemeral_scalar = Scalar::from_bytes_mod_order_wide(ephemeral_seed);
        // BoringSSL multiplies the reduced ephemeral scalar by the cofactor (8) so it clears
        // small-order components on the peer's point. Since G has prime order L, (8 * r) * G =
        // 8 * (r * G).
        let p = EdwardsPoint::mul_base(&ephemeral_scalar).mul_by_cofactor();

        let password_hash: [u8; KEY_SIZE] = Sha512::digest(password).into(); // lgtm[rust/weak-sensitive-data-hashing] SPAKE2/ADB protocol uses SHA-512
        let pw_scalar = Scalar::from_bytes_mod_order_wide(&password_hash);
        // BoringSSL adjusts `pw_scalar` by multiples of L until it is divisible by 8 (keeping it
        // < 8*L). Multiplying M or N by that adjusted scalar `8 * t` equals `t * (8 * M)` where
        // `t = pw_scalar * 8^-1 mod L`.
        let eight_inv = Scalar::from(8u8).invert();
        let password_div_8 = pw_scalar * eight_inv;

        let my_base = match role {
            Role::Alice => point_m(),
            Role::Bob => point_n(),
        };
        let mask = my_base.mul_by_cofactor() * password_div_8;
        let my_msg = (p + mask).compress().to_bytes();

        Self {
            role,
            my_name: my_name.to_vec(),
            their_name: their_name.to_vec(),
            ephemeral_scalar,
            password_div_8,
            password_hash,
            my_msg,
        }
    }

    /// Returns our 32-byte SPAKE2 message to send to the peer.
    #[must_use]
    pub fn message(&self) -> &[u8; MESSAGE_SIZE] {
        &self.my_msg
    }

    /// Processes the peer's 32-byte SPAKE2 message and returns the 64-byte shared key material.
    pub fn process(self, their_msg: &[u8]) -> Result<[u8; KEY_SIZE], Spake2Error> {
        use sha2::Digest as _;

        let their_bytes: [u8; MESSAGE_SIZE] =
            their_msg.try_into().map_err(|_| Spake2Error::InvalidPeerMessage)?;
        let q_star = CompressedEdwardsY(their_bytes)
            .decompress()
            .ok_or(Spake2Error::InvalidPeerMessage)?;

        let their_base = match self.role {
            Role::Alice => point_n(),
            Role::Bob => point_m(),
        };
        let peers_mask = their_base.mul_by_cofactor() * self.password_div_8;
        let q_ext = q_star - peers_mask;

        // BoringSSL computes `(8 * r) * Q_ext = r * (8 * Q_ext)`.
        let dh_shared = (q_ext.mul_by_cofactor() * self.ephemeral_scalar)
            .compress()
            .to_bytes();

        let mut hasher = Sha512::new();
        match self.role {
            Role::Alice => {
                update_with_length_prefix(&mut hasher, &self.my_name);
                update_with_length_prefix(&mut hasher, &self.their_name);
                update_with_length_prefix(&mut hasher, &self.my_msg);
                update_with_length_prefix(&mut hasher, &their_bytes);
            }
            Role::Bob => {
                update_with_length_prefix(&mut hasher, &self.their_name);
                update_with_length_prefix(&mut hasher, &self.my_name);
                update_with_length_prefix(&mut hasher, &their_bytes);
                update_with_length_prefix(&mut hasher, &self.my_msg);
            }
        }
        update_with_length_prefix(&mut hasher, &dh_shared);
        update_with_length_prefix(&mut hasher, &self.password_hash);

        Ok(hasher.finalize().into())
    }
}

fn point_n() -> EdwardsPoint {
    CompressedEdwardsY(N_BYTES)
        .decompress()
        .expect("BoringSSL N point is a valid Edwards point")
}

fn point_m() -> EdwardsPoint {
    CompressedEdwardsY(M_BYTES)
        .decompress()
        .expect("BoringSSL M point is a valid Edwards point")
}

fn update_with_length_prefix(hasher: &mut Sha512, data: &[u8]) {
    use sha2::Digest as _;

    let len_le = (data.len() as u64).to_le_bytes();
    hasher.update(len_le);
    hasher.update(data);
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
    fn alice_and_bob_derive_matching_key_for_adb_names() {
        let password = b"123456\x00\x01\x02\x03"; // lgtm[rust/hard-coded-cryptographic-value] test fixture
        let alice = Spake2::try_new(
            Role::Alice,
            ADB_PAIR_CLIENT_NAME,
            ADB_PAIR_SERVER_NAME,
            password,
        )
        .expect("alice init");
        let bob = Spake2::try_new(
            Role::Bob,
            ADB_PAIR_SERVER_NAME,
            ADB_PAIR_CLIENT_NAME,
            password,
        )
        .expect("bob init");

        let alice_msg = *alice.message();
        let bob_msg = *bob.message();
        let alice_key = alice.process(&bob_msg).expect("alice process");
        let bob_key = bob.process(&alice_msg).expect("bob process");
        assert_eq!(alice_key, bob_key);
    }

    #[test]
    fn mismatched_passwords_yield_different_keys() {
        let alice = Spake2::new_with_ephemeral(
            Role::Alice,
            b"alice",
            b"bob",
            b"password", // lgtm[rust/hard-coded-cryptographic-value] test fixture
            &[0x11; 64],
        );
        let bob = Spake2::new_with_ephemeral(
            Role::Bob,
            b"bob",
            b"alice",
            b"wrong password", // lgtm[rust/hard-coded-cryptographic-value] test fixture
            &[0x22; 64],
        );
        let alice_msg = *alice.message();
        let bob_msg = *bob.message();
        let alice_key = alice.process(&bob_msg).expect("alice process");
        let bob_key = bob.process(&alice_msg).expect("bob process");
        assert_ne!(alice_key, bob_key);
    }

    #[test]
    fn mismatched_names_yield_different_keys() {
        let alice = Spake2::new_with_ephemeral(
            Role::Alice,
            b"alice",
            b"charlie",
            b"password", // lgtm[rust/hard-coded-cryptographic-value] test fixture
            &[0x11; 64],
        );
        let bob = Spake2::new_with_ephemeral(
            Role::Bob,
            b"bob",
            b"charlie",
            b"password", // lgtm[rust/hard-coded-cryptographic-value] test fixture
            &[0x22; 64],
        );
        let alice_msg = *alice.message();
        let bob_msg = *bob.message();
        let alice_key = alice.process(&bob_msg).expect("alice process");
        let bob_key = bob.process(&alice_msg).expect("bob process");
        assert_ne!(alice_key, bob_key);
    }

    #[test]
    fn deterministic_vector_is_stable() {
        let alice = Spake2::new_with_ephemeral(
            Role::Alice,
            ADB_PAIR_CLIENT_NAME,
            ADB_PAIR_SERVER_NAME,
            b"482910", // lgtm[rust/hard-coded-cryptographic-value] test fixture
            &[0x42; 64],
        );
        let bob = Spake2::new_with_ephemeral(
            Role::Bob,
            ADB_PAIR_SERVER_NAME,
            ADB_PAIR_CLIENT_NAME,
            b"482910", // lgtm[rust/hard-coded-cryptographic-value] test fixture
            &[0x73; 64],
        );
        let alice_msg = *alice.message();
        let bob_msg = *bob.message();
        assert_eq!(alice_msg.len(), 32);
        assert_eq!(bob_msg.len(), 32);
        let alice_key = alice.process(&bob_msg).expect("alice process");
        let bob_key = bob.process(&alice_msg).expect("bob process");
        assert_eq!(alice_key, bob_key);
    }

    #[test]
    fn matches_boringssl_20250114_arm64_alice_and_bob_vectors() {
        // Provenance: captured live from BoringSSL 20250114 (`libcrypto_static.a` used by
        // `libhokace_adb.so`) running on Redmi Note 9 Pro (`ebad528e`, arm64-v8a).
        let alice = Spake2::new_with_ephemeral(
            Role::Alice,
            ADB_PAIR_CLIENT_NAME,
            ADB_PAIR_SERVER_NAME,
            b"482910\x11\x22\x33\x44", // lgtm[rust/hard-coded-cryptographic-value] test vector fixture
            &[0x42; 64],
        );
        assert_eq!(
            alice.message().as_slice(),
            decode_hex("d1c5c1ca6c5caa5ce34b6aa35bde79c3fdd04fc81b216a9506a3f64a5ce90749")
                .as_slice()
        );
        let bssl_bob_msg =
            decode_hex("0286995c0c55389adcad2b82b11e1f47d11e009bc22ce56b45d97da17ccaa4e1");
        let alice_shared = alice.process(&bssl_bob_msg).expect("alice process");
        assert_eq!(
            alice_shared.as_slice(),
            decode_hex(
                "aabe18c0a807304a42a5822e477883064f14441b2db2a995b55a4c2dc934822fd291e761a6e471ed429fae08a21e1063eca9862e16f210b03d1b00f2703d3784"
            )
            .as_slice()
        );

        let bob = Spake2::new_with_ephemeral(
            Role::Bob,
            ADB_PAIR_SERVER_NAME,
            ADB_PAIR_CLIENT_NAME,
            b"917304\xaa\xbb\xcc\xdd", // lgtm[rust/hard-coded-cryptographic-value] test vector fixture
            &[0x73; 64],
        );
        assert_eq!(
            bob.message().as_slice(),
            decode_hex("9c48d0e28136c9916fbe8a91d075b9907f571a2a789126ad7f462f11a7dfd6cb")
                .as_slice()
        );
        let bssl_alice_msg =
            decode_hex("5ce43d39fa70ea7667f31a5e9725e7c7606c1a22655acfeb817194ef9da1d82a");
        let bob_shared = bob.process(&bssl_alice_msg).expect("bob process");
        assert_eq!(
            bob_shared.as_slice(),
            decode_hex(
                "5556c786fac1fdf138974655efec45779d744b1c2d8e81b2425bbced12e39a577c5b993ac69c2501cdcdf0af3f5d3a805c7b0baf8dd51e4ffda15622df73e0ce"
            )
            .as_slice()
        );
    }

    #[test]
    fn rejects_invalid_message_length_or_off_curve_point() {
        let alice = Spake2::new_with_ephemeral(
            Role::Alice,
            ADB_PAIR_CLIENT_NAME,
            ADB_PAIR_SERVER_NAME,
            b"123456", // lgtm[rust/hard-coded-cryptographic-value] test fixture
            &[0x11; 64],
        );
        assert_eq!(
            alice.clone().process(&[0u8; 31]),
            Err(Spake2Error::InvalidPeerMessage)
        );
        // y = 2 is not on Edwards25519 (x^2 = (y^2 - 1)/(d*y^2 + 1) has no square root mod p).
        let mut off_curve = [0u8; 32];
        off_curve[0] = 2;
        assert_eq!(alice.process(&off_curve), Err(Spake2Error::InvalidPeerMessage));
    }
}
