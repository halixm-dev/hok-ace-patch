use super::{Result, Scratch, rebuild, require, write};
use hokace_core::pristine_delta::{
    self as delta, ALREADY_PRISTINE, CHANGED, Delta, Layer, MISSING, REBUILT, RebuildReport,
};
use hokace_core::run_artifacts;
use indexmap::IndexMap;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

const MODIFIED: &str = "1/1_0.db";
const SAME: &str = "1/1.db";
const APPENDED: &str = "15/15_0.db";
const SHORTER: &str = "7/7.db";
const CREATED: &str = "9/9_0.db";

type Files = BTreeMap<&'static str, Vec<u8>>;

struct Fixture {
    scratch: Scratch,
    pristine: Files,
    staged: Files,
}

impl Fixture {
    fn new() -> Result<Self> {
        let base = (0..=255).collect::<Vec<u8>>().repeat(4096);
        let mut modified = base.clone();
        modified[10..20].fill(b'x');
        modified[220..230].fill(b'y');
        modified[700000] = b'z';
        modified.extend(b"appended".repeat(1000));
        let pristine = BTreeMap::from([
            (MODIFIED, base.clone()),
            (SAME, base[..5000].to_vec()),
            (APPENDED, base.repeat(2)),
            (SHORTER, base[..3000].to_vec()),
        ]);
        let mut appended = pristine[APPENDED].clone();
        appended.extend(b"tail");
        let mut shorter = base[..1000].to_vec();
        shorter.resize(1500, b'q');
        let staged = BTreeMap::from([
            (MODIFIED, modified),
            (SAME, pristine[SAME].clone()),
            (APPENDED, appended),
            (SHORTER, shorter),
            (CREATED, b"created by the patch".to_vec()),
        ]);
        let fixture = Self {
            scratch: Scratch::new(&std::env::temp_dir())?,
            pristine,
            staged,
        };
        put_files(&fixture.path("pristine"), &fixture.pristine)?;
        put_files(&fixture.path("staged"), &fixture.staged)?;
        write(&fixture.path("staged/device_patch_summary.json"), b"{}")?;
        Ok(fixture)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.scratch.0.join(name)
    }

    fn check_bytes(&self, directory: &Path) -> Result<()> {
        for (name, content) in &self.pristine {
            require(
                fs::read(directory.join(name))? == *content,
                format!("wrong pristine bytes for {name}"),
            )?;
        }
        require(
            !directory.join(CREATED).exists(),
            "patch-created file survived recovery",
        )
    }
}

fn put_files(root: &Path, files: &Files) -> Result<()> {
    for (name, data) in files {
        write(&root.join(name), data)?;
    }
    Ok(())
}

fn format_checks(f: &Fixture, record: &Delta) -> Result<()> {
    let entry = |name| record.entry(name).expect("fixture staged this path");
    let ranges: Vec<_> = entry(MODIFIED)
        .ranges
        .iter()
        .map(|(offset, data)| (*offset, data.len()))
        .collect();
    require(
        ranges == [(0, 256), (699968, 64)],
        "range coalescing changed",
    )?;
    require(
        entry(MODIFIED).ranges[0].1 == f.pristine[MODIFIED][..256],
        "wrong bytes in saved range",
    )?;
    for name in [APPENDED, SAME] {
        require(
            entry(name).ranges.is_empty(),
            format!("unnecessary saved ranges for {name}"),
        )?;
    }
    let created = entry(CREATED);
    require(
        created.created()
            && created.pristine_size == 0
            && created.staged_sha256 == delta::sha256_file(&f.path("staged").join(CREATED))?,
        "wrong identity for created file",
    )?;
    let file = f.path("keep/delta.bin");
    delta::write(record, &file)?;
    require(
        delta::read(&file)? == *record && !file.with_file_name("delta.bin.partial").exists(),
        "delta file round trip changed",
    )?;
    let mut damaged = delta::encode(record);
    let byte = damaged.len() - 3;
    damaged[byte] ^= 255;
    for data in [&damaged[..], b"something else"] {
        require(
            delta::decode(data).is_err_and(|err| err.class == "DeltaError"),
            "damaged encoding accepted",
        )?;
    }
    require(
        delta::decode(&delta::encode(record))?.assets.is_none(),
        "legacy delta gained an asset record",
    )?;
    let mut with_assets = record.clone();
    with_assets.assets = Some(IndexMap::from([(
        "1".into(),
        IndexMap::from([
            (
                "00000000000000AA".into(),
                (Value::Null, json!("b".repeat(64))),
            ),
            (
                "00000000000000BB".into(),
                (json!("c".repeat(64)), json!("d".repeat(64))),
            ),
        ]),
    )]));
    let encoded = delta::encode(&with_assets);
    require(
        delta::decode(&encoded)? == with_assets,
        "asset record did not round trip",
    )?;
    let header = encoded
        .split(|&b| b == b'\n')
        .nth(1)
        .ok_or("missing delta header")?;
    let mut header: Value = serde_json::from_slice(header)?;
    header["assets"]["1"]["00000000000000AA"] = json!("not a pair");
    let original_suffix = encoded
        .splitn(3, |&b| b == b'\n')
        .nth(2)
        .ok_or("missing delta body")?;
    let mut bad_pair = delta::MAGIC.to_vec();
    bad_pair.extend(serde_json::to_vec(&header)?);
    bad_pair.push(b'\n');
    bad_pair.extend(original_suffix);
    require(
        delta::decode(&bad_pair).is_err_and(|err| err.class == "DeltaError"),
        "malformed asset pair accepted",
    )?;
    let fingerprinted = delta::make(&f.path("pristine"), &f.path("staged"), None, true)?;
    require(
        fingerprinted.assets.is_some_and(|assets| assets.is_empty()),
        "unreadable packages were fingerprinted",
    )
}

fn rebuild_checks(f: &Fixture, record: &Delta) -> Result<()> {
    let staged = f.path("staged");
    let out = f.path("out");
    let report = rebuild(&staged, record, &out, None)?;
    require(
        report.complete() && report.pristine == [SAME] && report.rebuilt.len() == 4,
        format!("unexpected rebuild report: {report:?}"),
    )?;
    f.check_bytes(&out)?;
    let layer = f.path("in-place");
    put_files(&layer, &f.staged)?;
    rebuild(&layer, record, &layer, None)?;
    f.check_bytes(&layer)?;
    let again = rebuild(&layer, record, &layer, None)?;
    require(
        again.complete() && again.pristine.len() == f.staged.len() && again.rebuilt.is_empty(),
        "second pass should report all pristine",
    )?;

    let layer = f.path("refused");
    put_files(&layer, &f.staged)?;
    let mut changed = f.staged[MODIFIED].clone();
    changed[500000] ^= 1;
    let truncated = &f.staged[APPENDED][..f.staged[APPENDED].len() - 1];
    write(&layer.join(MODIFIED), &changed)?;
    write(&layer.join(APPENDED), truncated)?;
    fs::remove_file(layer.join(SAME))?;
    let report = rebuild(&layer, record, &layer, None)?;
    require(
        report.unmatched
            == IndexMap::from([
                (MODIFIED.into(), CHANGED),
                (APPENDED.into(), CHANGED),
                (SAME.into(), MISSING),
            ])
            && report.rebuilt == [SHORTER, CREATED]
            && report.pristine.is_empty(),
        format!("wrong refusal report: {report:?}"),
    )?;
    require(
        fs::read(layer.join(MODIFIED))? == changed && fs::read(layer.join(APPENDED))? == truncated,
        "rebuild modified a refused file",
    )?;

    let layer = f.path("interrupted");
    put_files(&layer, &f.staged)?;
    let mut modified = f.staged[MODIFIED].clone();
    let end = modified.len();
    modified[end - 5..].copy_from_slice(b"other");
    write(&f.path("newer").join(MODIFIED), &modified)?;
    write(&layer.join(MODIFIED), &modified)?;
    let pending = delta::make(&f.path("pristine"), &f.path("newer"), None, false)?;
    let without = rebuild(&layer, record, &f.path("without-fallback"), None)?;
    require(
        without.unmatched == IndexMap::from([(MODIFIED.into(), CHANGED)]),
        "wrong interrupted install refusal",
    )?;
    require(
        rebuild(&layer, record, &layer, Some(&pending))?.complete(),
        "pending delta did not cover interrupted install",
    )?;
    f.check_bytes(&layer)?;

    let mut broken = record.clone();
    broken.files.retain(|entry| entry.path == MODIFIED);
    broken.files[0].ranges.truncate(1);
    require(
        rebuild(&staged, &broken, &f.path("broken"), None)
            .is_err_and(|error| error.to_string().contains("DeltaError")),
        "incomplete delta accepted",
    )
}

fn evidence_checks(f: &Fixture, record: &Delta) -> Result<()> {
    let modified = record.entry(MODIFIED).ok_or("missing modified file")?;
    let created = record.entry(CREATED).ok_or("missing created file")?;
    let staged = f.path("staged");
    let pristine = f.path("pristine");
    require(
        delta::classify(modified, &staged)? == REBUILT
            && delta::classify(modified, &pristine)? == ALREADY_PRISTINE
            && delta::classify(created, &pristine)? == ALREADY_PRISTINE,
        "file classification differs",
    )?;
    let hashes = record.staged_hashes();
    require(
        !hashes.contains(&delta::sha256_file(&pristine.join(SAME))?)
            && hashes.contains(&modified.staged_sha256),
        "wrong staged hash coverage",
    )?;
    require(
        delta::files_at(&staged, &hashes)? == [MODIFIED, SHORTER, CREATED, APPENDED]
            && delta::files_at(&pristine, &hashes)?.is_empty(),
        "wrong staged file detection",
    )?;
    let file = f.path("keep/staged-hashes.json");
    require(
        delta::load_staged_hashes(&file).is_empty(),
        "absent hash record was not empty",
    )?;
    for keys in [["a", "b"], ["b", "c"]] {
        delta::record_staged_hashes(&file, keys.map(str::to_owned))?;
    }
    require(
        delta::load_staged_hashes(&file) == HashSet::from(["a".into(), "b".into(), "c".into()]),
        "hash record failed to accumulate",
    )?;
    let keep = f.path("knowledge");
    write(&keep.join("delta.bin"), b"delta")?;
    let names = ["delta.bin", "delta.pending.bin", "staged-hashes.json"];
    let identity = delta::knowledge_identity(&keep, &names)?;
    require(
        identity
            .as_object()
            .is_some_and(|map| map.keys().map(String::as_str).eq(names))
            && identity[names[0]] == run_artifacts::file_identity(&keep.join(names[0]))?
            && identity[names[1]].is_null()
            && identity[names[2]].is_null(),
        "knowledge identity differs",
    )
}

fn decisions() -> Result<()> {
    let summary = |tables, packages: &[(&str, u64)], skipped| {
        json!({
            "counts": {"tables": tables}, "text_skipped": skipped,
            "packages": packages.iter().map(|(mode, count)| json!({
                "mode": mode, "stage_report": {"replacement_count": count}
            })).collect::<Vec<_>>(),
        })
    };
    for (summary, problem) in [
        (
            summary(
                94,
                &[
                    ("full", 83),
                    ("relocated-text", 11),
                    ("graphics", 302),
                    ("added-from-apk", 293),
                ],
                json!([]),
            ),
            None,
        ),
        (
            summary(
                94,
                &[("full", 80), ("relocated-text", 11)],
                json!([{"dropped_count": 3}]),
            ),
            None,
        ),
        (
            summary(387, &[("graphics", 3)], json!([])),
            Some("no Chinese"),
        ),
        (
            summary(387, &[("relocated-text", 2)], json!([])),
            Some("2 of the 387"),
        ),
    ] {
        let actual = delta::text_not_pristine(&summary)?;
        require(
            match (actual, problem) {
                (None, None) => true,
                (Some(actual), Some(problem)) => actual.contains(problem),
                _ => false,
            },
            "unexpected text signal",
        )?;
    }
    let gone = RebuildReport {
        unmatched: IndexMap::from([(MODIFIED.into(), CHANGED), (SHORTER.into(), MISSING)]),
        ..Default::default()
    };
    let mixed = RebuildReport {
        rebuilt: vec![MODIFIED.into()],
        unmatched: IndexMap::from([(SHORTER.into(), CHANGED)]),
        ..Default::default()
    };
    let complete = RebuildReport {
        rebuilt: vec![MODIFIED.into(), APPENDED.into()],
        pristine: vec![CREATED.into()],
        ..Default::default()
    };
    let refused = IndexMap::from([("7".into(), "still translated".into())]);
    let allowed = IndexMap::new();
    for (translated, report, refusals, kind, names) in [
        (&[][..], None, None, Layer::First, &[][..]),
        (&[MODIFIED], None, None, Layer::NoRecord, &[MODIFIED]),
        (&[], Some(&gone), None, Layer::Stale, &[MODIFIED, SHORTER]),
        (&[MODIFIED], Some(&mixed), None, Layer::Mixed, &[SHORTER]),
        (
            &[MODIFIED],
            Some(&mixed),
            Some(&refused),
            Layer::Changed,
            &["7"],
        ),
        (
            &[MODIFIED],
            Some(&mixed),
            Some(&allowed),
            Layer::Rebuilt,
            &[MODIFIED],
        ),
        (
            &[MODIFIED, CREATED],
            Some(&mixed),
            Some(&refused),
            Layer::Changed,
            &["7"],
        ),
        (
            &[MODIFIED, CREATED],
            Some(&mixed),
            Some(&allowed),
            Layer::Uncovered,
            &[CREATED],
        ),
        (
            &[MODIFIED, CREATED],
            Some(&complete),
            None,
            Layer::Uncovered,
            &[CREATED],
        ),
        (
            &[MODIFIED],
            Some(&complete),
            None,
            Layer::Rebuilt,
            &[MODIFIED, APPENDED],
        ),
        (
            &[],
            Some(&complete),
            Some(&refused),
            Layer::Rebuilt,
            &[MODIFIED, APPENDED],
        ),
    ] {
        let input = translated
            .iter()
            .map(|name| (*name).to_owned())
            .collect::<Vec<_>>();
        let verdict = delta::layer_verdict(&input, report, refusals);
        require(
            verdict.kind == kind && verdict.names == names,
            format!("wrong layer verdict: {verdict:?}"),
        )?;
    }
    Ok(())
}

pub fn run() -> Result<()> {
    let fixture = Fixture::new()?;
    let record = delta::make(
        &fixture.path("pristine"),
        &fixture.path("staged"),
        Some(json!({"language": "en"})),
        false,
    )?;
    format_checks(&fixture, &record)?;
    rebuild_checks(&fixture, &record)?;
    evidence_checks(&fixture, &record)?;
    decisions()?;
    println!("PASS pristine-delta synthetic checks");
    Ok(())
}
