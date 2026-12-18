//! The stable game key, read from the engine folder (port of `GameSigner.kt`).

use std::{fs, path::Path};

use crate::{
    android_stores::{GAME_SIGNER_CERTIFICATE_SHA256, policy::sha256_hex},
    apk_preparation::android::Signer,
    apk_tools::SigningKeyPair,
    scan::PyError,
};

const MAX_PAYLOAD: usize = 65_536;

pub struct GameSigner {
    certificate: Vec<u8>,
    key: SigningKeyPair,
}

fn refusal(message: &str) -> PyError {
    PyError::new("PatchError", message)
}

impl GameSigner {
    pub fn new(engine: &Path) -> Result<Self, PyError> {
        let read = |name: &str| {
            let path = engine.join("key").join(name);
            fs::read(&path).map_err(|error| PyError::os(&error, &path))
        };
        let certificate = read("cert.der")?;
        if sha256_hex(&certificate) != GAME_SIGNER_CERTIFICATE_SHA256 {
            return Err(refusal(
                "Game signing certificate differs from the stable key",
            ));
        }
        let key = SigningKeyPair::new(&read("key.pk8")?)?;
        // A certificate embeds its public key's DER as it is.
        let public = key.public_key_der();
        if !certificate
            .windows(public.len())
            .any(|window| window == public)
        {
            return Err(refusal("Game key and certificate do not match"));
        }
        Ok(Self { certificate, key })
    }
}

impl Signer for GameSigner {
    fn certificate_der(&mut self) -> Result<Vec<u8>, PyError> {
        Ok(self.certificate.clone())
    }

    fn public_key_der(&mut self) -> Result<Vec<u8>, PyError> {
        Ok(self.key.public_key_der().to_vec())
    }

    fn sign(&mut self, data: &[u8]) -> Result<Vec<u8>, PyError> {
        if data.is_empty() || data.len() > MAX_PAYLOAD {
            return Err(refusal("Unsupported signing payload length"));
        }
        Ok(self.key.sign(data))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::android_stores::boundary_fixtures::temp_dir;

    #[test]
    fn only_the_stable_key_signs() {
        let resources = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../resources");
        let mut signer = GameSigner::new(&resources).unwrap();
        assert_eq!(signer.sign(b"digest").unwrap().len(), 256);
        assert!(signer.sign(b"").is_err());

        let engine = temp_dir("game-signer");
        fs::create_dir_all(engine.join("key")).unwrap();
        fs::copy(resources.join("key/key.pk8"), engine.join("key/key.pk8")).unwrap();
        fs::write(engine.join("key/cert.der"), b"another certificate").unwrap();
        assert!(GameSigner::new(&engine).is_err());
    }
}
