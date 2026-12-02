use super::{Result, Scratch, rebuild, require};
use hokace_core::{
    build_device_patch::{Options, build_patch},
    catalog_supplement::Supplement,
    languages, pristine_delta as delta, pyos,
    unity_package_installer::RuntimeStager,
};
use indexmap::IndexMap;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{BufWriter, Read, Seek, SeekFrom, Write};
use std::path::Path;

const BUILTIN: &str = "WXQ_Data/Package/builtin";
const REPORT: &str = "pristine-delta-check.json";

struct Pipeline {
    apk: Options,
    supplement: Supplement,
}

impl Pipeline {
    fn build(&self, game: &Path, language: &str, scratch: &Path) -> Result<Value> {
        println!("Building {language} in {}", scratch.display());
        fs::create_dir_all(scratch)?;
        let catalog = languages::catalog_dir(Path::new("resources"), language)?;
        let mut output = BufWriter::new(File::create(scratch.join("build.log"))?);
        let mut log_result = Ok(());
        let built = build_patch(
            game,
            &catalog,
            &scratch.join("work"),
            &scratch.join("staged"),
            &self.apk,
            &self.supplement,
            &mut RuntimeStager,
            &mut |line| {
                if log_result.is_ok() {
                    log_result = writeln!(output, "{line}");
                }
            },
        );
        log_result?;
        output.flush()?;
        Ok(built?.summary)
    }
}

fn copy_tree(source: &Path, target: &Path) -> Result<()> {
    fs::create_dir_all(target)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let target = target.join(entry.file_name());
        if kind.is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else if kind.is_file() {
            fs::copy(entry.path(), target)?;
        } else {
            return Err(format!(
                "unexpected linked or special input: {}",
                entry.path().display()
            )
            .into());
        }
    }
    Ok(())
}

fn make_layer(pristine: &Path, staged: &Path, target: &Path) -> Result<()> {
    copy_tree(pristine, target)?;
    for name in delta::package_files(staged)? {
        let destination = target.join(&name);
        fs::create_dir_all(destination.parent().ok_or("missing package parent")?)?;
        fs::copy(staged.join(name), destination)?;
    }
    Ok(())
}

fn hashes(root: &Path) -> Result<BTreeMap<String, String>> {
    delta::package_files(root)?
        .into_iter()
        .map(|name| {
            let sha = delta::sha256_file(&root.join(&name))?;
            Ok((name, sha))
        })
        .collect()
}

fn refusals(staged: &Path, record: &delta::Delta, scratch: &Path) -> Result<bool> {
    let layer = Scratch::new(scratch)?;
    copy_tree(staged, &layer.0)?;
    let [first, second, third, ..] = record.files.as_slice() else {
        return Err("real fixture needs at least three staged files".into());
    };
    let first_file = layer.0.join(&first.path);
    let second_file = layer.0.join(&second.path);
    let third_file = layer.0.join(&third.path);
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(&first_file)?;
    file.seek(SeekFrom::Start(100))?;
    let mut byte = [0u8];
    file.read_exact(&mut byte)?;
    file.seek(SeekFrom::Start(100))?;
    file.write_all(&[byte[0] ^ 1])?;
    drop(file);
    OpenOptions::new().write(true).open(&second_file)?.set_len(
        second
            .staged_size
            .checked_sub(1)
            .ok_or("empty real fixture")?,
    )?;
    fs::remove_file(&third_file)?;
    let first_hash = delta::sha256_file(&first_file)?;
    let second_hash = delta::sha256_file(&second_file)?;
    let report = rebuild(&layer.0, record, &layer.0, None)?;
    let expected = IndexMap::from([
        (first.path.clone(), delta::CHANGED),
        (second.path.clone(), delta::CHANGED),
        (third.path.clone(), delta::MISSING),
    ]);
    let same = report.unmatched == expected
        && !third_file.exists()
        && delta::sha256_file(&first_file)? == first_hash
        && delta::sha256_file(&second_file)? == second_hash;
    println!(
        "refusals: {} {}",
        pyos::py_str(&json!(report.unmatched.iter().collect::<BTreeMap<_, _>>())),
        if same { "as expected" } else { "UNEXPECTED" }
    );
    Ok(same)
}

pub fn run(game: &Path, apk: &Path, work: &Path) -> Result<bool> {
    let pristine = game.join(BUILTIN);
    require(
        pristine.is_dir(),
        format!("missing pristine layer at {}", pristine.display()),
    )?;
    require(apk.is_file(), format!("missing APK at {}", apk.display()))?;
    require(
        !pyos::is_relative_to(&pyos::resolve(work), &pyos::resolve(game)),
        "scratch must be outside the input dump",
    )?;
    fs::create_dir_all(work)?;
    let scratch = Scratch::new(work)?;
    let pipeline = Pipeline {
        apk: Options {
            apk: Some(apk.to_owned()),
            ..Options::default()
        },
        supplement: Supplement::load(Path::new("resources/catalog_supplement"))?,
    };
    let mut results = json!({"deltas": {}, "switches": {}});
    let mut passed = true;
    let mut originals = BTreeMap::new();
    for language in ["en", "id"] {
        let working = scratch.0.join(format!("from-pristine-{language}"));
        let summary = pipeline.build(game, language, &working)?;
        let reason = delta::text_not_pristine(&summary)?;
        println!(
            "{language} from pristine: text signal {}",
            reason.as_ref().map_or_else(
                || "reads pristine".into(),
                |reason| format!("FAILS: {reason}")
            )
        );
        passed &= reason.is_none();
        let staged = working.join("staged");
        let record = delta::make(
            &pristine,
            &staged,
            Some(json!({"language": language})),
            false,
        )?;
        let encoded = delta::encode(&record);
        let output = Scratch::new(&scratch.0)?;
        let report = rebuild(&staged, &delta::decode(&encoded)?, &output.0, None)?;
        passed &=
            report.complete() && report.rebuilt.len() + report.pristine.len() == record.files.len();
        for item in &record.files {
            let rebuilt = output.0.join(&item.path);
            let same = if item.created() {
                !rebuilt.exists()
            } else {
                rebuilt.is_file()
                    && delta::sha256_file(&rebuilt)?
                        == delta::sha256_file(&pristine.join(&item.path))?
            };
            if !same {
                eprintln!("FAIL {language}: {} does not round-trip", item.path);
                passed = false;
            }
        }
        results["deltas"][language] = json!({"files": record.files.len(), "rebuilt": report.rebuilt.len(),
            "raw_bytes": record.range_bytes(), "encoded_bytes": encoded.len()});
        println!(
            "{language}: {} files rebuilt, {} staged unchanged, of {}; delta {:.2} MB encoded ({:.2} MB raw)",
            report.rebuilt.len(),
            report.pristine.len(),
            record.files.len(),
            encoded.len() as f64 / 1e6,
            record.range_bytes() as f64 / 1e6
        );
        originals.insert(language, (staged, record));
    }

    for (first, second) in [("en", "id"), ("id", "en"), ("en", "en")] {
        let name = format!("{first}-then-{second}");
        let temporary = Scratch::new(&scratch.0)?;
        let layer_game = temporary.0.join("game");
        let layer = layer_game.join(BUILTIN);
        let (staged, record) = &originals[first];
        make_layer(&pristine, staged, &layer)?;
        let restored = rebuild(&layer, record, &layer, None)?;
        let phase = temporary.0.join(&name);
        let summary = pipeline.build(&layer_game, second, &phase)?;
        let reason = delta::text_not_pristine(&summary)?;
        let identical = hashes(&phase.join("staged"))? == hashes(&originals[second].0)?;
        if let Some(reason) = &reason {
            eprintln!("{name}: the rebuilt layer does not read as pristine: {reason}");
        }
        println!(
            "{name}: rebuilt {} files; staged output {} {second} from pristine",
            restored.rebuilt.len(),
            if identical {
                "byte-identical to"
            } else {
                "DIFFERS from"
            }
        );
        results["switches"][&name] =
            json!({"rebuilt": restored.rebuilt.len(), "identical": identical});
        passed &= restored.complete() && identical && reason.is_none();
    }

    let (staged, record) = &originals["en"];
    let refused = refusals(staged, record, &scratch.0)?;
    results["refusals"] = json!(refused);
    passed &= refused;
    let patched = scratch.0.join("patched-en");
    make_layer(&pristine, staged, &patched.join(BUILTIN))?;
    let mut signals = Map::new();
    for language in ["en", "id"] {
        let summary = pipeline.build(
            &patched,
            language,
            &scratch.0.join(format!("over-english-{language}")),
        )?;
        let reason = delta::text_not_pristine(&summary)?;
        println!(
            "{language} over an English layer: {}",
            reason.as_deref().unwrap_or("READ AS PRISTINE")
        );
        passed &= reason.is_some();
        signals.insert(language.into(), json!(reason));
    }
    results["patched_layer"] = Value::Object(signals);
    let report = scratch.0.join(REPORT);
    delta::write_atomic(
        &report,
        &pyos::text_bytes(&pyos::dumps(&results, pyos::Layout::Indent2)),
    )?;
    pyos::replace(&report, &work.join(REPORT))?;
    Ok(passed)
}
