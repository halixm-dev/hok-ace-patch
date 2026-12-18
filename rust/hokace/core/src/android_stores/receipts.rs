//! Android `ArtifactReceipts` facade over `crate::run_artifacts`.

use std::path::Path;

use serde_json::Value;

use crate::run_artifacts;

use super::error::StoreError;
use super::policy::sha256_hex;

/// Receipt file name (`build-receipt.json`).
pub const NAME: &str = run_artifacts::RECEIPT_NAME;

/// Maximum strict JSON payload size (16 MiB).
pub const MAX_JSON: usize = run_artifacts::MAX_JSON;

/// Encodes `value` as canonical UTF-8 JSON (ASCII keys sorted, no floats or extra whitespace).
pub fn canonical(value: &Value) -> Result<String, StoreError> {
    let bytes = canonical_bytes(value)?;
    String::from_utf8(bytes).map_err(|e| StoreError::Integrity(e.to_string()))
}

/// Encodes `value` as canonical UTF-8 JSON bytes.
pub fn canonical_bytes(value: &Value) -> Result<Vec<u8>, StoreError> {
    Ok(run_artifacts::canonical_bytes(value)?)
}

/// Returns the lowercase hexadecimal SHA-256 digest of `bytes`.
pub fn digest(bytes: &[u8]) -> String {
    sha256_hex(bytes)
}

/// Computes the schema-1 content identity key for `identity`.
pub fn identity_key(identity: &Value) -> Result<String, StoreError> {
    Ok(run_artifacts::identity_key(identity)?)
}

/// Parses a bounded strict JSON object, rejecting duplicate keys, floats, out-of-range
/// integers, nesting > 32, trailing bytes, and non-object roots.
pub fn parse(bytes: &[u8]) -> Result<Value, StoreError> {
    Ok(run_artifacts::parse_strict_json(bytes)?)
}

/// Validates a portable, normalized relative artifact path.
pub fn relative_path(name: &str) -> Result<&str, StoreError> {
    let _ = run_artifacts::relative_path(&Value::String(name.to_owned()))?;
    Ok(name)
}

/// Computes `{"size", "sha256"}` for `path`.
pub fn file_identity(path: &Path) -> Result<Value, StoreError> {
    Ok(run_artifacts::file_identity(path)?)
}

/// Validates a manifest object mapping relative paths to `{"size", "sha256"}`.
pub fn validate_manifest(manifest: &Value) -> Result<(), StoreError> {
    Ok(run_artifacts::validate_manifest(manifest)?)
}

/// Computes the sorted recursive file manifest for `root`, excluding `exclude`.
pub fn tree_manifest(root: &Path, exclude: &[&str]) -> Result<Value, StoreError> {
    Ok(run_artifacts::tree_manifest(root, exclude)?)
}

/// Verifies the committed `build-receipt.json` and all artifact bytes under `root`.
pub fn verify(
    root: &Path,
    identity: Option<&Value>,
    input_key: Option<&str>,
    stage: Option<&str>,
) -> Result<Value, StoreError> {
    Ok(run_artifacts::verify_receipt(
        root, identity, input_key, stage,
    )?)
}

/// Verifies the receipt under `root` and additionally checks that `link_counter` reports
/// a link count of `1` for both the receipt marker and every artifact in its manifest.
pub fn verify_with_link_counter<F>(
    root: &Path,
    identity: Option<&Value>,
    input_key: Option<&str>,
    stage: Option<&str>,
    mut link_counter: F,
) -> Result<Value, StoreError>
where
    F: FnMut(&Path) -> Result<u64, StoreError>,
{
    let marker = root.join(NAME);
    if link_counter(&marker)? != 1 {
        return Err(StoreError::Receipt(
            "Hard-linked receipt is not immutable".into(),
        ));
    }
    let record = verify(root, identity, input_key, stage)?;
    if let Some(artifacts) = record["artifacts"].as_object() {
        for name in artifacts.keys() {
            if link_counter(&root.join(name))? != 1 {
                return Err(StoreError::Receipt(format!(
                    "Hard-linked artifact is not immutable: {name}"
                )));
            }
        }
    }
    Ok(record)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    use serde_json::json;

    use super::*;
    use crate::android_stores::durable_files::delete_tree;

    const VECTORS_JSON: &str =
        include_str!("../../../../../tools/research/fixtures/run_artifacts/vectors.json");

    fn vectors() -> Value {
        serde_json::from_str(VECTORS_JSON).expect("parse vectors.json")
    }

    fn temp_dir(prefix: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("{prefix}-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&dir).expect("mkdir");
        dir.canonicalize().unwrap_or(dir)
    }

    fn stage_vectors(root: &Path, vecs: &Value) -> Value {
        let payloads = vecs["payloads"].as_object().expect("payloads object");
        for (name, text) in payloads {
            let file = root.join(name);
            if let Some(parent) = file.parent() {
                fs::create_dir_all(parent).expect("mkdir parent");
            }
            fs::write(&file, text.as_str().expect("payload str").as_bytes())
                .expect("write payload");
        }
        let receipt = vecs["receipt"].clone();
        fs::write(
            root.join(NAME),
            canonical(&receipt).expect("canonical receipt").as_bytes(),
        )
        .expect("write receipt");
        receipt
    }

    #[test]
    fn canonical_vectors_match_python() {
        let vecs = vectors();
        for vector in vecs["canonical"].as_array().expect("canonical array") {
            assert_eq!(
                vector["canonical"].as_str().expect("canonical str"),
                canonical(&vector["value"]).expect("canonical")
            );
            assert_eq!(
                vector["key"].as_str().expect("key str"),
                identity_key(&vector["value"]).expect("identity_key")
            );
        }
    }

    #[test]
    fn strict_json_and_path_vectors_refuse() {
        let vecs = vectors();
        for path in vecs["invalid_paths"]
            .as_array()
            .expect("invalid_paths array")
        {
            assert!(relative_path(path.as_str().expect("path str")).is_err());
        }
        for raw_json in vecs["invalid_json"].as_array().expect("invalid_json array") {
            assert!(parse(raw_json.as_str().expect("json str").as_bytes()).is_err());
        }
        assert!(parse(&vec![b' '; MAX_JSON + 1]).is_err());
        let collision = json!({
            "A": {"size": 1, "sha256": "0".repeat(64)},
            "a": {"size": 1, "sha256": "0".repeat(64)},
        });
        assert!(validate_manifest(&collision).is_err());
    }

    #[test]
    fn unreadable_or_shared_link_count_refuses() {
        let root = temp_dir("artifact-receipt-links");
        let vecs = vectors();
        let receipt = stage_vectors(&root, &vecs);
        let identity = &receipt["identity"];

        verify_with_link_counter(&root, Some(identity), None, Some("staged"), |_| Ok(1))
            .expect("link count 1 succeeds");

        assert!(
            verify_with_link_counter(&root, Some(identity), None, None, |_| {
                Err(StoreError::Receipt("View 'unix' not available".into()))
            })
            .is_err()
        );

        assert!(verify_with_link_counter(&root, Some(identity), None, None, |_| Ok(2)).is_err());

        let marker = root.join(NAME);
        assert!(
            verify_with_link_counter(&root, Some(identity), None, None, |p| {
                Ok(if p == marker { 1 } else { 2 })
            })
            .is_err()
        );

        let _ = delete_tree(&root);
    }

    #[test]
    fn receipt_reads_shared_bytes_and_rejects_mutations() {
        let root = temp_dir("artifact-receipt-mutations");
        let vecs = vectors();
        let receipt = stage_vectors(&root, &vecs);
        let marker = root.join(NAME);
        let identity = &receipt["identity"];

        let verified = verify(&root, Some(identity), None, Some("staged")).expect("verify");
        assert_eq!(verified["input_key"], receipt["input_key"]);

        let payload = root.join("1/1_0.db");
        let original = fs::read(&payload).expect("read payload");
        fs::write(&payload, vec![b'X'; original.len()]).expect("corrupt payload");
        assert!(verify(&root, None, None, None).is_err());
        fs::write(&payload, &original).expect("restore payload");

        let extra = root.join("unexpected");
        fs::write(&extra, b"extra").expect("write extra");
        assert!(verify(&root, None, None, None).is_err());
        fs::remove_file(&extra).expect("remove extra");

        fs::remove_file(&payload).expect("delete payload");
        assert!(verify(&root, None, None, None).is_err());
        fs::write(&payload, &original).expect("restore payload");

        let mut bad_schema = receipt.clone();
        bad_schema["schema"] = json!(999);
        fs::write(&marker, canonical(&bad_schema).expect("canon").as_bytes()).expect("write");
        assert!(verify(&root, None, None, None).is_err());

        let mut uncommitted = receipt.clone();
        uncommitted["committed"] = json!(false);
        fs::write(&marker, canonical(&uncommitted).expect("canon").as_bytes()).expect("write");
        assert!(verify(&root, None, None, None).is_err());

        fs::write(&marker, canonical(&receipt).expect("canon").as_bytes()).expect("restore");
        let mut changed = identity.clone();
        changed["request"]["language"] = json!("id");
        assert!(verify(&root, Some(&changed), None, None).is_err());

        fs::remove_file(&marker).expect("delete marker");
        assert!(verify(&root, None, None, None).is_err());

        let _ = delete_tree(&root);
    }
}
