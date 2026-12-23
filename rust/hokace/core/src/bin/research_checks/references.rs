//! Check paths and retired names in the same Git-visible files as check_references.py.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use fancy_regex::Regex as Lookaround;
use hokace_core::{catalog::py_repr, pystr::is_space};
use regex::Regex;

use super::{CheckResult, lines, universal_newlines};

const REFERENCE_SCRIPT: &str = "rust/hokace/core/src/bin/research_checks/references.rs";
const RETIRED_EVERYWHERE: &[&str] = &[
    "MEMORY.md",
    "docs/artifact-retention.md",
    "docs/compose",
    "docs/indonesian-translation-review.md",
    "tasks/",
    "terminology-glossary.md",
    "docs/agents/memory/README.md",
    "docs/agents/memory/verification.md",
    "docs/agents/memory/events/",
];
const RETIRED_LEGACY_TREES: &[&str] = &[
    "app/",
    "android/",
    "crates/",
    "resources/runtime/",
    "rust/harness/",
    "rust/PORT_MAP.md",
    "setup.bat",
    "run.bat",
    "build.bat",
];
const KNOWN_ABSENT: &[&str] = &[
    "docs/agent-guide-untranslated-strings.md",
    "tools/apply_device_patch.sh",
    "docs/FTL.TXT",
    "tools/research/career_atlas/preview_sheet.png",
    "tools/research/career_atlas/preview_in_context.png",
];
const EXTRA_FILES: &[&str] = &[];

struct Reference<'a> {
    line: usize,
    written: &'a str,
    target: String,
}

fn git(root: &Path, args: &[&str], input: Option<String>) -> CheckResult<String> {
    let mut child = Command::new("git")
        .args(args)
        .current_dir(root)
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let stdin = child.stdin.take();
    let output = std::thread::scope(|scope| {
        // Git can emit matches before it has read the full list.
        let writer = scope.spawn(move || match (stdin, input) {
            (Some(mut stdin), Some(input)) => stdin.write_all(input.as_bytes()),
            _ => Ok(()),
        });
        let output = child.wait_with_output()?;
        if output.status.success() {
            writer.join().map_err(|_| "Git input writer panicked")??;
        }
        Ok::<_, Box<dyn std::error::Error>>(output)
    })?;
    if !matches!(output.status.code(), Some(0 | 1)) {
        return Err(format!(
            "git {} failed: {}",
            args[0],
            String::from_utf8_lossy(&output.stderr).trim()
        )
        .into());
    }
    Ok(String::from_utf8(output.stdout)?)
}

fn ancestors(path: &str) -> impl Iterator<Item = &str> {
    path.match_indices('/')
        .map(move |(index, _)| &path[..index])
}

fn ignored(root: &Path, targets: &HashSet<&str>) -> CheckResult<HashSet<String>> {
    if targets.is_empty() {
        return Ok(HashSet::new());
    }
    let mut asked: HashMap<String, Vec<&str>> = HashMap::new();
    for &path in targets {
        asked.entry(path.to_owned()).or_default().push(path);
        for prefix in ancestors(path).chain(std::iter::once(path)) {
            asked.entry(format!("{prefix}/")).or_default().push(path);
        }
    }
    let mut names: Vec<_> = asked.keys().map(String::as_str).collect();
    names.sort_unstable();
    let out = git(
        root,
        &["check-ignore", "-z", "--no-index", "--stdin"],
        Some(names.join("\0") + "\0"),
    )?;
    Ok(out
        .split('\0')
        .filter_map(|name| asked.get(name))
        .flatten()
        .map(|&path| path.to_owned())
        .collect())
}

fn scanned(path: &str) -> bool {
    !path.starts_with(".scratch/")
        && !path.starts_with(".gemlatch/")
        && !path.starts_with(".mcp-trash/")
        && !path.starts_with(".agents/")
        && (path.ends_with(".md")
            || EXTRA_FILES.contains(&path)
            || (path.starts_with("tools/research/")
                && (path.ends_with(".py") || path.ends_with(".sh"))))
}

fn is_historical(path: &str) -> bool {
    matches!(
        path,
        "rust/DECISIONS.md" | "rust/HANDOFF.md" | "rust/GLOSSARY.md" | "rust/MAP.md"
    ) || [
        "docs/evidence/",
        "docs/coverage/",
        "docs/adr/",
        "docs/features/",
        "docs/agents/memory/01-capture/events/",
        "rust/research/",
    ]
    .iter()
    .any(|prefix| path.starts_with(prefix))
}

fn is_retired_legacy_target(target: &str) -> bool {
    matches!(
        target,
        "rust/PORT_MAP.md"
            | ".github/workflows/android.yml"
            | ".github/workflows/windows.yml"
            | "setup.bat"
            | "run.bat"
            | "build.bat"
            | "tools/ci/build_android.ps1"
            | "tools/ci/install_debug.ps1"
    ) || [
        "app/",
        "android/",
        "crates/",
        "resources/runtime/",
        "rust/harness/",
        "rust/app-cases/",
        "rust/stale-blocks-rs/",
        "rust/outside-ranges-rs/",
        "rust/mean-abs-diff-rs/",
        "tools/block_scan/",
        "tools/tests/",
    ]
    .iter()
    .any(|prefix| target == prefix.trim_end_matches('/') || target.starts_with(prefix))
        || (target.starts_with("tools/")
            && target.ends_with(".py")
            && !matches!(
                target,
                "tools/ci/check_line_endings.py"
                    | "tools/research/check_s2_lua.py"
                    | "tools/research/career_atlas/validate_assets.py"
            ))
}

fn suffix(path: &str) -> Option<String> {
    let name = path.rsplit('/').next()?;
    let (stem, ext) = name.rsplit_once('.')?;
    (!ext.is_empty() && stem.chars().any(|c| c != '.')).then(|| ext.to_lowercase())
}

fn resolves(target: &str, known: &HashSet<&str>, suffixes: &HashSet<String>) -> bool {
    known.contains(target)
        || KNOWN_ABSENT.contains(&target)
        || target.rsplit_once('.').is_some_and(|(module, attribute)| {
            !attribute.contains('/')
                && !suffixes.contains(&attribute.to_lowercase())
                && known.contains(format!("{module}.py").as_str())
        })
}

fn decode_percent(raw: &str) -> String {
    let mut bytes = Vec::with_capacity(raw.len());
    let mut rest = raw.as_bytes();
    while let Some((&byte, tail)) = rest.split_first() {
        if byte == b'%'
            && let Some(pair) = tail.get(..2)
            && pair.iter().all(u8::is_ascii_hexdigit)
            && let Ok(hex) = std::str::from_utf8(pair)
            && let Ok(decoded) = u8::from_str_radix(hex, 16)
        {
            bytes.push(decoded);
            rest = &tail[2..];
            continue;
        }
        bytes.push(byte);
        rest = tail;
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

fn normpath(path: &str) -> String {
    let mut parts = Vec::new();
    for part in path.split('/').filter(|part| !matches!(*part, "" | ".")) {
        if part == ".." && parts.last().is_some_and(|last| *last != "..") {
            parts.pop();
        } else {
            parts.push(part);
        }
    }
    if parts.is_empty() {
        ".".into()
    } else {
        parts.join("/")
    }
}

struct Patterns {
    backtick: Regex,
    link: Regex,
    fence: Regex,
    line_suffix: Regex,
    repeated_slash: Regex,
}

impl Patterns {
    fn new() -> Result<Self, regex::Error> {
        Ok(Self {
            backtick: Regex::new(r"``(.+?)``|`([^`\n]+)`")?,
            link: Regex::new(r#"\[[^\]\n]*\]\(([^)\s]+)(?:\s+"[^"]*")?\)"#)?,
            fence: Regex::new(r"^\s*(```|~~~)")?,
            line_suffix: Regex::new(r":[\d,-]+$")?,
            repeated_slash: Regex::new(r"/+")?,
        })
    }

    fn clean(&self, token: &str) -> Option<String> {
        let token = token
            .trim_matches(['"', '\'', '(', ')', ',', ';'])
            .replace('\\', "/");
        if token.is_empty()
            || token.contains(['<', '>', '*', '{', '}', '$', '%', '?', '[', ']', '|'])
            || token.contains("...")
            || token.contains("://")
            || ["/", "./", "../"]
                .iter()
                .any(|prefix| token.starts_with(prefix))
        {
            return None;
        }
        let base = token.split('(').next()?;
        let base = self.line_suffix.replace(base, "");
        let path = self.repeated_slash.replace_all(&base, "/");
        let path = path.trim_end_matches('/').trim_end_matches(['.', ':']);
        (!path.is_empty()).then(|| path.to_owned())
    }

    fn references<'a>(
        &self,
        path: &str,
        text: &'a str,
        roots: &HashSet<&str>,
    ) -> Vec<Reference<'a>> {
        let markdown = path.ends_with(".md");
        let base = path.rsplit_once('/').map_or("", |(base, _)| base);
        let mut found = Vec::new();
        let mut fenced = false;
        for (index, line) in lines(text).enumerate() {
            let number = index + 1;
            if markdown && self.fence.is_match(line) {
                fenced = !fenced;
                continue;
            }
            if fenced {
                continue;
            }
            for capture in self.backtick.captures_iter(line) {
                if let Some(group) = capture.get(1).or_else(|| capture.get(2)) {
                    for written in group
                        .as_str()
                        .split(is_space)
                        .filter(|word| !word.is_empty())
                    {
                        if let Some(target) = self.clean(written)
                            && target
                                .split_once('/')
                                .is_some_and(|(first, _)| roots.contains(first))
                        {
                            found.push(Reference {
                                line: number,
                                written,
                                target,
                            });
                        }
                    }
                }
            }
            if !markdown {
                continue;
            }
            for capture in self.link.captures_iter(line) {
                let Some(raw) = capture.get(1).map(|group| group.as_str()) else {
                    continue;
                };
                if raw.contains("://") || raw.starts_with('#') || raw.starts_with("mailto:") {
                    continue;
                }
                let decoded = decode_percent(raw.split_once('#').map_or(raw, |(path, _)| path));
                let target = self.line_suffix.replace(&decoded, "");
                if target.is_empty() {
                    continue;
                }
                let target = if target.starts_with('/') {
                    normpath(target.trim_start_matches('/'))
                } else if base.is_empty() {
                    normpath(&target)
                } else {
                    normpath(&format!("{base}/{target}"))
                };
                if !target.starts_with("..") {
                    found.push(Reference {
                        line: number,
                        written: raw,
                        target,
                    });
                }
            }
        }
        found
    }
}

fn retired_pattern(name: &str) -> Result<Lookaround, fancy_regex::Error> {
    let before = if name.contains('/') {
        r"\p{L}\p{N}_./-"
    } else {
        r"\p{L}\p{N}_.-"
    };
    Lookaround::new(&format!(r"(?<![{before}]){}", regex::escape(name)))
}

pub fn run(root: &Path) -> CheckResult<u8> {
    let retired_everywhere: Vec<_> = RETIRED_EVERYWHERE
        .iter()
        .map(|name| Ok((*name, retired_pattern(name)?)))
        .collect::<Result<_, fancy_regex::Error>>()?;
    let retired_legacy: Vec<_> = RETIRED_LEGACY_TREES
        .iter()
        .map(|name| Ok((*name, retired_pattern(name)?)))
        .collect::<Result<_, fancy_regex::Error>>()?;
    for (name, line, want) in [
        ("tasks/", "see `tasks/T15/edit/`", true),
        ("tasks/", "(tasks/T15)", true),
        ("tasks/", "`subtasks/x`", false),
        ("tasks/", "`foo/tasks/x`", false),
        ("MEMORY.md", "read `MEMORY.md`", true),
    ] {
        if retired_pattern(name)?.is_match(line)? != want {
            let verb = if want { "misses" } else { "matches" };
            println!(
                "{REFERENCE_SCRIPT}: retired {} {verb} {}",
                py_repr(name),
                py_repr(line)
            );
            return Ok(1);
        }
    }

    let listed = git(
        root,
        &[
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
        ],
        None,
    )?;
    let files: BTreeSet<_> = listed
        .split('\0')
        .filter(|p| !p.is_empty() && root.join(p).is_file())
        .collect();
    if files.is_empty() {
        return Err("git lists no files: run from inside the repo".into());
    }
    let known: HashSet<_> = files
        .iter()
        .flat_map(|&path| ancestors(path).chain([path]))
        .collect();
    let roots: HashSet<_> = files.iter().filter_map(|p| p.split('/').next()).collect();
    let suffixes: HashSet<_> = files.iter().filter_map(|p| suffix(p)).collect();
    let patterns = Patterns::new()?;
    let mut failures = Vec::new();
    let mut pending = Vec::new();
    for path in files.into_iter().filter(|path| scanned(path)) {
        let historical = is_historical(path);
        let bytes = std::fs::read(root.join(path))?;
        let text = universal_newlines(&String::from_utf8_lossy(&bytes));
        for reference in patterns.references(path, &text, &roots) {
            if !resolves(&reference.target, &known, &suffixes)
                && !(historical && is_retired_legacy_target(&reference.target))
            {
                pending.push((
                    path,
                    reference.line,
                    reference.written.to_owned(),
                    reference.target,
                ));
            }
        }
        if path != REFERENCE_SCRIPT {
            for (index, line) in lines(&text).enumerate() {
                for (name, rx) in &retired_everywhere {
                    if rx.is_match(line)? {
                        failures.push((
                            path,
                            index + 1,
                            format!("names retired {}", py_repr(name)),
                        ));
                    }
                }
                if !historical {
                    for (name, rx) in &retired_legacy {
                        if rx.is_match(line)? {
                            failures.push((
                                path,
                                index + 1,
                                format!("names retired {}", py_repr(name)),
                            ));
                        }
                    }
                }
            }
        }
    }
    let ignored = ignored(
        root,
        &pending.iter().map(|entry| entry.3.as_str()).collect(),
    )?;
    for (path, line, written, target) in pending {
        if !ignored.contains(&target) {
            failures.push((path, line, format!("missing path {}", py_repr(&written))));
        }
    }
    failures.sort_unstable();
    for (path, line, reason) in &failures {
        println!("{path}:{line}: {reason}");
    }
    if failures.is_empty() {
        println!("all references resolve");
        Ok(0)
    } else {
        println!("{} broken reference(s)", failures.len());
        Ok(1)
    }
}
