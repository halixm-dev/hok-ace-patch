//! Rust counterpart to `tools/research/check_update_redownload.py`.
//!
//! Verifies Re-download planning and mixed-package decision cache reuse against a real
//! update-cycle capture (`D:\scratch\hok-update-cycle` by default):
//!
//!     check_update_redownload --work <scratch dir on same drive> \
//!         [--cycle D:\scratch\hok-update-cycle] [--expect-update 1,10,21] [--expect-finish 10,21]

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::error::Error;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use hokace_core::mobile_snapshot::{build_checkpoint, mixed, redownload, translation};
use hokace_core::pristine_delta;
use hokace_core::pyos;
use hokace_core::run_artifacts;
use serde_json::{Map, Value, json};
use tar::Archive;

type Check<T> = Result<T, Box<dyn Error>>;

const TRANSLATED: &[&str] = &["1", "10", "1050016095", "15", "19", "20", "21"];
const NOTHING_TO_REDOWNLOAD: &str = "nothing to re-download";

struct Args {
    cycle: PathBuf,
    work: PathBuf,
    expect_update: Vec<String>,
    expect_finish: Vec<String>,
}

fn parse_list(text: &str) -> Vec<String> {
    text.split(',')
        .filter(|part| !part.is_empty())
        .map(str::to_owned)
        .collect()
}

fn parse_args() -> Check<Args> {
    let mut cycle = PathBuf::from(r"D:\scratch\hok-update-cycle");
    let mut work: Option<PathBuf> = None;
    let mut expect_update = "1,10,21".to_owned();
    let mut expect_finish = "10,21".to_owned();
    let mut args = std::env::args().skip(1);
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--cycle" => {
                cycle = PathBuf::from(args.next().ok_or("--cycle requires a path")?);
            }
            "--work" => {
                work = Some(PathBuf::from(args.next().ok_or("--work requires a path")?));
            }
            "--expect-update" => {
                expect_update = args.next().ok_or("--expect-update requires a value")?;
            }
            "--expect-finish" => {
                expect_finish = args.next().ok_or("--expect-finish requires a value")?;
            }
            other => {
                return Err(format!(
                    "Unknown argument {other}. Usage: check_update_redownload --work <dir> [--cycle <dir>] [--expect-update 1,10,21] [--expect-finish 10,21]"
                )
                .into());
            }
        }
    }
    let work = work.ok_or("--work is required")?;
    Ok(Args {
        cycle,
        work,
        expect_update: parse_list(&expect_update),
        expect_finish: parse_list(&expect_finish),
    })
}

fn repo_root() -> PathBuf {
    // rust/hokace/core -> repo root is 3 ancestors up from CARGO_MANIFEST_DIR.
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(3)
        .expect("repo root")
        .to_path_buf()
}

struct BytesStore {
    objects: PathBuf,
    layers: HashMap<String, PathBuf>,
}

impl BytesStore {
    fn open(cycle: &Path, snapshots_root: &Path) -> Check<Self> {
        let mut layers = HashMap::new();
        if snapshots_root.is_dir() {
            let mut entries: Vec<_> = fs::read_dir(snapshots_root)?
                .filter_map(Result::ok)
                .map(|entry| entry.path())
                .collect();
            entries.sort();
            for folder in entries {
                let record_path = folder.join("snapshot.json");
                if !record_path.is_file() {
                    continue;
                }
                let record: Value = serde_json::from_slice(&fs::read(&record_path)?)?;
                let builtin = folder.join("game/WXQ_Data/Package/builtin");
                if let Some(map) = record["device_sha256"].as_object() {
                    for (rel, digest) in map {
                        let Some(rest) = rel.strip_prefix("packages/") else {
                            continue;
                        };
                        let Some(digest) = digest.as_str() else {
                            continue;
                        };
                        let candidate = builtin.join(rest);
                        if candidate.is_file() {
                            layers.entry(digest.to_owned()).or_insert(candidate);
                        }
                    }
                }
            }
        }
        Ok(Self {
            objects: cycle.join("objects"),
            layers,
        })
    }

    fn path(&self, digest: &str) -> Check<PathBuf> {
        let own = self.objects.join(digest);
        if own.is_file() {
            return Ok(own);
        }
        self.layers
            .get(digest)
            .cloned()
            .ok_or_else(|| format!("missing object for digest {digest}").into())
    }
}

fn capture(cycle: &Path, label: &str) -> Check<BTreeMap<String, String>> {
    let raw: Value = serde_json::from_slice(&fs::read(cycle.join(label).join("capture.json"))?)?;
    let files = raw["files"]
        .as_object()
        .ok_or_else(|| format!("{label}/capture.json missing files object"))?;
    let mut out = BTreeMap::new();
    for (k, v) in files {
        out.insert(
            k.clone(),
            v.as_str()
                .ok_or_else(|| format!("non-string digest for {k}"))?
                .to_owned(),
        );
    }
    Ok(out)
}

fn package_names(files: &BTreeMap<String, String>) -> Vec<String> {
    let mut names: Vec<_> = files
        .keys()
        .filter_map(|path| {
            let rest = path.strip_prefix("packages/")?;
            let pkg = rest.split('/').next()?;
            TRANSLATED.contains(&pkg).then(|| rest.to_owned())
        })
        .collect();
    names.sort();
    names
}

fn link_layer(
    files: &BTreeMap<String, String>,
    source: &BytesStore,
    target: &Path,
    names: &[String],
) -> Check<()> {
    for name in names {
        let dest = target.join(name);
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)?;
        }
        let digest = files
            .get(&format!("packages/{name}"))
            .ok_or_else(|| format!("missing capture digest for packages/{name}"))?;
        let src = source.path(digest)?;
        fs::hard_link(&src, &dest)?;
    }
    Ok(())
}

fn build_session(cycle: &Path, label: &str, source: &BytesStore, root: &Path) -> Check<PathBuf> {
    let files = capture(cycle, label)?;
    let snapshot = root.join("snapshot");
    let names = package_names(&files);
    link_layer(&files, source, &snapshot.join("packages"), &names)?;

    let watchdog_dir = snapshot.join("Watchdog");
    fs::create_dir_all(&watchdog_dir)?;
    let tar_file = fs::File::open(cycle.join(label).join("Watchdog.tar"))?;
    let mut archive = Archive::new(tar_file);
    for entry in archive.entries()? {
        let mut entry = entry?;
        let path = entry.path()?.to_string_lossy().replace('\\', "/");
        if path.ends_with("Watchdog/BrokenList.db") {
            let mut bytes = Vec::new();
            entry.read_to_end(&mut bytes)?;
            fs::write(watchdog_dir.join("BrokenList.db"), &bytes)?;
            break;
        }
    }

    let mut manifest = Map::new();
    for name in &names {
        let path = snapshot.join("packages").join(name);
        manifest.insert(
            format!("packages/{name}"),
            json!({
                "bytes": fs::metadata(&path)?.len(),
                "sha256": files[&format!("packages/{name}")],
            }),
        );
    }
    let broken = watchdog_dir.join("BrokenList.db");
    if broken.is_file() {
        manifest.insert(
            "Watchdog/BrokenList.db".to_owned(),
            json!({
                "bytes": fs::metadata(&broken)?.len(),
                "sha256": pyos::sha256_file(&broken)?,
            }),
        );
    }
    fs::write(
        snapshot.join("manifest.json"),
        serde_json::to_string(&json!({
            "schema": 1,
            "files": manifest,
            "directories": [],
        }))?,
    )?;
    Ok(root.to_path_buf())
}

fn link_dir(link: &Path, target: &Path) -> Check<()> {
    #[cfg(windows)]
    {
        let status = Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .output()?;
        if !status.status.success() {
            return Err(format!(
                "mklink /J failed: {}",
                String::from_utf8_lossy(&status.stderr)
            )
            .into());
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        std::os::unix::fs::symlink(target, link)?;
        Ok(())
    }
}

fn copy_tree(src: &Path, dst: &Path, skip: &[&str]) -> Check<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let name = entry.file_name();
        if let Some(text) = name.to_str()
            && skip.contains(&text)
        {
            continue;
        }
        let from = entry.path();
        let to = dst.join(&name);
        let meta = fs::symlink_metadata(&from)?;
        if meta.is_dir() {
            copy_tree(&from, &to, skip)?;
        } else if meta.is_file() {
            fs::copy(&from, &to)?;
        }
    }
    Ok(())
}

fn sorted_numeric(items: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut list: Vec<String> = items.into_iter().collect();
    list.sort_by_key(|name| (name.parse::<u128>().unwrap_or(u128::MAX), name.clone()));
    list
}

fn run() -> Check<ExitCode> {
    let args = parse_args()?;
    if args.work.exists() {
        fs::remove_dir_all(&args.work)?;
    }
    fs::create_dir_all(&args.work)?;

    let root_repo = repo_root();
    let snapshots = root_repo.join("dist/HOK ACE Patcher Data/pristine");
    let source = BytesStore::open(&args.cycle, &snapshots)?;

    let pushed = capture(&args.cycle, "after-push")?;
    let patched = capture(&args.cycle, "after-patch")?;
    let changed: BTreeSet<String> = package_names(&patched)
        .into_iter()
        .filter(|name| {
            pushed.get(&format!("packages/{name}")) != patched.get(&format!("packages/{name}"))
        })
        .filter_map(|name| name.split('/').next().map(str::to_owned))
        .collect();
    let staged_names: Vec<String> = package_names(&patched)
        .into_iter()
        .filter(|name| {
            name.split('/')
                .next()
                .is_some_and(|pkg| changed.contains(pkg))
                && name.ends_with(".db")
        })
        .collect();

    let pristine = args.work.join("pristine");
    let staged = args.work.join("staged");
    link_layer(&pushed, &source, &pristine, &package_names(&pushed))?;
    link_layer(&patched, &source, &staged, &staged_names)?;

    let delta = pristine_delta::make(
        &pristine,
        &staged,
        Some(json!({"patcher": "android"})),
        true,
    )?;
    let keep = args.work.join("keep");
    fs::create_dir_all(&keep)?;
    pristine_delta::write(&delta, &keep.join(pristine_delta::DELTA_NAME))?;
    pristine_delta::record_staged_hashes(
        &keep.join(pristine_delta::STAGED_HASHES_NAME),
        delta.staged_hashes(),
    )?;

    // Unidentified junction engine (control) vs copied engine (cacheable mixed-package decisions).
    let engine = args.work.join("engine");
    fs::create_dir_all(&engine)?;
    for (name, target) in [
        ("runtime", root_repo.join("resources/runtime")),
        ("tools", root_repo.join("tools")),
        ("catalog", root_repo.join("resources/catalog")),
        ("catalog_id", root_repo.join("resources/catalog_id")),
    ] {
        link_dir(&engine.join(name), &target)?;
    }

    let identified = args.work.join("engine-copy");
    copy_tree(
        &root_repo.join("tools"),
        &identified.join("tools"),
        &["__pycache__", "research"],
    )?;
    copy_tree(
        &root_repo.join("resources/runtime"),
        &identified.join("runtime"),
        &["__pycache__"],
    )?;
    for name in ["catalog", "catalog_id"] {
        copy_tree(
            &root_repo.join("resources").join(name),
            &identified.join(name),
            &[],
        )?;
    }

    let mut failures = Vec::new();
    let cache = mixed::cache::Cache::default();
    let expectations = [
        ("after-update", args.expect_update),
        ("after-finish", args.expect_finish),
    ];

    for (label, expected) in expectations {
        let session_root = build_session(&args.cycle, label, &source, &args.work.join(label))?;
        let session_root = pyos::resolve(&session_root);
        // Simulate a refused build leaving behind legacy build directories before clear_build resets them.
        translation::own(&session_root)?;
        fs::create_dir_all(session_root.join("out"))?;
        fs::create_dir_all(session_root.join("game/WXQ_Data"))?;
        fs::write(session_root.join("staged-hashes.json"), "{}")?;
        build_checkpoint::clear_build(&session_root)?;

        let mut control_measured = None;
        let control_plan = match redownload::plan(
            &engine,
            &session_root,
            &keep,
            None,
            &cache,
            &mut control_measured,
            |error, _| error,
        ) {
            Ok((plan, _manifest)) => plan,
            Err(error) => {
                if !expected.is_empty()
                    || error.class != "PatchError"
                    || !error.message.contains(NOTHING_TO_REDOWNLOAD)
                {
                    return Err(error.into());
                }
                println!(
                    "ok   {label}: Re-download plans nothing (refused: {NOTHING_TO_REDOWNLOAD}), expected []"
                );
                continue;
            }
        };

        let planned = sorted_numeric(
            control_plan["packages"]
                .as_array()
                .ok_or("plan missing packages array")?
                .iter()
                .filter_map(|v| v.as_str().map(str::to_owned)),
        );
        let file_pkgs: BTreeSet<String> = control_plan["redownload"]
            .as_array()
            .ok_or("plan missing redownload array")?
            .iter()
            .filter_map(|v| v.as_str()?.split('/').next().map(str::to_owned))
            .collect();
        let files_sorted = sorted_numeric(file_pkgs);
        let ok = planned == expected && files_sorted == expected;
        println!(
            "{} {label}: Re-download plans {planned:?} ({} files), expected {expected:?}",
            if ok { "ok  " } else { "FAIL" },
            control_plan["redownload"].as_array().map_or(0, Vec::len),
        );
        if !ok {
            failures.push(label.to_owned());
        }

        let control_hashes = run_artifacts::read_record(&session_root.join("staged-hashes.json"))?;
        cache.clear();

        let mut rounds = Vec::new();
        for round_name in ["first", "again"] {
            let folder = session_root.join("redownload-plans").join(round_name);
            let mut measured = None;
            let (again, _manifest) = redownload::plan(
                &identified,
                &session_root,
                &keep,
                Some(&folder),
                &cache,
                &mut measured,
                |error, _| error,
            )?;
            let hashes = run_artifacts::read_record(&folder.join("staged-hashes.json"))?;
            rounds.push((again, hashes, measured));
        }

        let (first_plan, first_hashes, first_measured) = &rounds[0];
        let (second_plan, second_hashes, second_measured) = &rounds[1];
        let (first_stats, first_restores, first_copied) = first_measured
            .as_ref()
            .map(|(s, r, c)| (s.computed, s.recorded, *r, *c))
            .unwrap_or((0, 0, 0, 0))
            .pipe_tuple();
        let (second_reused, second_restores, second_proof) = second_measured
            .as_ref()
            .map_or((0, 0, 0), |(s, r, _)| (s.reused, *r, s.proof_bytes));
        let mixed_ran = first_stats.0 > 0;
        let reuse_ok = *first_plan == control_plan
            && *first_hashes == control_hashes
            && *second_plan == control_plan
            && *second_hashes == control_hashes
            && (!mixed_ran
                || (first_stats.1 >= 1 && second_reused >= 1 && second_restores < first_restores));
        println!(
            "{} {label}: the same session plans the same again, reusing its decision (first: computed {}, restores {}, copied {} B; again: reused {}, restores {}, proof hashed {} B)",
            if reuse_ok { "ok  " } else { "FAIL" },
            first_stats.0,
            first_restores,
            first_copied,
            second_reused,
            second_restores,
            second_proof,
        );
        if !reuse_ok {
            failures.push(format!("{label} reuse"));
        }
    }

    let _ = fs::remove_dir_all(&args.work);
    Ok(if failures.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

trait TupleHelper {
    fn pipe_tuple(self) -> ((u64, u64), u64, u64);
}

impl TupleHelper for (u64, u64, u64, u64) {
    fn pipe_tuple(self) -> ((u64, u64), u64, u64) {
        ((self.0, self.1), self.2, self.3)
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numeric_sort_orders_packages_numerically() {
        let got = sorted_numeric(vec![
            "21".into(),
            "1".into(),
            "10".into(),
            "1050016095".into(),
        ]);
        assert_eq!(got, vec!["1", "10", "21", "1050016095"]);
    }

    #[test]
    fn parse_list_handles_empty_and_csv() {
        assert!(parse_list("").is_empty());
        assert_eq!(parse_list("1,10,21"), vec!["1", "10", "21"]);
    }
}
