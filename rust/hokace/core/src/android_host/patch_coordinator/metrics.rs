//! What one run read, wrote and left free, kept beside its journal. Never a safety limit.
//!
//! Kotlin's `RunMetrics` also sampled memory, thermal state and battery temperature each second. Those
//! are platform readings, so this record leaves them out instead of writing empty values. The Flutter
//! app's `RunMemory.kt` traces them, because a closed app never reaches [`RunMetrics::finish`].

use std::{path::Path, time::Instant};

use serde_json::{Map, Value, json};

use crate::android_stores::durable_files;

pub(super) struct RunMetrics {
    started: Instant,
    initial_free: i64,
    minimum_free: i64,
    files: Map<String, Value>,
    written_files: u64,
    written_bytes: i64,
}

impl RunMetrics {
    pub(super) fn new(free: i64) -> Self {
        Self {
            started: Instant::now(),
            initial_free: free,
            minimum_free: free,
            files: Map::new(),
            written_files: 0,
            written_bytes: 0,
        }
    }

    pub(super) fn file_plan(
        &mut self,
        originals: &Map<String, Value>,
        staged: &[(&str, i64)],
        changed: &[String],
    ) {
        let original: i64 = originals
            .values()
            .filter_map(|entry| entry["bytes"].as_i64())
            .sum();
        let planned: i64 = staged.iter().map(|(_, bytes)| bytes).sum();
        let written: i64 = staged
            .iter()
            .filter(|(name, _)| changed.iter().any(|item| item == name))
            .map(|(_, bytes)| bytes)
            .sum();
        for (key, value) in [
            ("original_files", originals.len() as i64),
            ("original_bytes", original),
            ("planned_files", staged.len() as i64),
            ("planned_bytes", planned),
            ("skipped_files", (staged.len() - changed.len()) as i64),
            ("skipped_bytes", planned - written),
        ] {
            self.files.insert(key.to_owned(), value.into());
        }
    }

    pub(super) fn file_written(&mut self, bytes: i64, free: i64) {
        self.written_files += 1;
        self.written_bytes += bytes;
        self.minimum_free = self.minimum_free.min(free);
    }

    /// Save the record. A failure to save it never replaces the run's own outcome.
    pub(super) fn finish(mut self, status: &str, hash_passes: u64, free: i64, path: &Path) {
        let minimum = self.minimum_free.min(free);
        self.files
            .insert("original_hash_passes".into(), hash_passes.into());
        self.files
            .insert("written_files".into(), self.written_files.into());
        self.files
            .insert("written_bytes".into(), self.written_bytes.into());
        let record = json!({
            "schema": 1, "status": status, "file_io": self.files,
            "elapsed_seconds": self.started.elapsed().as_millis() as f64 / 1000.0,
            "initial_free_bytes": self.initial_free, "minimum_free_bytes": minimum,
            "observed_free_space_decrease_bytes": self.initial_free - minimum,
        });
        if let Ok(bytes) = serde_json::to_vec_pretty(&record) {
            let _ = durable_files::write_atomic(path, &bytes);
        }
    }
}
