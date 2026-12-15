//! Headless CLI for `hokace-core` (`--smoketest`, `--selftest`, `--pc-selftest`, `--pc-job`).

use std::env;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use hokace_codecs::{astc_encode, bc7, lz4, texture, zstd};
use hokace_core::build_device_patch::{self, Options};
use hokace_core::catalog_supplement::Supplement;
use hokace_core::pc_edition::job;
use hokace_core::unity_package_installer::RuntimeStager;
use hokace_core::{android_engine, extra_text, languages, package_rebuild, pc_edition, pyos};
use hokace_qtsvfs::DllLoader;
use serde_json::{Value, json};

const ZSTD_SAMPLE: &[u8] =
    b"\x28\xb5\x2f\xfd\x60\xb0\x03\x55\x00\x00\x18abc\x01\x00\xaa\xf8\xbb\x21";

// Minimal 1x1 RGBA PNG generated once for codec smoke verification.
const PNG_1X1_RGBA: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
    0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0xF8, 0xCF, 0xC0, 0xF0,
    0x1F, 0x00, 0x05, 0x00, 0x01, 0xFF, 0x89, 0x99, 0x3D, 0x1D, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45,
    0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
];

struct LogSink {
    file: Option<File>,
}

impl LogSink {
    fn open(path: &Path) -> Self {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let file = File::create(path).ok();
        Self { file }
    }

    fn line(&mut self, msg: &str) {
        if let Some(file) = self.file.as_mut() {
            let _ = writeln!(file, "{msg}");
            let _ = file.flush();
        }
    }
}

fn log_path_for(out: &Path) -> PathBuf {
    let name = out
        .file_name()
        .map(|n| format!("{}.log", n.to_string_lossy()))
        .unwrap_or_else(|| "hokace-cli.log".to_owned());
    out.with_file_name(name)
}

fn write_json_atomic(path: &Path, value: &Value) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("create dir {}: {e}", parent.display()))?;
    }
    let tmp = path.with_extension("tmp");
    let text = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    fs::write(&tmp, text).map_err(|e| format!("write {}: {e}", tmp.display()))?;
    fs::rename(&tmp, path).map_err(|e| format!("rename {}: {e}", path.display()))?;
    Ok(())
}

fn locate_resources() -> Option<PathBuf> {
    if let Ok(from_env) = env::var("HOKACE_RESOURCES_DIR") {
        let p = PathBuf::from(from_env);
        if p.is_dir() {
            return Some(p);
        }
    }
    if let Ok(exe) = env::current_exe()
        && let Some(dir) = exe.parent()
    {
        for candidate in [
            dir.join("resources"),
            dir.join("data").join("resources"),
            dir.parent()
                .map(|p| p.join("resources"))
                .unwrap_or_default(),
        ] {
            if candidate.is_dir() {
                return Some(candidate);
            }
        }
    }
    if let Ok(cwd) = env::current_dir() {
        let candidate = cwd.join("resources");
        if candidate.is_dir() {
            return Some(candidate);
        }
    }
    None
}

fn run_smoketest_checks(
    resources: Option<&Path>,
    log: &mut LogSink,
) -> Result<Vec<String>, String> {
    let mut passed = Vec::new();

    if !package_rebuild::REBUILD_PACKAGES.is_empty() {
        return Err("expected empty REBUILD_PACKAGES configuration".to_owned());
    }
    passed.push("core configuration".to_owned());
    log.line("ok  core configuration");

    let sample: Vec<u8> = (0_u8..=255).cycle().take(16 * 1024).collect();
    let lz4_block = lz4::compress_hc12(&sample).map_err(|e| format!("lz4 compress: {e}"))?;
    let lz4_back =
        lz4::decompress(&lz4_block, sample.len()).map_err(|e| format!("lz4 decompress: {e}"))?;
    if lz4_back != sample {
        return Err("lz4 round trip mismatch".to_owned());
    }
    passed.push("lz4".to_owned());
    log.line("ok  lz4");

    let oodle = hokace_oodle::encode_stored(&sample);
    let oodle_back =
        hokace_oodle::decode(&oodle, sample.len()).map_err(|e| format!("oodle decode: {e}"))?;
    if oodle_back != sample {
        return Err("oodle round trip mismatch".to_owned());
    }
    passed.push("oodle".to_owned());
    log.line("ok  oodle");

    let zstd_back = zstd::decompress(ZSTD_SAMPLE, 0).map_err(|e| format!("zstd decompress: {e}"))?;
    if zstd_back != b"abc".repeat(400) {
        return Err("zstd decompress mismatch".to_owned());
    }
    passed.push("zstandard".to_owned());
    log.line("ok  zstandard");

    let color = [18_u8, 52, 86, 255];
    let astc_block = astc_encode::encode_solid_block(color);
    let astc_back =
        texture::decode_astc(&astc_block, 4, 4, 4, 4).map_err(|e| format!("astc decode: {e}"))?;
    if astc_back != color.repeat(16) {
        return Err("astc round trip mismatch".to_owned());
    }
    passed.push("astc round trip".to_owned());
    log.line("ok  astc round trip");

    let rgba = [0_u8; 64];
    let bc7_block = bc7::encode_block(&rgba).map_err(|e| format!("bc7 encode: {e}"))?;
    let bc7_back = texture::decode_bc7(&bc7_block, 4, 4).map_err(|e| format!("bc7 decode: {e}"))?;
    if bc7_back != rgba.to_vec() {
        return Err("bc7 round trip mismatch".to_owned());
    }
    passed.push("bc7 round trip".to_owned());
    log.line("ok  bc7 round trip");

    let (w, h, pixels) =
        hokace_codecs::png::decode_rgba(PNG_1X1_RGBA).map_err(|e| format!("png decode: {e}"))?;
    if (w, h, pixels.len()) != (1, 1, 4) {
        return Err(format!("png decode unexpected dims: {w}x{h}"));
    }
    passed.push("png".to_owned());
    log.line("ok  png");

    let game_id = pc_edition::game_id(r"C:\Games\WXQ");
    if game_id.len() != 24 {
        return Err(format!("unexpected pc game_id length: {}", game_id.len()));
    }
    passed.push("pc_edition engine".to_owned());
    log.line("ok  pc_edition engine");

    if let Some(res_dir) = resources {
        if res_dir.join(languages::ENGLISH.catalog).join("catalog.json.gz").is_file() {
            let report = android_engine::preflight_typed(res_dir)
                .map_err(|e| format!("android_engine preflight: {}", e.message()))?;
            let _ = report;
            passed.push("catalogs".to_owned());
            log.line("ok  catalogs");
        }
        let supp_path = res_dir.join("catalog_supplement.json");
        if supp_path.is_file() {
            Supplement::load(&supp_path).map_err(|e| format!("catalog supplement: {e}"))?;
            passed.push("catalog supplement".to_owned());
            log.line("ok  catalog supplement");
        }
    }

    Ok(passed)
}

pub fn smoketest(out: &Path) -> Result<(), String> {
    fs::create_dir_all(out).map_err(|e| format!("create smoketest dir: {e}"))?;
    let mut log = LogSink::open(&log_path_for(out));
    let resources = locate_resources();
    match run_smoketest_checks(resources.as_deref(), &mut log) {
        Ok(passed) => {
            let report = json!({
                "ok": true,
                "passed": passed,
            });
            write_json_atomic(&out.join("smoketest.json"), &report)?;
            Ok(())
        }
        Err(err) => {
            log.line(&format!("ERROR: {err}"));
            let report = json!({
                "ok": false,
                "error": err,
                "passed": [],
            });
            let _ = write_json_atomic(&out.join("smoketest.json"), &report);
            Err(err)
        }
    }
}

fn selftest(game: &Path, out: &Path, language_code: &str) -> Result<(), String> {
    fs::create_dir_all(out).map_err(|e| format!("create selftest dir: {e}"))?;
    let mut log = LogSink::open(&log_path_for(out));
    let resources =
        locate_resources().ok_or_else(|| "could not locate resources directory".to_owned())?;
    let lang = languages::get(language_code).map_err(|e| e.to_string())?;
    let catalog_dir = resources.join(lang.catalog);
    let supplement = Supplement::load(&resources.join("catalog_supplement.json"))?;
    let mut stager = RuntimeStager;
    let built = build_device_patch::build_patch(
        game,
        &catalog_dir,
        &out.join("staged"),
        &out.join("build"),
        &Options::default(),
        &supplement,
        &mut stager,
        &mut |line| log.line(&line),
    )
    .map_err(|e| e.to_string())?;
    let packages: Vec<Value> = built
        .summary
        .get("packages")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .map(|pkg| {
                    json!([
                        pkg.get("package_id"),
                        pkg.get("stage_report").and_then(|r| r.get("replacement_count")),
                    ])
                })
                .collect()
        })
        .unwrap_or_default();
    write_json_atomic(
        &out.join("selftest.json"),
        &json!({ "ok": true, "packages": packages }),
    )?;
    Ok(())
}

fn pc_selftest(game: &Path, out: &Path, cycle_assets: &[u64]) -> Result<(), String> {
    fs::create_dir_all(out).map_err(|e| format!("create pc_selftest dir: {e}"))?;
    let mut log = LogSink::open(&log_path_for(out));
    let resources =
        locate_resources().ok_or_else(|| "could not locate resources directory".to_owned())?;
    let supplement = resources.join("catalog_supplement.json");
    let work = out.join("work");
    let mut lang_reports = serde_json::Map::new();
    for lang in languages::LANGUAGES {
        let req = job::Request {
            action: "status",
            game,
            work: &work,
            resources: &resources,
            supplement: &supplement,
            version: hokace_core::VERSION,
            language: lang.code,
            quick: false,
            cycle_assets,
            follow_btree: false,
        };
        let value = job::run(&req, DllLoader, &mut |line| {
            log.line(line);
            Ok(())
        })
        .map_err(|err| format_job_error(err))?;
        lang_reports.insert(lang.code.to_owned(), value);
    }
    write_json_atomic(
        &out.join("pc_selftest.json"),
        &json!({ "ok": true, "languages": lang_reports }),
    )?;
    Ok(())
}

fn format_job_error(err: job::Error) -> String {
    match err {
        job::Error::Core(e) => e.to_string(),
        job::Error::User { keys, values } => format!("keys={keys:?}, values={values}"),
    }
}

fn pc_job(args: &[String]) -> i32 {
    let action = &args[0];
    let game = Path::new(&args[1]);
    let work = Path::new(&args[2]);
    let answer = Path::new(&args[3]);
    let language = &args[4];
    let options = &args[5..];

    let mut log = LogSink::open(&log_path_for(answer));
    let outcome = (|| -> Result<Value, job::Error> {
        let quick = action == "status" && options.len() == 1 && options[0] == "--quick-status";
        let mut cycle_assets = Vec::new();
        if !options.is_empty() && !quick {
            if options.len() != 2 || options[0] != "--cycle-asset" {
                return Err(job::Error::Core(hokace_core::scan::PyError::new(
                    "ValueError",
                    format!("unknown PC job options {options:?}"),
                )));
            }
            cycle_assets = extra_text::resolve_candidates(&options[1])?;
        }
        let resources = locate_resources().ok_or_else(|| {
            job::Error::Core(hokace_core::scan::PyError::new(
                "ValueError",
                "could not locate resources directory",
            ))
        })?;
        let supplement = resources.join("catalog_supplement.json");
        let req = job::Request {
            action,
            game,
            work,
            resources: &resources,
            supplement: &supplement,
            version: hokace_core::VERSION,
            language,
            quick,
            cycle_assets: &cycle_assets,
            follow_btree: false,
        };
        job::run(&req, DllLoader, &mut |line| {
            log.line(line);
            Ok(())
        })
    })();

    let (ok, payload) = match outcome {
        Ok(result) => (true, json!({ "ok": true, "result": result })),
        Err(job::Error::User { keys, values }) => (
            false,
            json!({
                "ok": false,
                "keys": keys,
                "error": keys.join(", "),
                "values": values,
            }),
        ),
        Err(job::Error::Core(err)) => (
            false,
            json!({
                "ok": false,
                "keys": ["pc_engine_failed"],
                "error": err.to_string(),
                "values": { "detail": err.to_string() },
            }),
        ),
    };
    let _ = pyos::mkdir(answer.parent().unwrap_or_else(|| Path::new(".")), true);
    if let Err(err) = write_json_atomic(answer, &payload) {
        log.line(&format!("failed to write answer: {err}"));
        return 1;
    }
    if ok { 0 } else { 1 }
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.len() == 2 && args[0] == "--smoketest" {
        return match smoketest(Path::new(&args[1])) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("smoketest failed: {err}");
                ExitCode::from(1)
            }
        };
    }
    if (args.len() == 3 || args.len() == 4) && args[0] == "--selftest" {
        let lang = args
            .get(3)
            .map(String::as_str)
            .unwrap_or(languages::DEFAULT_LANGUAGE);
        return match selftest(Path::new(&args[1]), Path::new(&args[2]), lang) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("selftest failed: {err}");
                ExitCode::from(1)
            }
        };
    }
    if (args.len() == 3 || args.len() == 5) && args[0] == "--pc-selftest" {
        let mut cycle = Vec::new();
        if args.len() == 5 {
            if args[3] != "--cycle-asset" {
                eprintln!("unknown option {}; expected --cycle-asset <hash>", args[3]);
                return ExitCode::from(2);
            }
            match extra_text::resolve_candidates(&args[4]) {
                Ok(c) => cycle = c,
                Err(err) => {
                    eprintln!("invalid --cycle-asset: {err}");
                    return ExitCode::from(2);
                }
            }
        }
        return match pc_selftest(Path::new(&args[1]), Path::new(&args[2]), &cycle) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("pc-selftest failed: {err}");
                ExitCode::from(1)
            }
        };
    }
    if (6..=8).contains(&args.len()) && args[0] == "--pc-job" {
        return ExitCode::from(pc_job(&args[1..]) as u8);
    }

    eprintln!(
        "Usage:\n  hokace-cli --smoketest <out-dir>\n  hokace-cli --selftest <game> <out-dir> [language]\n  hokace-cli --pc-selftest <game> <out-dir> [--cycle-asset <hash>]\n  hokace-cli --pc-job <action> <game> <work> <answer.json> <language> [--quick-status | --cycle-asset <hash>]"
    );
    ExitCode::from(2)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_temp_dir(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        env::temp_dir().join(format!("hokace-cli-{name}-{}-{nanos}", std::process::id()))
    }

    #[test]
    fn smoketest_writes_ok_json_and_passed_list() {
        let dir = unique_temp_dir("smoke");
        smoketest(&dir).expect("smoketest should succeed");
        let report_path = dir.join("smoketest.json");
        assert!(report_path.is_file(), "smoketest.json must exist");
        let raw = fs::read_to_string(&report_path).expect("read smoketest.json");
        let parsed: Value = serde_json::from_str(&raw).expect("valid json");
        assert_eq!(parsed["ok"], json!(true));
        let passed = parsed["passed"].as_array().expect("passed array");
        assert!(passed.iter().any(|v| v == "lz4"));
        assert!(passed.iter().any(|v| v == "oodle"));
        assert!(passed.iter().any(|v| v == "zstandard"));
        assert!(passed.iter().any(|v| v == "astc round trip"));
        assert!(passed.iter().any(|v| v == "bc7 round trip"));
        assert!(passed.iter().any(|v| v == "png"));
        assert!(passed.iter().any(|v| v == "pc_edition engine"));
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_file(log_path_for(&dir));
    }
}
