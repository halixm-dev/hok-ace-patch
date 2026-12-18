//! Refuse ambiguous user/package listings before the fixed game's irreversible removal.
//!
//! Port of `FirstSetupPackagePolicy.kt`.

use std::collections::{BTreeMap, HashSet};
use std::sync::OnceLock;

use regex::Regex;

use crate::android_stores::GAME_PACKAGE;

/// Fixed test fixture package allowed alongside `GAME_PACKAGE`.
pub const FIXTURE_PACKAGE: &str = "io.github.hokace.fixture";

/// Fixed refusal text when the game is not installed for the main user.
pub const GAME_MISSING: &str = "The game is not installed for the phone's main user";

/// Lines `profile_states` reads; the service filters `dumpsys package` to these so the dump stays bounded.
pub const DUMPSYS_FILTER: &str = "^[[:space:]]*(Package \\[|User [0-9]+: .*installed=)";

/// Fixed refusal texts. The UI matches on them, so keep them free of "Shizuku" and "permission".
pub const OTHER_PROFILE: &str = "The game is installed in another Android profile";
pub const UNCHECKED_PROFILE: &str = "Cannot check another Android profile for the game";

/// Why the main user cannot see an installed game; read back from `user_states` inside an error message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MissingGameReason {
    Hidden,
    OtherProfileOnly,
    Absent,
}

fn require_allowed_target(target: &str) -> Result<(), String> {
    if target == GAME_PACKAGE || target == FIXTURE_PACKAGE {
        Ok(())
    } else {
        Err(format!("Unsupported package target: {target}"))
    }
}

fn user_info_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^UserInfo\{([0-9]+):.*\}(?: running)?$").expect("regex"))
}

fn package_line_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^package:[a-zA-Z0-9_]+(?:\.[a-zA-Z0-9_]+)+$").expect("regex")
    })
}

fn user_line_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^\s*User ([0-9]+): (.*)$").expect("regex"))
}

fn state_field_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"\b(installed|hidden|suspended|enabled)=([^ ;)]+)").expect("regex")
    })
}

fn summary_user_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"user ([0-9]+): ([^;)]*)").expect("regex"))
}

fn package_header_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^Package \[([^\]]+)\] \([0-9a-f]+\):$").expect("regex"))
}

fn profile_user_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^User ([0-9]+): .*\binstalled=(true|false)\b.*$").expect("regex")
    })
}

/// Parse `pm list users` output into distinct Android user IDs (must include user 0).
pub fn users(output: &str) -> Result<Vec<i32>, String> {
    let lines: Vec<&str> = output
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    if lines.first().copied() != Some("Users:") {
        return Err("Cannot verify Android user profiles".to_owned());
    }
    let mut ids = Vec::new();
    let mut seen = HashSet::new();
    for &line in &lines[1..] {
        let caps = user_info_re()
            .captures(line)
            .ok_or_else(|| "Unsupported Android user listing".to_owned())?;
        let id: i32 = caps[1]
            .parse()
            .map_err(|_| "Unsupported Android user listing".to_owned())?;
        if !seen.insert(id) {
            return Err("Duplicate Android user id".to_owned());
        }
        ids.push(id);
    }
    if ids.is_empty() || !seen.contains(&0) {
        return Err("Cannot verify Android user profiles".to_owned());
    }
    Ok(ids)
}

pub fn contains_game(output: &str) -> Result<bool, String> {
    contains_package(output, GAME_PACKAGE)
}

pub fn contains_package(output: &str, target: &str) -> Result<bool, String> {
    require_allowed_target(target)?;
    let lines: Vec<&str> = output
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    if let Some(&unexpected) = lines.iter().find(|&&l| !package_line_re().is_match(l)) {
        let preview: String = unexpected.chars().take(160).collect();
        return Err(format!(
            "Cannot verify installed game packages (listed: {preview})"
        ));
    }
    let needle = format!("package:{target}");
    Ok(lines.iter().any(|&l| l == needle))
}

/// True when the main user lists no installed or retained record of `target`.
pub fn game_absent<F>(target: &str, mut command: F) -> Result<bool, String>
where
    F: FnMut(&[&str]) -> Result<String, String>,
{
    let out = command(&["/system/bin/pm", "list", "packages", "-u", "--user", "0", target])?;
    Ok(!contains_package(&out, target)?)
}

/// True when `pm list packages --user <user>` failed only because shell may not enter that profile.
pub fn profile_denied(error: &str, user: i32) -> bool {
    let needle = format!("does not have permission to access user {user}");
    if error.contains("SecurityException") {
        // Match `does not have permission to access user <user>(?![0-9])`.
        for (idx, _) in error.match_indices(&needle) {
            let after = &error[idx + needle.len()..];
            if !after.as_bytes().first().is_some_and(u8::is_ascii_digit) {
                return true;
            }
        }
    }
    let trimmed = error.trim();
    if let Some(rest) = trimmed.strip_prefix("Device command failed (")
        && let Some(close) = rest.find("):")
    {
        let code = &rest[..close];
        if !code.is_empty() && code.bytes().all(|b| b.is_ascii_digit()) {
            let tail = rest[close + 2..].trim_start();
            let expected = format!("Error: Shell does not have permission to access user {user}");
            if tail == expected {
                return true;
            }
        }
    }
    false
}

/// Refuse first setup while the game is installed, or cannot be ruled out, in any profile but user 0.
pub fn require_no_other_users<C, D>(
    target: &str,
    mut command: C,
    mut dump: D,
) -> Result<(), String>
where
    C: FnMut(&[&str]) -> Result<String, String>,
    D: FnMut() -> Result<String, String>,
{
    require_allowed_target(target)?;
    let user_ids = users(&command(&["/system/bin/pm", "list", "users"])?)?;
    let mut dumped_cache: Option<Option<BTreeMap<i32, bool>>> = None;

    for user in user_ids.into_iter().filter(|&id| id != 0) {
        let user_str = user.to_string();
        let listing = match command(&[
            "/system/bin/pm",
            "list",
            "packages",
            "--user",
            &user_str,
            target,
        ]) {
            Ok(out) => Some(out),
            Err(err) => {
                if !profile_denied(&err, user) {
                    return Err(err);
                }
                None
            }
        };

        let installed = if let Some(out) = listing {
            contains_package(&out, target)?
        } else {
            if dumped_cache.is_none() {
                let states = profile_states(&dump()?, target)?;
                if states.is_none() && !game_absent(target, &mut command)? {
                    return Err(format!("{UNCHECKED_PROFILE}; first setup refused"));
                }
                dumped_cache = Some(states);
            }
            match dumped_cache.as_ref().and_then(|s| s.as_ref()) {
                Some(map) => match map.get(&user) {
                    Some(&v) => v,
                    None => {
                        return Err(format!(
                            "{UNCHECKED_PROFILE} (user {user}); first setup refused"
                        ));
                    }
                },
                None => false,
            }
        };

        if installed {
            return Err(format!("{OTHER_PROFILE} (user {user}); first setup refused"));
        }
    }
    Ok(())
}

/// `user N: installed=.. hidden=.. suspended=.. enabled=..` per `User N:` line of a filtered dump.
pub fn user_states(output: &str) -> String {
    let mut entries = Vec::new();
    for line in output.lines() {
        let Some(caps) = user_line_re().captures(line) else {
            continue;
        };
        let fields: Vec<&str> = state_field_re()
            .find_iter(&caps[2])
            .map(|m| m.as_str())
            .collect();
        entries.push(format!("user {}: {}", &caps[1], fields.join(" ")));
    }
    if entries.is_empty() {
        "no package record".to_owned()
    } else {
        entries.join("; ")
    }
}

/// Classify a `user_states` summary embedded in an error message.
pub fn missing_reason(summary: &str) -> MissingGameReason {
    let mut map: BTreeMap<i32, BTreeMap<String, String>> = BTreeMap::new();
    for caps in summary_user_re().captures_iter(summary) {
        let Ok(id) = caps[1].parse::<i32>() else {
            continue;
        };
        let mut fields = BTreeMap::new();
        for f in state_field_re().captures_iter(&caps[2]) {
            fields.insert(f[1].to_owned(), f[2].to_owned());
        }
        map.insert(id, fields);
    }
    if let Some(main) = map.get(&0)
        && main.get("installed").map(String::as_str) == Some("true")
        && (main.get("hidden").map(String::as_str) == Some("true")
            || main.get("enabled").map(String::as_str) == Some("4"))
    {
        return MissingGameReason::Hidden;
    }
    if map
        .iter()
        .any(|(&id, fields)| id != 0 && fields.get("installed").map(String::as_str) == Some("true"))
    {
        return MissingGameReason::OtherProfileOnly;
    }
    MissingGameReason::Absent
}

/// Per-profile install state from `dumpsys package <target>` filtered by `DUMPSYS_FILTER`,
/// or `None` when the dump has no record of the package.
pub fn profile_states(output: &str, target: &str) -> Result<Option<BTreeMap<i32, bool>>, String> {
    require_allowed_target(target)?;
    let mut states = BTreeMap::new();
    let mut recorded = false;
    for line in output.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if let Some(header) = package_header_re().captures(line) {
            if &header[1] != target {
                return Err("Unexpected package in profile listing".to_owned());
            }
            recorded = true;
            continue;
        }
        let user = profile_user_re()
            .captures(line)
            .ok_or_else(|| "Unsupported package profile listing".to_owned())?;
        if !recorded {
            return Err("Profile state outside the package record".to_owned());
        }
        let id: i32 = user[1]
            .parse()
            .map_err(|_| "Unsupported package profile listing".to_owned())?;
        let installed = &user[2] == "true";
        if let Some(prev) = states.insert(id, installed)
            && prev != installed
        {
            return Err("Conflicting profile install states".to_owned());
        }
    }
    Ok(if recorded { Some(states) } else { None })
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use crate::android_host::worker_status::DIFFERENT_APP;

    use super::*;

    const VIVO_DENIAL: &str =
        "Device command failed (1): Error: Shell does not have permission to access user 10";

    fn user_line(id: i32, installed: &str, hidden: &str, enabled: i32) -> String {
        format!(
            "    User {id}: ceDataInode=1 installed={installed} hidden={hidden} suspended=false distractionFlags=0 stopped=false notLaunched=false enabled={enabled} instant=false virtual=false quarantined=false\n"
        )
    }

    fn dump_clone(clone: &str) -> String {
        format!(
            "  Package [{GAME_PACKAGE}] (7b2c1e4):\n{}{}",
            user_line(0, "true", "false", 0),
            user_line(999, clone, "false", 0)
        )
    }

    fn dump_with(user: i32, installed: &str) -> String {
        format!(
            "  Package [{GAME_PACKAGE}] (7b2c1e4):\n{}{}",
            user_line(0, "true", "false", 0),
            user_line(user, installed, "false", 0)
        )
    }

    struct FakeDevice {
        answers: HashMap<String, String>,
        calls: Vec<String>,
        dump: Option<String>,
    }

    impl FakeDevice {
        fn new() -> Self {
            Self {
                answers: HashMap::new(),
                calls: Vec::new(),
                dump: None,
            }
        }

        fn users(mut self, ids: &[&str]) -> Self {
            let mut out = String::from("Users:\n");
            for id in ids {
                out.push_str(&format!("\tUserInfo{{{id}:Owner:c13}} running\n"));
            }
            self.answers.insert("/system/bin/pm list users".to_owned(), out);
            self
        }

        fn listing(mut self, user: i32, value: &str) -> Self {
            self.answers.insert(
                format!("/system/bin/pm list packages --user {user} {GAME_PACKAGE}"),
                value.to_owned(),
            );
            self
        }

        fn command(&mut self, args: &[&str]) -> Result<String, String> {
            let key = args.join(" ");
            self.calls.push(key.clone());
            let value = self
                .answers
                .get(&key)
                .unwrap_or_else(|| panic!("Unexpected command: {key}"));
            if let Some(err) = value.strip_prefix('!') {
                Err(err.to_owned())
            } else {
                Ok(value.clone())
            }
        }

        fn absent(&mut self) -> Result<bool, String> {
            game_absent(GAME_PACKAGE, |args| self.command(args))
        }

        fn run(&mut self) -> Result<(), String> {
            let dump_val = self.dump.clone();
            let mut dump_called = false;
            let res = require_no_other_users(
                GAME_PACKAGE,
                |args| self.command(args),
                || {
                    dump_called = true;
                    dump_val
                        .clone()
                        .ok_or_else(|| "Device command failed (1): dumpsys failed".to_owned())
                },
            );
            if dump_called {
                self.calls.push("dumpsys".to_owned());
            }
            res
        }
    }

    fn vivo() -> FakeDevice {
        FakeDevice::new()
            .users(&["0", "10"])
            .listing(10, &format!("!{VIVO_DENIAL}"))
    }

    #[test]
    fn denied_profile_is_recognized_only_for_its_own_user() {
        let error = "Device command failed (255): \nException occurred while executing 'list':\njava.lang.SecurityException: Shell does not have permission to access user 999\n";
        assert!(profile_denied(error, 999));
        assert!(!profile_denied(error, 99));
        assert!(!profile_denied(
            "Device command failed (1): Error: unknown user 999",
            999
        ));
    }

    #[test]
    fn plain_error_denial_is_recognized_only_for_its_own_user() {
        assert!(profile_denied(VIVO_DENIAL, 10));
        assert!(profile_denied(
            "Device command failed (1): \nError: Shell does not have permission to access user 10\n",
            10
        ));
        assert!(!profile_denied(VIVO_DENIAL, 1));
        assert!(!profile_denied(VIVO_DENIAL, 100));
        assert!(!profile_denied(&VIVO_DENIAL.replace("user 10", "user 100"), 10));
        assert!(!profile_denied(&VIVO_DENIAL.replace("user 10", "user 101"), 10));
        for unrelated in [
            "Device command failed (1): Error: Shell does not have permission to access user 10 profile data",
            "Device command failed (1): Error: unknown user 10",
            "Device command failed (1): Error: permission denied",
            "Device command failed (255): Failure [INSTALL_FAILED_USER_RESTRICTED: Shell does not have permission to access user 10]",
            "Device command failed (1): Error: something broke\nError: Shell does not have permission to access user 10",
            "Error: Shell does not have permission to access user 10",
        ] {
            assert!(!profile_denied(unrelated, 10), "{unrelated}");
        }
    }

    #[test]
    fn guard_permits_a_denied_profile_the_dump_measures_absent() {
        let mut device = vivo();
        device.dump = Some(dump_with(10, "false"));
        device.run().expect("permitted");
        assert!(
            device
                .calls
                .iter()
                .all(|c| !c.contains("uninstall") && !c.contains("install-"))
        );
    }

    #[test]
    fn guard_keeps_the_security_exception_fallback() {
        let mut device = FakeDevice::new().users(&["0", "999"]).listing(
            999,
            "!Device command failed (255): \nException occurred while executing 'list':\njava.lang.SecurityException: Shell does not have permission to access user 999\n",
        );
        device.dump = Some(dump_with(999, "false"));
        device.run().expect("permitted");
        device.dump = Some(dump_with(999, "true"));
        let err = device.run().unwrap_err();
        assert!(err.starts_with(&format!("{OTHER_PROFILE} (user 999)")));
    }

    #[test]
    fn guard_refuses_a_denied_profile_with_the_game() {
        let mut device = vivo();
        device.dump = Some(dump_with(10, "true"));
        let err = device.run().unwrap_err();
        assert!(err.starts_with(&format!("{OTHER_PROFILE} (user 10)")));
    }

    #[test]
    fn guard_refuses_when_the_dump_cannot_rule_the_profile_out() {
        let header = format!("  Package [{GAME_PACKAGE}] (7b2c1e4):\n");
        let unreadable = [
            format!("{header}{}", user_line(0, "true", "false", 0)),
            format!(
                "{header}{}{}",
                user_line(10, "false", "false", 0),
                user_line(10, "true", "false", 0)
            ),
            format!("{header}    User 10: ceDataInode=0 installed="),
            format!(
                "{header}{}Error: dump failed\n",
                user_line(10, "false", "false", 0)
            ),
        ];
        for dump in unreadable {
            let mut device = vivo();
            device.dump = Some(dump);
            assert!(device.run().is_err());
        }
        let mut failed = vivo();
        failed.dump = None;
        assert!(failed.run().unwrap_err().contains("dumpsys failed"));
    }

    #[test]
    fn guard_accepts_no_record_only_when_the_retained_listing_agrees() {
        let retained = format!("/system/bin/pm list packages -u --user 0 {GAME_PACKAGE}");
        let mut absent = vivo();
        absent.dump = Some(String::new());
        absent.answers.insert(retained.clone(), String::new());
        absent.run().expect("absent ok");
        assert!(absent.calls.contains(&retained));

        let mut kept = vivo();
        kept.dump = Some(String::new());
        kept.answers
            .insert(retained, format!("package:{GAME_PACKAGE}\n"));
        assert!(kept.run().unwrap_err().starts_with(UNCHECKED_PROFILE));
    }

    #[test]
    fn absence_check_passes_on_vivo_and_detects_retained_record() {
        let retained = format!("/system/bin/pm list packages -u --user 0 {GAME_PACKAGE}");
        let mut device = vivo();
        device.answers.insert(retained.clone(), String::new());
        assert!(device.absent().expect("absent"));

        device
            .answers
            .insert(retained.clone(), format!("package:{GAME_PACKAGE}\n"));
        assert!(!device.absent().expect("retained"));

        device
            .answers
            .insert(retained, "Error: something else\n".to_owned());
        assert!(device.absent().is_err());
    }

    #[test]
    fn guard_propagates_other_failures_without_the_fallback() {
        for failure in [
            VIVO_DENIAL.replace("user 10", "user 100"),
            "Device command failed (1): Error: unknown user 10".to_owned(),
            "Device command failed (1): Error: permission denied".to_owned(),
        ] {
            let mut device = FakeDevice::new()
                .users(&["0", "10"])
                .listing(10, &format!("!{failure}"));
            device.dump = Some(dump_with(10, "false"));
            assert_eq!(device.run().unwrap_err(), failure);
            assert!(!device.calls.contains(&"dumpsys".to_owned()));
        }
    }

    #[test]
    fn guard_reads_accessible_profiles_directly() {
        let mut clean = FakeDevice::new().users(&["0", "10"]).listing(10, "");
        clean.run().expect("clean");
        assert!(!clean.calls.contains(&"dumpsys".to_owned()));

        let mut installed = FakeDevice::new()
            .users(&["0", "10"])
            .listing(10, &format!("package:{GAME_PACKAGE}\n"));
        assert!(
            installed
                .run()
                .unwrap_err()
                .starts_with(&format!("{OTHER_PROFILE} (user 10)"))
        );

        let mut single = FakeDevice::new().users(&["0"]);
        single.run().expect("single");
        assert_eq!(single.calls, vec!["/system/bin/pm list users"]);
    }

    #[test]
    fn dump_reports_each_profile_state_and_refuses_malformed() {
        let absent = profile_states(&dump_clone("false"), GAME_PACKAGE)
            .expect("ok")
            .expect("some");
        assert_eq!(absent.get(&0), Some(&true));
        assert_eq!(absent.get(&999), Some(&false));
        assert_eq!(absent.get(&10), None);
        assert_eq!(
            profile_states(&dump_clone("true"), GAME_PACKAGE)
                .expect("ok")
                .expect("some")
                .get(&999),
            Some(&true)
        );
        assert_eq!(profile_states("", GAME_PACKAGE).expect("ok"), None);
        assert_eq!(profile_states("\n\n", GAME_PACKAGE).expect("ok"), None);
        assert!(
            profile_states(&format!("  Package [{GAME_PACKAGE}] (abc):\n"), GAME_PACKAGE)
                .expect("ok")
                .expect("some")
                .is_empty()
        );

        for invalid in [
            "  Package [com.other.app] (abc):\n    User 999: ceDataInode=0 installed=false\n",
            "    User 999: ceDataInode=0 installed=false\n",
            &format!("  Package [{GAME_PACKAGE}] (abc):\n    User 999: installed=maybe\n"),
            &format!("  Package [{GAME_PACKAGE}] (abc):\nError: dump failed\n"),
            &format!("  Package [{GAME_PACKAGE}] (abc):\n    User 999: installed=false\n    User 999: installed=true\n"),
        ] {
            assert!(profile_states(invalid, GAME_PACKAGE).is_err(), "{invalid}");
        }
        assert!(profile_states(&dump_clone("false"), "com.anything.else").is_err());
    }

    #[test]
    fn user_states_and_missing_reason_match_kotlin() {
        let header = format!("  Package [{GAME_PACKAGE}] (abc):\n");
        let dump = format!(
            "{header}{}{}",
            user_line(0, "true", "true", 0),
            user_line(999, "false", "false", 0)
        );
        assert_eq!(
            user_states(&dump),
            "user 0: installed=true hidden=true suspended=false enabled=0; user 999: installed=false hidden=false suspended=false enabled=0"
        );
        assert_eq!(user_states(""), "no package record");

        let reason = |d: &str| {
            missing_reason(&format!("{GAME_MISSING} ({GAME_PACKAGE}; {})", user_states(d)))
        };
        assert_eq!(reason(&dump), MissingGameReason::Hidden);
        assert_eq!(
            reason(&format!(
                "{header}{}{}",
                user_line(0, "true", "false", 4),
                user_line(999, "false", "false", 0)
            )),
            MissingGameReason::Hidden
        );
        assert_eq!(
            reason(&format!(
                "{header}{}{}",
                user_line(0, "false", "false", 0),
                user_line(999, "true", "false", 0)
            )),
            MissingGameReason::OtherProfileOnly
        );
        assert_eq!(
            reason(&format!(
                "{header}{}{}",
                user_line(0, "false", "false", 0),
                user_line(999, "false", "false", 0)
            )),
            MissingGameReason::Absent
        );
        assert_eq!(reason(""), MissingGameReason::Absent);
        assert_eq!(
            missing_reason(&format!("{GAME_MISSING} ({GAME_PACKAGE}; states unreadable)")),
            MissingGameReason::Absent
        );
    }

    #[test]
    fn refusals_avoid_shizuku_advice_keywords() {
        for value in [OTHER_PROFILE, UNCHECKED_PROFILE, DIFFERENT_APP, GAME_MISSING] {
            let lower = value.to_ascii_lowercase();
            assert!(!lower.contains("shizuku"));
            assert!(!lower.contains("permission"));
        }
    }
}
