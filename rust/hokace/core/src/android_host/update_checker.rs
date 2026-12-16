//! Read-only, unauthenticated GitHub release lookup, independent of the patch worker.
//!
//! Port of `AppUpdateChecker.kt`.

use std::cmp::Ordering;
use std::sync::OnceLock;

use regex::Regex;
use serde_json::Value;

pub const API_URL: &str =
    "https://api.github.com/repos/halixm-dev/hok-ace-patch/releases/latest";
pub const RELEASE_ROOT: &str =
    "https://github.com/halixm-dev/hok-ace-patch/releases/download/";
pub const MAX_RESPONSE_BYTES: usize = 1_048_576;
pub const MAX_APK_BYTES: i64 = 1024 * 1024 * 1024;
pub const INVALID_RELEASE: &str =
    "The release information could not be read. Try again later.";
pub const MAX_CHANGELOG_CHARS: usize = 4_000;

/// Verified release APK metadata offered for download.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateApk {
    pub version: String,
    pub download_url: String,
    pub bytes: i64,
    pub sha256: Option<String>,
}

/// Outcome of an update check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateCheckResult {
    pub message: String,
    pub apk: Option<UpdateApk>,
    pub changelog: String,
}

impl UpdateCheckResult {
    pub fn message_only(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            apk: None,
            changelog: String::new(),
        }
    }
}

/// Transport-level errors surfaced by the platform HTTP adapter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateTransportError {
    Timeout,
    Io(String),
    Other(String),
}

/// HTTP response returned by a transport callback.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateHttpResponse {
    pub status: u16,
    pub body: Vec<u8>,
}

fn version_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^[0-9]+\.[0-9]+\.[0-9]+\.[0-9]+(?:\.[0-9]+)?$").expect("regex")
    })
}

fn digest_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^sha256:([0-9a-f]{64})$").expect("regex"))
}

fn html_comment_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?s)<!--.*?-->").expect("regex"))
}

fn heading_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^#{1,6}\s+").expect("regex"))
}

fn bullet_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^(\s*)[-*+]\s+").expect("regex"))
}

fn markdown_link_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"!?\[([^\]]*)\]\([^)]*\)").expect("regex"))
}

fn emphasis_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\*\*|__|`").expect("regex"))
}

fn blank_runs_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\n{3,}").expect("regex"))
}

fn strip_leading_zeros(digits: &str) -> &str {
    let trimmed = digits.trim_start_matches('0');
    if trimmed.is_empty() { "0" } else { trimmed }
}

fn cmp_decimal(left: &str, right: &str) -> Ordering {
    let l = strip_leading_zeros(left);
    let r = strip_leading_zeros(right);
    l.len().cmp(&r.len()).then_with(|| l.cmp(r))
}

fn version_parts(version: &str) -> Result<Vec<&str>, String> {
    if !version_re().is_match(version) {
        return Err("Invalid patcher version".to_owned());
    }
    let mut parts: Vec<&str> = version.split('.').collect();
    if parts.len() == 5 {
        // Legacy tags included the game's extra zero in the middle: 1.6.0.1.2 or 1.0.6.1.1.
        let zero_idx = (1..=2).find(|&i| strip_leading_zeros(parts[i]) == "0");
        let Some(idx) = zero_idx else {
            return Err("Invalid legacy patcher version".to_owned());
        };
        parts.remove(idx);
    }
    Ok(parts)
}

/// Compare numeric components, including legacy 5-part versions from before the 4-part rule.
pub fn compare_versions(left: &str, right: &str) -> Result<Ordering, String> {
    let l = version_parts(left)?;
    let r = version_parts(right)?;
    for (a, b) in l.iter().zip(r.iter()) {
        let ord = cmp_decimal(a, b);
        if ord != Ordering::Equal {
            return Ok(ord);
        }
    }
    Ok(Ordering::Equal)
}

/// Render release notes Markdown as plain display-only dialog text, capped at `MAX_CHANGELOG_CHARS`.
pub fn changelog(markdown: &str) -> String {
    let normalized = markdown.replace("\r\n", "\n");
    let stripped = html_comment_re().replace_all(&normalized, "");
    let lines: Vec<String> = stripped
        .split('\n')
        .map(|line| {
            let s = line.trim_end();
            let s = heading_re().replace(s, "");
            let s = bullet_re().replace(&s, "${1}• ");
            let s = markdown_link_re().replace_all(&s, "$1");
            emphasis_re().replace_all(&s, "").into_owned()
        })
        .collect();
    let joined = lines.join("\n");
    let collapsed = blank_runs_re().replace_all(&joined, "\n\n");
    let text = collapsed.trim();
    if text.chars().count() <= MAX_CHANGELOG_CHARS {
        text.to_owned()
    } else {
        let prefix: String = text.chars().take(MAX_CHANGELOG_CHARS).collect();
        let cut = match prefix.rfind('\n') {
            Some(idx) => &prefix[..idx],
            None => &prefix,
        };
        format!("{}\n…", cut.trim_end())
    }
}

/// Parse a GitHub latest-release JSON payload against `installed` version.
pub fn parse(installed: &str, body: &str) -> UpdateCheckResult {
    parse_inner(installed, body).unwrap_or_else(|| UpdateCheckResult::message_only(INVALID_RELEASE))
}

fn parse_inner(installed: &str, body: &str) -> Option<UpdateCheckResult> {
    let release: Value = serde_json::from_str(body).ok()?;
    let obj = release.as_object()?;
    let tag = obj.get("tag_name")?.as_str()?;
    let version = tag.strip_prefix("android-v")?;
    if obj.get("draft")?.as_bool()? || obj.get("prerelease")?.as_bool()? {
        return None;
    }
    match compare_versions(version, installed).ok()? {
        Ordering::Equal => Some(UpdateCheckResult::message_only(
            "You have the latest patcher version.",
        )),
        Ordering::Less => Some(UpdateCheckResult::message_only(
            "Your patcher version is newer than the latest release.",
        )),
        Ordering::Greater => {
            let expected_url = format!("{RELEASE_ROOT}{tag}/hok-ace-patch.apk");
            let assets = obj.get("assets")?.as_array()?;
            let asset = assets.iter().find_map(|item| {
                let a = item.as_object()?;
                let name = a.get("name").and_then(Value::as_str)?;
                let state = a.get("state").and_then(Value::as_str)?;
                let size = a.get("size").and_then(Value::as_i64)?;
                let url = a.get("browser_download_url").and_then(Value::as_str)?;
                if name == "hok-ace-patch.apk"
                    && state == "uploaded"
                    && (1..=MAX_APK_BYTES).contains(&size)
                    && url == expected_url
                {
                    Some((a, size))
                } else {
                    None
                }
            });
            let Some((asset_obj, size)) = asset else {
                return Some(UpdateCheckResult::message_only(
                    "A newer release has no downloadable Android APK yet. Try again later.",
                ));
            };
            let sha256 = match asset_obj.get("digest") {
                None | Some(Value::Null) => None,
                Some(Value::String(d)) => {
                    let caps = digest_re().captures(d)?;
                    Some(caps[1].to_owned())
                }
                Some(_) => return None,
            };
            let notes = match obj.get("body") {
                Some(Value::String(s)) => changelog(s),
                _ => String::new(),
            };
            Some(UpdateCheckResult {
                message: "A newer patcher version is available.".to_owned(),
                apk: Some(UpdateApk {
                    version: version.to_owned(),
                    download_url: expected_url,
                    bytes: size,
                    sha256,
                }),
                changelog: notes,
            })
        }
    }
}

/// Evaluate an update check through an injected HTTP transport.
pub fn check_with_transport<F>(installed: &str, transport: F) -> UpdateCheckResult
where
    F: FnOnce(&str) -> Result<UpdateHttpResponse, UpdateTransportError>,
{
    match transport(installed) {
        Ok(resp) => match resp.status {
            200 => {
                if resp.body.len() > MAX_RESPONSE_BYTES {
                    UpdateCheckResult::message_only(INVALID_RELEASE)
                } else {
                    match String::from_utf8(resp.body) {
                        Ok(body) => parse(installed, &body),
                        Err(_) => UpdateCheckResult::message_only(INVALID_RELEASE),
                    }
                }
            }
            403 | 429 => UpdateCheckResult::message_only(
                "GitHub is limiting update checks. Try again later.",
            ),
            404 => UpdateCheckResult::message_only(
                "No published patcher release was found. Try again later.",
            ),
            _ => UpdateCheckResult::message_only(
                "GitHub could not check for updates. Try again later.",
            ),
        },
        Err(UpdateTransportError::Timeout) => {
            UpdateCheckResult::message_only("Update check timed out. Try again.")
        }
        Err(UpdateTransportError::Io(_)) => UpdateCheckResult::message_only(
            "The patcher cannot connect to GitHub. Check your internet connection. Then, try again.",
        ),
        Err(UpdateTransportError::Other(_)) => UpdateCheckResult::message_only(INVALID_RELEASE),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CURRENT: &str = "1.6.1.1";
    const NEWER: &str = "1.6.1.10";

    fn release(version: &str, assets: bool) -> String {
        let asset_json = if assets {
            format!(
                r#"{{"name":"hok-ace-patch.apk","state":"uploaded","size":42,"browser_download_url":"https://github.com/halixm-dev/hok-ace-patch/releases/download/android-v{version}/hok-ace-patch.apk"}}"#
            )
        } else {
            String::new()
        };
        format!(
            r#"{{"tag_name":"android-v{version}","draft":false,"prerelease":false,"assets":[{asset_json}]}}"#
        )
    }

    #[test]
    fn versions_compare_every_component_numerically() {
        assert_eq!(compare_versions(NEWER, CURRENT), Ok(Ordering::Greater));
        assert_eq!(
            compare_versions("1.10.0.0", "1.9.99.99"),
            Ok(Ordering::Greater)
        );
        assert_eq!(compare_versions("01.6.1.1", CURRENT), Ok(Ordering::Equal));
        assert_eq!(
            compare_versions("1.6.1.999999999999999999999", CURRENT),
            Ok(Ordering::Greater)
        );
        assert_eq!(compare_versions("1.5.99.99", CURRENT), Ok(Ordering::Less));
        assert_eq!(
            compare_versions("1.6.2.1", "1.6.1.99"),
            Ok(Ordering::Greater)
        );
    }

    #[test]
    fn legacy_versions_compare_with_four_part_versions() {
        assert_eq!(compare_versions("1.6.0.1.1", CURRENT), Ok(Ordering::Equal));
        assert_eq!(compare_versions("1.0.6.1.1", CURRENT), Ok(Ordering::Equal));
        assert_eq!(
            compare_versions("1.6.1.2", "1.6.0.1.1"),
            Ok(Ordering::Greater)
        );
        assert_eq!(
            compare_versions(CURRENT, "1.4.0.2.99"),
            Ok(Ordering::Greater)
        );
        assert!(parse("1.6.0.1.1", &release(NEWER, true)).apk.is_some());
        assert!(parse(CURRENT, &release("1.6.0.1.1", true)).apk.is_none());
    }

    #[test]
    fn only_newer_stable_android_release_offers_download() {
        let result = parse(CURRENT, &release(NEWER, true));
        let apk = result.apk.as_ref().expect("apk");
        assert_eq!(apk.version, NEWER);
        assert!(apk.download_url.ends_with(&format!("android-v{NEWER}/hok-ace-patch.apk")));
        assert_eq!(apk.bytes, 42);
        assert_eq!(
            parse(CURRENT, &release(CURRENT, true)).message,
            "You have the latest patcher version."
        );
        assert_eq!(
            parse(NEWER, &release(CURRENT, true)).message,
            "Your patcher version is newer than the latest release."
        );
        assert!(
            parse(
                CURRENT,
                &release(NEWER, true).replace("\"prerelease\":false", "\"prerelease\":true")
            )
            .apk
            .is_none()
        );
        assert!(
            parse(
                CURRENT,
                &release(NEWER, true).replace("\"draft\":false", "\"draft\":true")
            )
            .apk
            .is_none()
        );
    }

    #[test]
    fn accepts_optional_github_digest_and_rejects_invalid_digest() {
        let digest = "a".repeat(64);
        let body = release(NEWER, true).replace(
            "\"size\":42",
            &format!("\"size\":42,\"digest\":\"sha256:{digest}\""),
        );
        assert_eq!(
            parse(CURRENT, &body).apk.and_then(|a| a.sha256).as_deref(),
            Some(digest.as_str())
        );
        assert!(parse(CURRENT, &body.replace(&digest, "bad")).apk.is_none());
    }

    #[test]
    fn malformed_versions_and_bodies_never_offer_an_update() {
        for bad in ["1.2.3", "1.6.1.2-beta", "1.6.1.-1", "1.6.1.2.3", "1.6.0.1.2.3", ""] {
            assert!(parse(CURRENT, &release(bad, true)).apk.is_none());
        }
        for bad in [
            "garbage".to_owned(),
            "{}".to_owned(),
            "[]".to_owned(),
            release(NEWER, true).replace("android-v", "v"),
        ] {
            assert!(parse(CURRENT, &bad).apk.is_none());
        }
        assert!(parse("bad installed version", &release(NEWER, true)).apk.is_none());
    }

    #[test]
    fn newer_release_carries_its_changelog_as_plain_text() {
        let notes = "## Fixes\\r\\n\\r\\n\\r\\n- **Faster** patching\\n* See [the guide](https://example.com)<!-- hidden -->\\n  - `nested`";
        let body = release(NEWER, true).replace("\"draft\"", &format!("\"body\":\"{notes}\",\"draft\""));
        assert_eq!(
            parse(CURRENT, &body).changelog,
            "Fixes\n\n• Faster patching\n• See the guide\n  • nested"
        );
        assert_eq!(
            parse(
                CURRENT,
                &release(NEWER, true).replace("\"draft\"", "\"body\":null,\"draft\"")
            )
            .changelog,
            ""
        );
        assert_eq!(parse(CURRENT, &release(NEWER, true)).changelog, "");
        assert_eq!(
            parse(
                CURRENT,
                &release(CURRENT, true).replace("\"draft\"", "\"body\":\"x\",\"draft\"")
            )
            .changelog,
            ""
        );
    }

    #[test]
    fn long_changelog_is_cut_at_a_line_break() {
        let long = (1..=1_000)
            .map(|i| format!("line {i}"))
            .collect::<Vec<_>>()
            .join("\n");
        let text = changelog(&long);
        assert!(text.chars().count() <= 4_002);
        assert!(text.ends_with("\n…"));
        let trimmed = text.strip_suffix("\n…").expect("suffix");
        assert!(
            trimmed
                .lines()
                .all(|l| l.starts_with("line ") && l[5..].chars().all(|c| c.is_ascii_digit()))
        );
    }

    #[test]
    fn missing_unready_empty_or_foreign_apk_does_not_offer_download() {
        assert!(
            parse(CURRENT, &release(NEWER, false))
                .message
                .contains("no downloadable")
        );
        for bad in [
            release(NEWER, true).replace("github.com/", "example.com/"),
            release(NEWER, true).replace("\"uploaded\"", "\"new\""),
            release(NEWER, true).replace("\"size\":42", "\"size\":0"),
            release(NEWER, true).replace("hok-ace-patch.apk", "other.apk"),
        ] {
            assert!(parse(CURRENT, &bad).apk.is_none());
        }
    }

    #[test]
    fn transport_errors_and_oversized_response_are_recoverable() {
        for status in [403, 429, 404, 500, 302] {
            let res = check_with_transport(CURRENT, |_| {
                Ok(UpdateHttpResponse {
                    status,
                    body: Vec::new(),
                })
            });
            assert!(res.apk.is_none());
            assert!(res.message.contains("later"));
        }
        let oversized = check_with_transport(CURRENT, |_| {
            Ok(UpdateHttpResponse {
                status: 200,
                body: vec![b' '; MAX_RESPONSE_BYTES + 1],
            })
        });
        assert!(oversized.apk.is_none());
        assert_eq!(oversized.message, INVALID_RELEASE);

        let timeout = check_with_transport(CURRENT, |_| Err(UpdateTransportError::Timeout));
        assert!(timeout.apk.is_none());
        assert!(timeout.message.contains("timed out"));

        let offline = check_with_transport(CURRENT, |_| {
            Err(UpdateTransportError::Io("offline".to_owned()))
        });
        assert!(offline.apk.is_none());
        assert!(offline.message.contains("internet"));
    }
}
