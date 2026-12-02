//! Compression and image decoding for the Python patchers.

use hokace_codecs::{bc7, lz4, png, texture, zstd};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;

mod apk;
mod errors;
mod mobile;
#[cfg(windows)]
mod pc;
#[cfg(windows)]
mod pc_run;
mod runtime;
#[cfg(windows)]
mod windows_mobile;
use pyo3::types::PyBytes;

fn as_bytes<E: std::fmt::Display>(
    py: Python<'_>,
    result: Result<Vec<u8>, E>,
) -> PyResult<Bound<'_, PyBytes>> {
    let bytes = result.map_err(|err| PyValueError::new_err(err.to_string()))?;
    Ok(PyBytes::new(py, &bytes))
}

#[pymodule]
mod hok_codecs {
    #[pymodule_export]
    use super::apk::{apk_identity, apk_rewrite, apk_sign_v2, apk_sign_v2_with, apk_signed_with};
    #[pymodule_export]
    use super::mobile::{
        mobile_begin_snapshot_attempt, mobile_build_checkpoint, mobile_build_patch,
        mobile_build_scratch, mobile_cached_mixed, mobile_checkpoint_identity, mobile_clear_build,
        mobile_clear_mixed_cache, mobile_copy_completed_checkpoint, mobile_decide_mixed,
        mobile_engine_preflight, mobile_extract_snapshot, mobile_extract_snapshot_stream,
        mobile_finalization_plan, mobile_finish_translation, mobile_fresh_checkpoint_delta,
        mobile_inspect_build_checkpoint, mobile_keep_delta, mobile_keep_redownload,
        mobile_mixed_evidence, mobile_own_translation, mobile_plan_redownload,
        mobile_prepare_game_apks, mobile_prepare_translation, mobile_pristine_copy_bytes,
        mobile_redownload_evidence, mobile_reset_checkpoint_attempt, mobile_restore_translation,
        mobile_result_counts, mobile_sign_with_java, mobile_snapshot_checkpoint,
        mobile_stage_removal, mobile_storage_estimate, mobile_unfinished_packages,
        mobile_verify_snapshot,
    };
    #[cfg(windows)]
    #[pymodule_export]
    use super::pc::{PcCatalogReader, PcCatalogText};
    #[cfg(windows)]
    #[pymodule_export]
    use super::pc::{
        pc_blocking_processes, pc_catalog_block_runs, pc_catalog_build, pc_catalog_cache_candidate,
        pc_catalog_entry_payload, pc_catalog_redrawn_hash, pc_catalog_render_atlas,
        pc_catalog_render_label, pc_catalog_stamps, pc_catalog_write_stage, pc_classify,
        pc_discover_game_roots, pc_discover_installed_games, pc_file_digest, pc_game_id,
        pc_install_receipts, pc_launcher_config_values, pc_query_package_hash, pc_read_state,
        pc_resolve_game_root, pc_running_processes, pc_scan, pc_stage_package_hash_metadata_batch,
        pc_title_changed, pc_verify_staged_package, pc_workflow, pc_write_json,
    };
    #[cfg(windows)]
    #[pymodule_export]
    use super::pc_run::{
        pc_job_native, pc_pending_recovery, pc_receipt_root, pc_recover_pending, pc_run,
        pc_run_native,
    };
    #[pymodule_export]
    use super::runtime::RuntimeCatalog;
    #[pymodule_export]
    use super::runtime::{qts_extract, qts_index, qts_live_replacements, qts_slots};
    #[cfg(windows)]
    #[pymodule_export]
    use super::windows_mobile::windows_mobile_run;
    use super::*;

    #[pyfunction]
    fn lz4_decompress<'py>(
        py: Python<'py>,
        data: &[u8],
        size: usize,
    ) -> PyResult<Bound<'py, PyBytes>> {
        as_bytes(py, py.detach(|| lz4::decompress(data, size)))
    }

    #[pyfunction]
    fn lz4_compress<'py>(py: Python<'py>, data: &[u8]) -> PyResult<Bound<'py, PyBytes>> {
        as_bytes(py, py.detach(|| lz4::compress_hc12(data)))
    }

    #[pyfunction]
    fn zstd_decompress<'py>(
        py: Python<'py>,
        data: &[u8],
        size: usize,
    ) -> PyResult<Bound<'py, PyBytes>> {
        as_bytes(py, py.detach(|| zstd::decompress(data, size)))
    }

    #[pyfunction]
    fn oodle_decompress<'py>(
        py: Python<'py>,
        data: &[u8],
        size: usize,
    ) -> PyResult<Bound<'py, PyBytes>> {
        as_bytes(py, py.detach(|| hokace_oodle::decode(data, size)))
    }

    #[pyfunction]
    fn oodle_stored<'py>(py: Python<'py>, data: &[u8]) -> Bound<'py, PyBytes> {
        let stored = py.detach(|| hokace_oodle::encode_stored(data));
        PyBytes::new(py, &stored)
    }

    #[pyfunction]
    fn decode_astc<'py>(
        py: Python<'py>,
        data: &[u8],
        width: usize,
        height: usize,
        bx: usize,
        by: usize,
    ) -> PyResult<Bound<'py, PyBytes>> {
        as_bytes(
            py,
            py.detach(|| texture::decode_astc(data, width, height, bx, by)),
        )
    }

    #[pyfunction]
    fn decode_bc7<'py>(
        py: Python<'py>,
        data: &[u8],
        width: usize,
        height: usize,
    ) -> PyResult<Bound<'py, PyBytes>> {
        as_bytes(py, py.detach(|| texture::decode_bc7(data, width, height)))
    }

    #[pyfunction]
    fn encode_bc7<'py>(py: Python<'py>, rgba: &[u8]) -> PyResult<(Bound<'py, PyBytes>, usize)> {
        let rgba = rgba
            .try_into()
            .map_err(|_| PyValueError::new_err("a BC7 block needs 64 RGBA bytes"))?;
        let (block, tried) = py
            .detach(|| bc7::encode_block_search(rgba))
            .map_err(PyValueError::new_err)?;
        Ok((PyBytes::new(py, &block), tried))
    }

    #[pyfunction]
    fn decode_png<'py>(py: Python<'py>, data: &[u8]) -> PyResult<(u32, u32, Bound<'py, PyBytes>)> {
        let (width, height, pixels) = py
            .detach(|| png::decode_rgba(data))
            .map_err(PyValueError::new_err)?;
        Ok((width, height, PyBytes::new(py, &pixels)))
    }
}
