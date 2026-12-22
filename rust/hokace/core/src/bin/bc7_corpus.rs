//! Generate and replay BC7 recordings and time native PC catalog builds.

use std::collections::{BTreeMap, HashSet};
use std::error::Error;
use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::{self, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::Instant;

use hokace_codecs::bc7::{encode_block, encode_block_search, encode_mode};
use hokace_core::{pc_catalog, pyos};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

const USAGE: &str = "Usage: bc7_corpus synthetic --work <dir>\n       bc7_corpus replay --work <dir> [--backend native] [--final] [--timing]\n       bc7_corpus check-native --work <reference-dir>\n       bc7_corpus capture --game <copy> --work <dir> [--languages en id]\n       bc7_corpus time-build --game <copy> --work <dir> [--languages en id] [--runs 3] [--encoder native]";
const VERSION: &str = include_str!("../../../../../VERSION");
const MODES: [(u32, u32); 5] = [(6, 0), (5, 0), (4, 0), (4, 1), (7, 0)];
const RGBA_BYTES: usize = 64;
const BLOCK_BYTES: usize = 16;
const MODE_BYTES: usize = BLOCK_BYTES + RGBA_BYTES;
const RECORD_BYTES: usize = RGBA_BYTES + BLOCK_BYTES + MODES.len() * MODE_BYTES;
const FAILURE_LIMIT: usize = 5;
const SYNTHETIC_SEED: u32 = 7;
const RANDOM_BLOCKS: usize = 2000;

type Rgba = [u8; RGBA_BYTES];
type Pixel = [u8; 4];

const MT_WORDS: usize = 624;

/// The single-word integer seed and getrandbits path of CPython's `random.Random`.
struct PythonRandom {
    words: [u32; MT_WORDS],
    next: usize,
}

impl PythonRandom {
    fn new(seed: u32) -> Self {
        let mut words = [0u32; MT_WORDS];
        words[0] = 19_650_218;
        for i in 1..MT_WORDS {
            let previous = words[i - 1];
            words[i] = (previous ^ (previous >> 30))
                .wrapping_mul(1_812_433_253)
                .wrapping_add(i as u32);
        }

        // CPython seeds by an array of 32-bit words, even for a one-word seed.
        let mut i = 1;
        for step in 0..(2 * MT_WORDS - 1) {
            let previous = words[i - 1];
            let mix = previous ^ (previous >> 30);
            words[i] = if step < MT_WORDS {
                (words[i] ^ mix.wrapping_mul(1_664_525)).wrapping_add(seed)
            } else {
                (words[i] ^ mix.wrapping_mul(1_566_083_941)).wrapping_sub(i as u32)
            };
            i += 1;
            if i == MT_WORDS {
                words[0] = words[MT_WORDS - 1];
                i = 1;
            }
        }
        words[0] = 0x8000_0000;
        Self {
            words,
            next: MT_WORDS,
        }
    }

    fn next_word(&mut self) -> u32 {
        if self.next == MT_WORDS {
            for i in 0..MT_WORDS {
                let high = self.words[i] & 0x8000_0000;
                let low = self.words[(i + 1) % MT_WORDS] & 0x7fff_ffff;
                let word = high | low;
                let odd_mask = 0u32.wrapping_sub(word & 1);
                self.words[i] =
                    self.words[(i + 397) % MT_WORDS] ^ (word >> 1) ^ (odd_mask & 0x9908_b0df);
            }
            self.next = 0;
        }
        let mut word = self.words[self.next];
        self.next += 1;
        word ^= word >> 11;
        word ^= (word << 7) & 0x9d2c_5680;
        word ^= (word << 15) & 0xefc6_0000;
        word ^ (word >> 18)
    }

    fn below(&mut self, bound: u32) -> u32 {
        // `_randbelow_with_getrandbits` uses bound.bit_length(), including for powers of two.
        loop {
            let value = self.next_word() >> bound.leading_zeros();
            if value < bound {
                return value;
            }
        }
    }

    fn byte(&mut self) -> u8 {
        self.below(256) as u8
    }

    fn choose<T: Copy>(&mut self, items: &[T]) -> T {
        items[self.below(items.len() as u32) as usize]
    }
}

fn synthetic_inputs() -> impl Iterator<Item = Rgba> {
    use std::array::from_fn;

    let white = [255; 4];
    let red = [255, 0, 0, 255];
    let alpha_levels = [
        0, 0, 40, 200, 0, 30, 220, 255, 10, 180, 255, 255, 120, 255, 255, 255,
    ];
    let fixed: [[Pixel; 16]; 13] = [
        [[0; 4]; 16],
        [white; 16],
        [[200, 100, 50, 255]; 16],
        [[255, 0, 255, 0]; 16],
        from_fn(|i| [17, 200, 33, i as u8 * 17]),
        from_fn(|i| [255, 255, 255, if i % 4 < 2 { 255 } else { 0 }]),
        from_fn(|i| [255, 255, 255, if i < 8 { 255 } else { 0 }]),
        from_fn(|i| if i % 2 == 0 { [0, 0, 255, 255] } else { red }),
        from_fn(|i| {
            if (i / 4 + i) % 2 == 0 {
                [0, 255, 0, 255]
            } else {
                red
            }
        }),
        from_fn(|i| if i < 8 { [0, 0, 0, 255] } else { white }),
        from_fn(|i| [i as u8 * 16, 255 - i as u8 * 16, 128, 255]),
        alpha_levels.map(|alpha| [255, 255, 255, alpha]),
        from_fn(|i| {
            [
                240,
                200,
                120,
                if matches!(i, 5 | 6 | 9 | 10) { 255 } else { 3 },
            ]
        }),
    ];
    let mut rng = PythonRandom::new(SYNTHETIC_SEED);
    let random = (0..RANDOM_BLOCKS).map(move |index| match index % 4 {
        0 => from_fn(|_| from_fn(|_| rng.byte())),
        1 => {
            let a = from_fn(|_| rng.byte());
            let b = from_fn(|_| rng.byte());
            let mask = rng.below(1 << 16);
            from_fn(|i| {
                let [r, g, b] = if mask >> i & 1 == 0 { a } else { b };
                let alpha = rng.byte(); // Python evaluates the tuple before calling choice.
                [r, g, b, rng.choose(&[0, 255, alpha])]
            })
        }
        2 => from_fn(|_| {
            let alpha = rng.byte();
            [255, 255, 255, rng.choose(&[0, 0, 255, 255, alpha])]
        }),
        _ => {
            let palette: [Pixel; 2] = from_fn(|_| from_fn(|_| rng.below(4) as u8 * 85));
            from_fn(|_| rng.choose(&palette))
        }
    });
    fixed
        .into_iter()
        .chain(random)
        .map(|pixels| from_fn(|i| pixels[i / 4][i % 4]))
}

fn synthetic(work: &Path) -> Result<ExitCode, Box<dyn Error>> {
    let mut blob = Vec::new();
    for rgba in synthetic_inputs() {
        let block = encode_block(&rgba)?;
        append_record(&mut blob, &rgba, &block)?;
    }
    write_corpus(work, "synthetic", &blob, json!({"seed": SYNTHETIC_SEED}))?;
    Ok(ExitCode::SUCCESS)
}

fn append_record(
    blob: &mut Vec<u8>,
    rgba: &Rgba,
    final_block: &[u8; 16],
) -> Result<(), Box<dyn Error>> {
    blob.extend(rgba);
    blob.extend(final_block);
    for (mode, index_mode) in MODES {
        let (block, pixels) = mode_output(rgba, mode, index_mode)?;
        blob.extend(block);
        blob.extend(pixels);
    }
    Ok(())
}

fn environment() -> Value {
    json!({
        "encoder": "hokace-codecs",
        "platform": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "cpus": std::thread::available_parallelism().ok().map(usize::from),
        "patcher": VERSION.trim(),
    })
}

fn write_corpus(
    work: &Path,
    name: &str,
    blob: &[u8],
    mut metadata: Value,
) -> Result<(), Box<dyn Error>> {
    let folder = work.join("corpus");
    let records = blob.len() / RECORD_BYTES;
    let sha256 = hex(&Sha256::digest(blob));
    let mut inputs = Sha256::new();
    let mut finals = Sha256::new();
    for record in blob.as_chunks::<RECORD_BYTES>().0 {
        inputs.update(&record[..RGBA_BYTES]);
        finals.update(&record[RGBA_BYTES..RGBA_BYTES + BLOCK_BYTES]);
    }
    metadata["environment"] = environment();
    metadata["records"] = json!(records);
    metadata["record_bytes"] = json!(RECORD_BYTES);
    metadata["modes"] = json!(MODES);
    metadata["sha256"] = json!(sha256);
    metadata["inputs_sha256"] = json!(hex(&inputs.finalize()));
    metadata["finals_sha256"] = json!(hex(&finals.finalize()));
    fs::create_dir_all(&folder)?;
    fs::write(folder.join(format!("{name}.bin")), blob)?;
    fs::write(
        folder.join(format!("{name}.json")),
        serde_json::to_vec_pretty(&metadata)?,
    )?;
    println!("{name}: {records} records, sha256 {}", &sha256[..16]);
    Ok(())
}

fn corpus_paths(work: &Path) -> io::Result<Vec<PathBuf>> {
    let entries = match fs::read_dir(work.join("corpus")) {
        Ok(entries) => entries,
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
            ) =>
        {
            return Ok(Vec::new());
        }
        Err(error) => return Err(error),
    };
    let mut paths = Vec::new();
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let matches = if cfg!(windows) {
            name.to_ascii_lowercase().ends_with(".bin")
        } else {
            name.ends_with(".bin")
        };
        if matches {
            paths.push(entry.path());
        }
    }
    if cfg!(windows) {
        paths.sort_by_cached_key(|path| path.to_string_lossy().to_lowercase());
    } else {
        paths.sort();
    }
    Ok(paths)
}

fn hex(bytes: &[u8]) -> String {
    let mut output = String::with_capacity(2 * bytes.len());
    for byte in bytes {
        let _ = write!(output, "{byte:02x}");
    }
    output
}

fn mode_output(
    rgba: &Rgba,
    mode: u32,
    index_mode: u32,
) -> Result<([u8; BLOCK_BYTES], Rgba), String> {
    encode_mode(rgba, mode, index_mode)
        .ok_or_else(|| format!("no BC7 mode {mode} with index mode {index_mode}"))
}

fn check_native(work: &Path) -> Result<ExitCode, Box<dyn Error>> {
    let mut first = [0; RECORD_BYTES];
    File::open(work.join("corpus/native-check.bin"))?.read_exact(&mut first)?;
    let (input, rest) = first.split_first_chunk::<RGBA_BYTES>().unwrap();
    let expected = rest.first_chunk::<BLOCK_BYTES>().unwrap();
    let (winner, tried) = encode_block_search(input)?;
    if expected[0] != 0x80 || winner != *expected || tried != MODES.len() {
        return Err("The smoke fixture did not produce the recorded mode 7 result".into());
    }
    for (mode, index) in [(3, 0), (8, 0), (6, 1), (4, 2)] {
        if encode_mode(input, mode, index).is_some() {
            return Err(format!("Unsupported BC7 mode {mode}/{index} was accepted").into());
        }
    }
    println!("Mode 7 smoke fixture and unsupported-mode refusals match");
    replay(work, true, false)
}

fn replay(work: &Path, compare_final: bool, timing: bool) -> Result<ExitCode, Box<dyn Error>> {
    let mut failures = 0;
    let mut searched = 0;
    let mut mode7 = 0;
    let mut checked = Vec::new();
    for path in corpus_paths(work)? {
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        let file = File::open(&path).map_err(|error| format!("{}: {error}", path.display()))?;
        let metadata = file.metadata()?;
        if !metadata.is_file() {
            return Err(format!("{}: expected a corpus file", path.display()).into());
        }
        let size = metadata.len();
        if size == 0 {
            continue;
        }
        if !size.is_multiple_of(RECORD_BYTES as u64) {
            println!("{name}: {size} bytes is not a whole number of {RECORD_BYTES}-byte records");
            return Ok(ExitCode::FAILURE);
        }
        let count = size / RECORD_BYTES as u64;
        let mut reader = BufReader::new(file);
        let mut record = [0; RECORD_BYTES];
        for index in 0..count {
            reader.read_exact(&mut record)?;
            let (rgba, expected) = record
                .split_first_chunk::<RGBA_BYTES>()
                .ok_or("missing RGBA")?;
            let (expected_final, expected_modes) = expected.split_at(BLOCK_BYTES);
            for ((mode, index_mode), expected) in MODES
                .into_iter()
                .zip(expected_modes.as_chunks::<MODE_BYTES>().0)
            {
                let (expected_block, expected_pixels) = expected.split_at(BLOCK_BYTES);
                let (block, pixels) = mode_output(rgba, mode, index_mode)?;
                let part = if block != expected_block {
                    "block"
                } else if pixels != expected_pixels {
                    "decoded pixels"
                } else {
                    continue;
                };
                println!(
                    "MISMATCH {name}[{index}] mode {mode}/{index_mode} {part}: input {} expected {} got {}",
                    hex(rgba),
                    hex(expected_block),
                    hex(&block)
                );
                failures += 1;
                if failures >= FAILURE_LIMIT {
                    return Ok(ExitCode::FAILURE);
                }
            }
            if compare_final {
                let (block, tried) = encode_block_search(rgba)?;
                searched += usize::from(tried > 0);
                mode7 += usize::from(tried == MODES.len());
                // The reference checks the failure limit only after per-mode mismatches.
                if block != expected_final {
                    println!("FINAL MISMATCH {name}[{index}] input {}", hex(rgba));
                    failures += 1;
                }
            }
        }

        let verdict = if failures == 0 { "matches" } else { "DIFFERS" };
        print!(
            "{name}: {count} records x {} modes, native {verdict}",
            MODES.len()
        );
        if compare_final && failures == 0 {
            print!(
                "; encode_block matches, searched {{'native': {searched}, 'python': 0}}, mode 7 {{'native': {mode7}, 'python': 0}}"
            );
        }
        println!();
        checked.push(path);
    }
    if checked.is_empty() {
        println!("No BC7 records found in corpus");
        return Ok(ExitCode::FAILURE);
    }
    if timing {
        for path in &checked {
            time_encoder(path)?;
        }
    }
    Ok(ExitCode::from(u8::from(failures != 0)))
}

fn time_encoder(path: &Path) -> Result<(), Box<dyn Error>> {
    let blob = fs::read(path)?;
    let inputs = blob
        .as_chunks::<RECORD_BYTES>()
        .0
        .iter()
        .map(|record| record[..RGBA_BYTES].try_into())
        .collect::<Result<Vec<Rgba>, _>>()?;
    let mut runs = [0.0; 3];
    for seconds in &mut runs {
        let start = Instant::now();
        for rgba in &inputs {
            std::hint::black_box(encode_block(rgba)?);
        }
        *seconds = start.elapsed().as_secs_f64();
    }
    let mut sorted = runs;
    sorted.sort_by(f64::total_cmp);
    let [first, second, third] = runs;
    let name = path.file_stem().unwrap_or_default().to_string_lossy();
    println!(
        "{name}: encode_block via native over {} blocks: median {:.3} s ({first:.3}, {second:.3}, {third:.3})",
        inputs.len(),
        sorted[1]
    );
    Ok(())
}

fn game_version(game: &Path) -> Option<String> {
    let bytes = fs::read(game.join("LocalFileList.json")).ok()?;
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
    let list: Value = serde_json::from_slice(bytes).ok()?;
    ["version", "Version", "resVersion", "ResVersion"]
        .into_iter()
        .find_map(|key| list.get(key))
        .map(pyos::py_str)
}

fn catalog_request<'a>(
    game: &'a Path,
    work: &'a Path,
    language: &'a str,
    previous: &'a BTreeMap<String, String>,
) -> pc_catalog::BuildRequest<'a> {
    pc_catalog::BuildRequest {
        game,
        resources: Path::new("resources"),
        supplement: Path::new("resources/catalog_supplement"),
        work,
        version: VERSION.trim(),
        language,
        previous,
        cycle_assets: &[],
        follow_btree: false,
        foreign_base: false,
    }
}

fn capture(game: &Path, work: &Path, languages: &[String]) -> Result<ExitCode, Box<dyn Error>> {
    let (game, work) = prepare_work(game, work, languages)?;
    if !pyos::resolve(&work.join("corpus")).starts_with(&work) {
        return Err("The corpus directory must stay under the work directory".into());
    }
    for language in languages {
        let folder = work.join(format!("capture-{language}"));
        fresh_dir(&folder, "capture")?;
        let mut searched = Vec::new();
        let mut calls = 0;
        let mut mode7 = 0;
        pc_catalog::build_with_bc7(
            &catalog_request(&game, &folder, language, &BTreeMap::new()),
            &mut |_| Ok(()),
            &mut |atlas, rgba| {
                calls += 1;
                let (block, tried) = encode_block_search(rgba)?;
                if tried > 0 {
                    searched.push((*rgba, block, atlas.to_owned()));
                    mode7 += usize::from(tried == MODES.len());
                }
                Ok(block)
            },
        )?;
        let mut atlas_blocks = BTreeMap::new();
        let mut kept: BTreeMap<_, usize> = MODES
            .into_iter()
            .map(|(mode, index)| (format!("{mode}/{index}"), 0))
            .chain([("initial".to_owned(), 0)])
            .collect();
        let mut distinct = HashSet::new();
        let mut blob = Vec::new();
        for (rgba, block, atlas) in &searched {
            *atlas_blocks.entry(atlas).or_insert(0) += 1;
            distinct.insert(rgba);
            let start = blob.len();
            append_record(&mut blob, rgba, block)?;
            let winner = MODES
                .iter()
                .enumerate()
                .find_map(|(index, (mode, variant))| {
                    let at = start + RGBA_BYTES + BLOCK_BYTES + index * MODE_BYTES;
                    (blob[at..at + BLOCK_BYTES] == *block).then(|| format!("{mode}/{variant}"))
                });
            *kept
                .entry(winner.unwrap_or_else(|| "initial".to_owned()))
                .or_default() += 1;
        }
        write_corpus(
            &work,
            &format!("game-{language}"),
            &blob,
            json!({
                "language": language, "game": game, "game_version": game_version(&game),
                "atlas_blocks": atlas_blocks, "calls": { "encode_block": calls, "searched": searched.len(), "mode7": mode7 },
                "kept": kept, "distinct_inputs": distinct.len(),
            }),
        )?;
    }
    Ok(ExitCode::SUCCESS)
}

fn build_worker(game: &Path, work: &Path, language: &str) -> Result<ExitCode, Box<dyn Error>> {
    let stage = pc_catalog::build(
        &catalog_request(game, work, language, &BTreeMap::new()),
        &mut |_| Ok(()),
    )?;
    println!(
        "{}",
        json!({
            "timings": stage.timings.into_iter().map(|(name, seconds)| (name, round_seconds(seconds))).collect::<BTreeMap<_, _>>(),
            "cached": stage.cached, "patched": stage.patched.len(), "skipped": stage.skipped,
        })
    );
    Ok(ExitCode::SUCCESS)
}

fn measure_build(game: &Path, work: &Path, language: &str) -> Result<Value, Box<dyn Error>> {
    let started = Instant::now();
    let output = Command::new(std::env::current_exe()?)
        .arg("__time-build-worker")
        .arg(game)
        .arg(work)
        .arg(language)
        .output()?;
    let wall = started.elapsed().as_secs_f64();
    if !output.status.success() {
        return Err(format!(
            "PC catalog build for {language} failed ({}): {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        )
        .into());
    }
    let mut report: Value = serde_json::from_slice(&output.stdout)?;
    let mut timing = report["timings"]
        .take()
        .as_object_mut()
        .map(std::mem::take)
        .ok_or("Missing PC catalog timings")?;
    timing.insert("wall".into(), json!(round_seconds(wall)));
    for key in ["cached", "patched", "skipped"] {
        timing.insert(key.into(), report[key].take());
    }
    Ok(Value::Object(timing))
}

fn round_seconds(seconds: f64) -> f64 {
    (seconds * 100.0).round_ties_even() / 100.0
}

fn median(samples: &[Value], key: &str) -> Result<f64, Box<dyn Error>> {
    let mut values = samples
        .iter()
        .map(|sample| sample[key].as_f64().ok_or("Missing PC catalog timing"))
        .collect::<Result<Vec<_>, _>>()?;
    values.sort_by(f64::total_cmp);
    Ok((values[values.len() / 2] + values[(values.len() - 1) / 2]) / 2.0)
}

fn prepare_work(
    game: &Path,
    work: &Path,
    languages: &[String],
) -> Result<(PathBuf, PathBuf), Box<dyn Error>> {
    let game = pyos::resolve(game);
    let work = pyos::resolve(work);
    if !game.join("WXQ_Data/Package").is_dir() {
        return Err("Expected a PC game copy with WXQ_Data/Package".into());
    }
    if work.starts_with(&game) || work.starts_with(pyos::resolve(Path::new("resources"))) {
        return Err("Use a work directory outside the PC game copy and bundled resources".into());
    }
    let mut seen = HashSet::new();
    for language in languages {
        hokace_core::languages::get(language)?;
        if !seen.insert(language) {
            return Err(format!("Language {language} appears more than once").into());
        }
    }
    fs::create_dir_all(&work)?;
    Ok((game, work))
}

fn fresh_dir(path: &Path, operation: &str) -> Result<(), Box<dyn Error>> {
    match fs::create_dir(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Err(format!(
            "{} exists; {operation} needs a fresh work folder",
            path.display()
        )
        .into()),
        Err(error) => Err(error.into()),
    }
}

fn time_build(
    game: &Path,
    work: &Path,
    languages: &[String],
    runs: usize,
) -> Result<ExitCode, Box<dyn Error>> {
    let (game, work) = prepare_work(game, work, languages)?;
    let mut results = serde_json::Map::new();
    let mut summary = serde_json::Map::new();
    for language in languages {
        let mut cold = Vec::new();
        let mut warm = Vec::new();
        for run in 0..runs {
            let folder = work.join(format!("build-native-{language}-{run}"));
            fresh_dir(&folder, "a cold build")?;
            let kinds = if run + 1 == runs {
                &["cold", "warm"][..]
            } else {
                &["cold"]
            };
            for kind in kinds {
                let timing = measure_build(&game, &folder, language)?;
                let cached = *kind == "warm";
                if timing["cached"] != cached {
                    return Err(format!(
                        "The {language} {kind} catalog had unexpected cache state"
                    )
                    .into());
                }
                println!(
                    "{language} {kind} {run}: wall {:.1} s, build {} s, atlases {} s, patched {}",
                    timing["wall"].as_f64().unwrap_or_default(),
                    timing["total"],
                    timing["atlases"],
                    timing["patched"],
                );
                if cached {
                    warm.push(timing);
                } else {
                    cold.push(timing);
                }
            }
        }
        let total = median(&cold, "total")?;
        let atlases = median(&cold, "atlases")?;
        let wall = median(&cold, "wall")?;
        let warm_total = &warm[0]["total"];
        summary.insert(language.clone(), json!({
            "cold_median_total": total, "cold_median_atlases": atlases, "warm_total": warm_total,
        }));
        results.insert(language.clone(), json!({
            "cold_median_total": total, "cold_median_atlases": atlases, "cold_median_wall": wall,
            "warm_total": warm_total, "cold": cold, "warm": warm,
        }));
    }
    let report = json!({
        "encoder": "native", "game": game, "game_version": game_version(&game),
        "environment": environment(),
        "results": results,
    });
    pyos::write_text(
        &work.join("timings-native.json"),
        &pyos::dumps(&report, pyos::Layout::Indent1),
    )?;
    println!(
        "{}",
        pyos::dumps(&Value::Object(summary), pyos::Layout::Indent1)
    );
    Ok(ExitCode::SUCCESS)
}

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1).peekable();
    let command = args.next();
    let command = command.as_deref().and_then(|arg| arg.to_str());
    match command {
        Some("replay" | "check-native" | "synthetic" | "time-build" | "capture") => {}
        Some("__time-build-worker") => {
            let (Some(game), Some(work), Some(language), None) =
                (args.next(), args.next(), args.next(), args.next())
            else {
                return usage();
            };
            let Some(language) = language.to_str() else {
                return usage();
            };
            return report_result(build_worker(Path::new(&game), Path::new(&work), language));
        }
        Some("-h" | "--help") => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        _ => return usage(),
    }
    let is_replay = command == Some("replay");
    let is_build = command == Some("time-build");
    let needs_game = matches!(command, Some("time-build" | "capture"));
    let mut work = None;
    let mut compare_final = false;
    let mut timing = false;
    let mut game = None;
    let mut languages = vec!["en".to_owned(), "id".to_owned()];
    let mut runs = 3;
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--work") => match args.next() {
                Some(path) if !path.as_encoded_bytes().starts_with(b"--") => {
                    work = Some(PathBuf::from(path))
                }
                _ => return usage(),
            },
            Some("--backend")
                if is_replay && args.next().is_some_and(|backend| backend == "native") => {}
            Some("--final") if is_replay => compare_final = true,
            Some("--timing") if is_replay => timing = true,
            Some("--game") if needs_game => match args.next() {
                Some(path) if !path.as_encoded_bytes().starts_with(b"--") => {
                    game = Some(PathBuf::from(path))
                }
                _ => return usage(),
            },
            Some("--encoder")
                if is_build && args.next().is_some_and(|encoder| encoder == "native") => {}
            Some("--languages") if needs_game => {
                languages.clear();
                while args
                    .peek()
                    .is_some_and(|value| !value.as_encoded_bytes().starts_with(b"-"))
                {
                    let Ok(language) = args.next().unwrap().into_string() else {
                        return usage();
                    };
                    languages.push(language);
                }
                if languages.is_empty() {
                    return usage();
                }
            }
            Some("--runs") if is_build => {
                let Some(count) = args
                    .next()
                    .and_then(|count| count.to_str()?.parse().ok())
                    .filter(|&count| count > 0)
                else {
                    return usage();
                };
                runs = count;
            }
            Some("-h" | "--help") => {
                println!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            _ => return usage(),
        }
    }
    let Some(work) = work else {
        return usage();
    };
    let result = if command == Some("check-native") {
        check_native(&work)
    } else if is_replay {
        replay(&work, compare_final, timing)
    } else if needs_game {
        let Some(game) = game else { return usage() };
        if is_build {
            time_build(&game, &work, &languages, runs)
        } else {
            capture(&game, &work, &languages)
        }
    } else {
        synthetic(&work)
    };
    report_result(result)
}

fn report_result(result: Result<ExitCode, Box<dyn Error>>) -> ExitCode {
    match result {
        Ok(status) => status,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn usage() -> ExitCode {
    eprintln!("{USAGE}");
    ExitCode::from(2)
}
