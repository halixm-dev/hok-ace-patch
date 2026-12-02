//! The one-package offline mobile build used by `tools/build_mobile_patch.py`.

use std::path::Path;

use serde_json::{Value, json};

use crate::{
    build_device_patch::{StageRequest, Stager, fit_only, source_hashes},
    catalog::load_catalog,
    pyos::{self, Layout},
    scan::{self, PyError},
    unity_package_installer::StockStager,
};

pub fn build(
    game: &Path,
    catalog_dir: &Path,
    work: &Path,
    output: &Path,
    fit: bool,
) -> Result<Value, PyError> {
    pyos::mkdir(work, true)?;
    let game = scan::python_path(game);
    let catalog =
        load_catalog(catalog_dir).map_err(|error| PyError::new(error.class, error.message))?;
    let mut scan = scan::scan_with_slots(
        &game,
        catalog_dir,
        &catalog,
        &catalog.text_view(),
        &work.join("scan"),
        true,
        false,
    )?;
    if scan.plans.len() != 1 {
        return Err(PyError::new(
            "RuntimeError",
            format!("expected one changed package, found {}", scan.plans.len()),
        ));
    }
    let plan = scan.plans.pop().expect("exactly one scan plan");
    let mut stager = StockStager;
    let (fit_summary, replacements) = if fit {
        let (report, replacements) =
            fit_only(work, &mut stager, &plan.package, &plan.replacements)?;
        (Value::Object(report), replacements)
    } else {
        (Value::Null, plan.replacements)
    };
    let hashes = source_hashes(&game, &scan.fingerprints, &plan.package)?;
    let report = stager
        .stage(&StageRequest {
            game: &game,
            replacements: &replacements,
            output,
            package: &plan.package,
            global_donations: !fit,
            source_hashes: &hashes,
        })
        .map_err(|error| error.to_py())?;
    let counts: serde_json::Map<String, Value> = scan
        .total
        .into_iter()
        .map(|(key, count)| (key.to_owned(), json!(count)))
        .collect();
    let summary = json!({
        "counts": counts,
        "skipped_count": scan.skipped.len(),
        "package_id": plan.package.package_id,
        "source_package": scan::python_path(&plan.package.package_dir),
        "fit_only": fit,
        "fit_summary": fit_summary,
        "stage_report": report,
    });
    pyos::write_text(
        &output.join("mobile_patch_summary.json"),
        &pyos::dumps(&summary, Layout::Indent2),
    )?;
    Ok(summary)
}
