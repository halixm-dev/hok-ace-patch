//! Windows system inputs for PC discovery and the process guard.

use super::{discover_game_roots, launcher_config_values_impl};
use crate::{pyos, pystr, scan::PyError};
use std::{
    env, io,
    path::{Path, PathBuf},
    sync::LazyLock,
};
use winsafe::{HKEY, HPROCESSLIST, RegistryValue, co};

/// Read executable names from the same Toolhelp snapshot used by the reference.
pub fn running_processes() -> io::Result<Vec<String>> {
    Ok(process_names()?.into_iter().map(|(_, name)| name).collect())
}

/// Every running process's ID and executable name.
pub fn process_names() -> io::Result<Vec<(u32, String)>> {
    let mut snapshot = HPROCESSLIST::CreateToolhelp32Snapshot(co::TH32CS::SNAPPROCESS, None)
        .map_err(|error| io::Error::from_raw_os_error(error.raw() as i32))?;
    Ok(snapshot
        .iter_processes()
        .map_while(Result::ok)
        .map(|entry| (entry.th32ProcessID, entry.szExeFile()))
        .collect())
}

const UNINSTALL: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";
const APP_PATHS: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths";
const PATH_VALUES: &[&str] = &[
    "InstallLocation",
    "DisplayIcon",
    "Path",
    "",
    "UninstallString",
];

/// Read only the install records the launcher is expected to write.
pub fn registry_candidates() -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    for hive in [HKEY::CURRENT_USER, HKEY::LOCAL_MACHINE] {
        for view in [co::KEY::WOW64_32KEY, co::KEY::WOW64_64KEY] {
            for location in [UNINSTALL, APP_PATHS] {
                let Ok(root) = hive.RegOpenKeyEx(
                    Some(location),
                    co::REG_OPTION::default(),
                    co::KEY::READ | view,
                ) else {
                    continue;
                };
                let Ok(entries) = root.RegEnumKeyEx() else {
                    continue;
                };
                for name in entries.filter_map(Result::ok) {
                    let Ok(key) =
                        root.RegOpenKeyEx(Some(&name), co::REG_OPTION::default(), co::KEY::READ)
                    else {
                        continue;
                    };
                    let Ok(values) = key.RegEnumValue() else {
                        continue;
                    };
                    let values = values
                        .filter_map(|value| {
                            let (name, kind) = value.ok()?;
                            if !matches!(kind, co::REG::SZ | co::REG::EXPAND_SZ)
                                || (name != "DisplayName" && !PATH_VALUES.contains(&name.as_str()))
                            {
                                return None;
                            }
                            let value = key
                                .RegQueryValueEx((!name.is_empty()).then_some(name.as_str()))
                                .ok()?;
                            match value {
                                RegistryValue::Sz(value) | RegistryValue::ExpandSz(value) => {
                                    Some((name, value))
                                }
                                _ => None,
                            }
                        })
                        .collect::<Vec<_>>();
                    let value = |field| {
                        values
                            .iter()
                            .find(|(name, _)| name == field)
                            .map_or("", |(_, value)| value.as_str())
                    };
                    let identity = pyos::casefold(&format!(
                        "{name} {} {}",
                        value("DisplayName"),
                        value("InstallLocation")
                    ));
                    if ["wxq", "万象棋", "honor of kings ace"]
                        .iter()
                        .any(|tag| identity.contains(tag))
                    {
                        candidates.extend(
                            PATH_VALUES
                                .iter()
                                .filter_map(|field| registry_path(value(*field))),
                        );
                    }
                }
            }
        }
    }
    candidates
}

fn registry_path(raw: &str) -> Option<PathBuf> {
    static EXE_SUFFIX: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"(?i)\.exe[,\s]").expect("valid executable argument pattern")
    });
    let raw = pystr::strip(raw);
    if raw.is_empty() {
        return None;
    }
    let path = if let Some(quoted) = raw.strip_prefix('"') {
        quoted.split('"').next().unwrap_or_default()
    } else if let Some(args) = EXE_SUFFIX.find(raw) {
        &raw[..args.start() + ".exe".len()]
    } else {
        raw
    };
    let expanded = expand_vars(path, |name| env::var(name).ok());
    let path = PathBuf::from(if expanded.is_empty() {
        ".".to_owned()
    } else {
        expanded
    });
    if path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
    {
        return Some(
            path.parent()
                .filter(|parent| !parent.as_os_str().is_empty())
                .unwrap_or(Path::new("."))
                .to_owned(),
        );
    }
    Some(path)
}

/// Find installations from the registry and the launcher's bounded configuration scan.
pub fn discover_installed_games() -> Result<Vec<PathBuf>, PyError> {
    let records = registry_candidates();
    let configs = ["LOCALAPPDATA", "APPDATA", "PROGRAMDATA"]
        .into_iter()
        .filter_map(env::var_os)
        .flat_map(|root| {
            ["WXQLauncher", "Tencent/WXQLauncher"].map(|folder| PathBuf::from(&root).join(folder))
        });
    let mut candidates = Vec::new();
    for folder in configs.chain(records.iter().cloned()) {
        for value in launcher_config_values_impl(&folder, false).unwrap_or_default() {
            let expanded = expand_vars(pystr::strip(&value).trim_matches('"'), |name| {
                env::var(name).ok()
            });
            let drive = expanded.as_bytes().get(..3).is_some_and(|prefix| {
                prefix[0].is_ascii_alphabetic()
                    && prefix[1] == b':'
                    && matches!(prefix[2], b'/' | b'\\')
            });
            if drive || expanded.starts_with(r"\\") {
                candidates.push(PathBuf::from(expanded));
            }
        }
    }
    candidates.extend(records.into_iter().map(expand_home));
    discover_game_roots(candidates)
}

fn expand_home(path: PathBuf) -> PathBuf {
    let raw = path.to_string_lossy();
    let trimmed = pystr::strip(&raw).trim_matches('"');
    let Some(rest) = trimmed.strip_prefix('~') else {
        return PathBuf::from(trimmed);
    };
    let end = rest.find(['/', '\\']).unwrap_or(rest.len());
    let (user, tail) = rest.split_at(end);
    let home = env::var_os("USERPROFILE").map(PathBuf::from).or_else(|| {
        let directory = env::var_os("HOMEPATH")?;
        let mut drive = env::var_os("HOMEDRIVE").unwrap_or_default();
        drive.push(directory);
        Some(PathBuf::from(drive))
    });
    let Some(mut home) = home else {
        return PathBuf::from(trimmed);
    };
    if !user.is_empty() && env::var("USERNAME").ok().as_deref() != Some(user) {
        if !home
            .file_name()
            .is_some_and(|name| env::var_os("USERNAME").as_deref() == Some(name))
        {
            return PathBuf::from(trimmed);
        }
        home.set_file_name(user);
    }
    home.join(tail.trim_start_matches(['/', '\\']))
}

/// The Windows launcher records use Python's ntpath variable expansion.
fn expand_vars(mut path: &str, lookup: impl Fn(&str) -> Option<String>) -> String {
    let mut output = String::with_capacity(path.len());
    while let Some(start) = path.find(['\'', '%', '$']) {
        output.push_str(&path[..start]);
        path = &path[start..];
        let end = match path.as_bytes() {
            [b'\'', ..] => {
                let end = path[1..].find('\'').map_or(path.len(), |end| end + 2);
                output.push_str(&path[..end]);
                path = &path[end..];
                continue;
            }
            [b'%', b'%', ..] | [b'$', b'$', ..] => {
                output.push_str(&path[..1]);
                path = &path[2..];
                continue;
            }
            [b'%', ..] => path[1..].find('%').map(|end| (1, end + 1, end + 2)),
            [b'$', b'{', ..] => path[2..].find('}').map(|end| (2, end + 2, end + 3)),
            _ => {
                let end = path
                    .bytes()
                    .skip(1)
                    .take_while(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
                    .count()
                    + 1;
                Some((1, end, end))
            }
        };
        let Some((start, name_end, end)) = end else {
            break;
        };
        if let Some(value) = lookup(&path[start..name_end]) {
            output.push_str(&value);
        } else {
            output.push_str(&path[..end]);
        }
        path = &path[end..];
    }
    output.push_str(path);
    output
}

fn nearest_existing(path: &Path) -> Option<&Path> {
    let mut probe = path;
    while !probe.exists() {
        let parent = probe.parent()?;
        if parent == probe {
            break;
        }
        probe = parent;
    }
    Some(probe)
}

fn volume_serial(path: &Path) -> Option<u64> {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    let probe = nearest_existing(path)?;
    let handle = std::fs::OpenOptions::new()
        .access_mode(0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(probe)
        .ok()?;
    winapi_util::file::information(&handle)
        .ok()
        .map(|info| info.volume_serial_number())
}

fn path_prefix(path: &Path) -> Option<String> {
    let resolved = std::fs::canonicalize(nearest_existing(path)?).ok()?;
    for component in resolved.components() {
        if let std::path::Component::Prefix(prefix) = component {
            return Some(prefix.as_os_str().to_string_lossy().to_ascii_lowercase());
        }
    }
    None
}

/// Whether `a` and `b` reside on the same Windows volume (mount-point aware).
pub fn same_volume(a: &Path, b: &Path) -> Option<bool> {
    if let (Some(sa), Some(sb)) = (volume_serial(a), volume_serial(b)) {
        return Some(sa == sb);
    }
    match (path_prefix(a), path_prefix(b)) {
        (Some(pa), Some(pb)) => Some(pa == pb),
        _ => None,
    }
}

/// Free bytes available to the caller on the drive holding `path` (or its nearest existing parent).
pub fn free_space_bytes(path: &Path) -> Option<u64> {
    let mut probe = path;
    while !probe.exists() {
        let parent = probe.parent()?;
        if parent == probe {
            break;
        }
        probe = parent;
    }
    let mut available: u64 = 0;
    winsafe::GetDiskFreeSpaceEx(
        Some(&probe.to_string_lossy()),
        Some(&mut available),
        None,
        None,
    )
    .ok()
    .map(|_| available)
}
