//! Scoped Re-download consent rules and record serialization.

use std::collections::HashSet;
use std::str::FromStr;

use serde_json::{Map, Value};

use super::error::StoreError;
use super::policy::{is_valid_sha256, is_valid_uuid};

const MAX_FILES: u64 = 8192;
const MAX_BYTES: u64 = 64 * 1024 * 1024 * 1024;
const MAX_PACKAGES: usize = 1024;

/// State of a scoped Re-download consent record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RedownloadState {
    /// Waiting for the user or coordinator to answer this exact plan.
    AwaitingConsent,
    /// User declined this exact plan.
    Declined,
    /// Approved for deletion; no file deleted yet.
    Approved,
    /// Deletion of the approved plan has started.
    Deleting,
    /// The plan's files are deleted; waiting for the game to re-download them.
    Deleted,
    /// User confirmed the game finished downloading the deleted files.
    DownloadsConfirmed,
}

impl RedownloadState {
    /// All states in canonical order.
    pub const ALL: [Self; 6] = [
        Self::AwaitingConsent,
        Self::Declined,
        Self::Approved,
        Self::Deleting,
        Self::Deleted,
        Self::DownloadsConfirmed,
    ];

    /// Wire string representation.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::AwaitingConsent => "awaiting_consent",
            Self::Declined => "declined",
            Self::Approved => "approved",
            Self::Deleting => "deleting",
            Self::Deleted => "deleted",
            Self::DownloadsConfirmed => "downloads_confirmed",
        }
    }

    const fn is_consumed(self) -> bool {
        matches!(self, Self::Deleted | Self::DownloadsConfirmed)
    }
}

impl FromStr for RedownloadState {
    type Err = StoreError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|state| state.as_str() == s)
            .ok_or_else(|| StoreError::Validation(format!("Unknown Re-download state: {s}")))
    }
}

/// Who approved a Re-download plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApprovalSource {
    /// Approved automatically by the coordinator under the loop guard.
    Automatic,
    /// Approved explicitly by the user.
    User,
}

impl ApprovalSource {
    /// Wire string representation.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Automatic => "automatic",
            Self::User => "user",
        }
    }
}

impl FromStr for ApprovalSource {
    type Err = StoreError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "automatic" => Ok(Self::Automatic),
            "user" => Ok(Self::User),
            _ => Err(StoreError::Validation(format!(
                "Unknown Re-download approval source: {s}"
            ))),
        }
    }
}

/// Approval metadata attached to an approved/deleting/deleted Re-download plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RedownloadApproval {
    /// Unique approval UUID.
    pub id: String,
    /// Approval timestamp in epoch milliseconds.
    pub approved_ms: u64,
    /// Who granted the approval.
    pub source: ApprovalSource,
    /// True when loaded from a legacy record that omitted `source` (preserves shape on encode).
    pub legacy_approval: bool,
}

/// Scoped Re-download plan and consent state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RedownloadConsentRecord {
    /// Plan directory UUID.
    pub plan_id: String,
    /// Lowercase SHA-256 hex digest of `plan.json`.
    pub plan_sha256: String,
    /// Number of files in the deletion plan.
    pub files: u64,
    /// Numeric package IDs covered by the plan.
    pub packages: Vec<String>,
    /// Total bytes to be deleted.
    pub bytes: u64,
    /// Current consent/execution state.
    pub state: RedownloadState,
    /// Approval metadata when approved or beyond.
    pub approval: Option<RedownloadApproval>,
}

impl RedownloadConsentRecord {
    /// Approved for deletion and not yet consumed by a completed deletion.
    pub fn is_approved(&self) -> bool {
        matches!(
            self.state,
            RedownloadState::Approved | RedownloadState::Deleting
        ) && self.approval.is_some()
    }

    /// Waiting for an answer or declined.
    pub fn needs_answer(&self) -> bool {
        matches!(
            self.state,
            RedownloadState::AwaitingConsent | RedownloadState::Declined
        )
    }
}

fn is_valid_package_id(value: &str) -> bool {
    (1..=20).contains(&value.len()) && value.bytes().all(|b| b.is_ascii_digit())
}

/// Whether automatic Re-download approval applies to `plan`.
///
/// Approval is always automatic when there is at least one package to delete
/// and the plan has not already been approved or consumed (no loop-guard
/// review step).
pub fn automatic_allowed(
    state: Option<RedownloadState>,
    _delete_attempts: u32,
    _redownloaded: &[String],
    packages: &[String],
) -> bool {
    matches!(
        state,
        Some(RedownloadState::AwaitingConsent | RedownloadState::Declined)
    ) && !packages.is_empty()
}

/// Whether a new approval as `source` keeps the run's `redownload_delete` attempt count.
pub fn keeps_delete_attempts(
    source: ApprovalSource,
    previous_state: Option<RedownloadState>,
) -> bool {
    source == ApprovalSource::Automatic && previous_state.is_some_and(|state| !state.is_consumed())
}

/// Whether a confirmed Re-download download answers the source-download gate for this run.
pub fn answers_source_download(
    may_continue: bool,
    redownload: Option<&RedownloadConsentRecord>,
    deleted_plan_sha256: Option<&str>,
) -> bool {
    let Some(plan) = redownload else {
        return false;
    };
    let Some(deleted_sha) = deleted_plan_sha256 else {
        return false;
    };
    may_continue
        && plan.state == RedownloadState::DownloadsConfirmed
        && is_valid_sha256(deleted_sha)
        && plan.plan_sha256 == deleted_sha
}

/// Proposes a deletion plan, preserving an existing unconsumed answer for the same digest.
pub fn propose(
    current: Option<&RedownloadConsentRecord>,
    plan_id: &str,
    plan_sha256: &str,
    files: u64,
    packages: Vec<String>,
    bytes: u64,
) -> RedownloadConsentRecord {
    if let Some(cur) = current
        && cur.plan_sha256 == plan_sha256
        && !cur.state.is_consumed()
    {
        let mut updated = cur.clone();
        updated.plan_id = plan_id.to_owned();
        return updated;
    }
    RedownloadConsentRecord {
        plan_id: plan_id.to_owned(),
        plan_sha256: plan_sha256.to_owned(),
        files,
        packages,
        bytes,
        state: RedownloadState::AwaitingConsent,
        approval: None,
    }
}

/// Marks `plan` approved as `source` with `approval_id` at `now_ms`.
pub fn approve(
    plan: &RedownloadConsentRecord,
    source: ApprovalSource,
    approval_id: &str,
    now_ms: u64,
) -> RedownloadConsentRecord {
    let mut updated = plan.clone();
    updated.state = RedownloadState::Approved;
    updated.approval = Some(RedownloadApproval {
        id: approval_id.to_owned(),
        approved_ms: now_ms,
        source,
        legacy_approval: false,
    });
    updated
}

/// Returns `current` if it matches `plan_sha256` and is awaiting an answer or declined.
pub fn answerable<'a>(
    current: Option<&'a RedownloadConsentRecord>,
    plan_sha256: &str,
) -> Result<&'a RedownloadConsentRecord, StoreError> {
    let plan = current
        .ok_or_else(|| StoreError::Validation("No Re-download plan waits for approval".into()))?;
    if plan.plan_sha256 != plan_sha256 {
        return Err(StoreError::Conflict(
            "The Re-download plan changed; review it again".into(),
        ));
    }
    if !plan.needs_answer() {
        return Err(StoreError::Conflict(
            "This Re-download plan was already answered".into(),
        ));
    }
    Ok(plan)
}

/// Marks the matching answerable plan as `Declined`.
pub fn decline(
    current: Option<&RedownloadConsentRecord>,
    plan_sha256: &str,
) -> Result<RedownloadConsentRecord, StoreError> {
    let mut plan = answerable(current, plan_sha256)?.clone();
    plan.state = RedownloadState::Declined;
    Ok(plan)
}

/// Advances an approved plan to `Deleting` or `Deleted`.
pub fn mark_progress(
    current: Option<&RedownloadConsentRecord>,
    plan_sha256: &str,
    state: RedownloadState,
    may_continue: bool,
) -> Result<RedownloadConsentRecord, StoreError> {
    let plan = current.ok_or_else(|| StoreError::Validation("No Re-download plan".into()))?;
    if plan.plan_sha256 != plan_sha256 {
        return Err(StoreError::Conflict("Re-download plan differs".into()));
    }
    let allowed = match state {
        RedownloadState::Deleting => may_continue && plan.is_approved(),
        RedownloadState::Deleted => matches!(
            plan.state,
            RedownloadState::Deleting
                | RedownloadState::Deleted
                | RedownloadState::DownloadsConfirmed
        ),
        _ => false,
    };
    if !allowed {
        return Err(StoreError::Validation(
            "Invalid Re-download progress".into(),
        ));
    }
    let mut updated = plan.clone();
    updated.state = state;
    Ok(updated)
}

/// Resets an approved plan whose deletion budget is spent back to `AwaitingConsent`.
pub fn require_fresh_consent(
    current: Option<&RedownloadConsentRecord>,
    plan_sha256: &str,
) -> Result<RedownloadConsentRecord, StoreError> {
    let plan = current.ok_or_else(|| StoreError::Validation("No Re-download plan".into()))?;
    if plan.plan_sha256 != plan_sha256 || !plan.is_approved() {
        return Err(StoreError::Conflict("Re-download plan differs".into()));
    }
    let mut updated = plan.clone();
    updated.state = RedownloadState::AwaitingConsent;
    updated.approval = None;
    Ok(updated)
}

/// Records that the user confirmed the game finished downloading the deleted files.
pub fn confirm_downloads(
    current: Option<&RedownloadConsentRecord>,
) -> Result<RedownloadConsentRecord, StoreError> {
    let plan = current
        .filter(|p| p.state == RedownloadState::Deleted)
        .ok_or_else(|| {
            StoreError::Validation("No Re-download waits for the game's download".into())
        })?;
    let mut updated = plan.clone();
    updated.state = RedownloadState::DownloadsConfirmed;
    Ok(updated)
}

fn validate_redownload_header<'a>(
    obj: &'a Map<String, Value>,
) -> Result<(RedownloadState, &'a [Value]), StoreError> {
    let expected_keys = [
        "plan_id",
        "plan_sha256",
        "files",
        "packages",
        "bytes",
        "state",
        "approval",
    ];
    if obj.len() != expected_keys.len() || !expected_keys.iter().all(|k| obj.contains_key(*k)) {
        return Err(StoreError::Validation(
            "Unknown or missing run fields".into(),
        ));
    }

    let plan_id = obj["plan_id"]
        .as_str()
        .ok_or_else(|| StoreError::Validation("plan_id must be a string".into()))?;
    if !is_valid_uuid(plan_id) {
        return Err(StoreError::Validation("Invalid patch session".into()));
    }

    let plan_sha256 = obj["plan_sha256"]
        .as_str()
        .ok_or_else(|| StoreError::Validation("plan_sha256 must be a string".into()))?;
    if !is_valid_sha256(plan_sha256) {
        return Err(StoreError::Validation("Invalid plan_sha256".into()));
    }

    let state_str = obj["state"]
        .as_str()
        .ok_or_else(|| StoreError::Validation("state must be a string".into()))?;
    let state = RedownloadState::from_str(state_str)?;

    let files = obj["files"]
        .as_u64()
        .ok_or_else(|| StoreError::Validation("Expected integer files".into()))?;
    if !(1..=MAX_FILES).contains(&files) {
        return Err(StoreError::Validation("files out of bounds".into()));
    }

    let bytes = obj["bytes"]
        .as_u64()
        .ok_or_else(|| StoreError::Validation("Expected integer bytes".into()))?;
    if bytes > MAX_BYTES {
        return Err(StoreError::Validation("bytes out of bounds".into()));
    }

    let packages = obj["packages"]
        .as_array()
        .ok_or_else(|| StoreError::Validation("packages must be an array".into()))?;
    if packages.is_empty() || packages.len() > MAX_PACKAGES {
        return Err(StoreError::Validation(
            "packages length out of bounds".into(),
        ));
    }

    Ok((state, packages))
}

fn validate_redownload_packages(packages: &[Value]) -> Result<(), StoreError> {
    let mut seen = HashSet::with_capacity(packages.len());
    for pkg in packages {
        let name = pkg
            .as_str()
            .filter(|s| is_valid_package_id(s))
            .ok_or_else(|| StoreError::Validation("Invalid Re-download package".into()))?;
        if !seen.insert(name) {
            return Err(StoreError::Validation(
                "Duplicate Re-download package".into(),
            ));
        }
    }
    Ok(())
}

fn validate_redownload_approval(approval: &Value, approved: bool) -> Result<(), StoreError> {
    if approval.is_null() {
        if approved {
            return Err(StoreError::Validation(
                "An approved Re-download needs its approval".into(),
            ));
        }
        return Ok(());
    }
    if !approved {
        return Err(StoreError::Validation(
            "An unanswered Re-download cannot carry an approval".into(),
        ));
    }

    let app_obj = approval
        .as_object()
        .ok_or_else(|| StoreError::Validation("approval must be an object".into()))?;
    let has_source = app_obj.contains_key("source");
    let expected_len = if has_source { 3 } else { 2 };
    if app_obj.len() != expected_len
        || !app_obj.contains_key("id")
        || !app_obj.contains_key("approved_ms")
    {
        return Err(StoreError::Validation(
            "Unknown or missing run fields".into(),
        ));
    }

    let id = app_obj["id"]
        .as_str()
        .ok_or_else(|| StoreError::Validation("approval.id must be a string".into()))?;
    if !is_valid_uuid(id) {
        return Err(StoreError::Validation("Invalid patch session".into()));
    }
    let approved_ms = app_obj["approved_ms"]
        .as_u64()
        .ok_or_else(|| StoreError::Validation("Expected integer approved_ms".into()))?;
    if approved_ms == 0 {
        return Err(StoreError::Validation(
            "approved_ms must be positive".into(),
        ));
    }
    if let Some(src_val) = app_obj.get("source") {
        let src_str = src_val
            .as_str()
            .ok_or_else(|| StoreError::Validation("approval.source must be a string".into()))?;
        let _ = ApprovalSource::from_str(src_str)?;
    }

    Ok(())
}

/// Validates a serialized `redownload` JSON record.
pub fn validate(value: &Value) -> Result<(), StoreError> {
    let obj = value
        .as_object()
        .ok_or_else(|| StoreError::Validation("redownload record must be an object".into()))?;
    let (state, packages) = validate_redownload_header(obj)?;
    validate_redownload_packages(packages)?;
    let approved = !matches!(
        state,
        RedownloadState::AwaitingConsent | RedownloadState::Declined
    );
    validate_redownload_approval(&obj["approval"], approved)
}

/// Decodes a validated `redownload` JSON record into `RedownloadConsentRecord`.
pub fn decode(value: &Value) -> Result<RedownloadConsentRecord, StoreError> {
    validate(value)?;
    let obj = value.as_object().expect("validated");
    let packages = obj["packages"]
        .as_array()
        .expect("validated")
        .iter()
        .map(|v| v.as_str().expect("validated").to_owned())
        .collect();
    let approval = if obj["approval"].is_null() {
        None
    } else {
        let app_obj = obj["approval"].as_object().expect("validated");
        let legacy_approval = !app_obj.contains_key("source");
        let source = match app_obj.get("source").and_then(Value::as_str) {
            Some(s) => ApprovalSource::from_str(s)?,
            None => ApprovalSource::User,
        };
        Some(RedownloadApproval {
            id: app_obj["id"].as_str().expect("validated").to_owned(),
            approved_ms: app_obj["approved_ms"].as_u64().expect("validated"),
            source,
            legacy_approval,
        })
    };
    Ok(RedownloadConsentRecord {
        plan_id: obj["plan_id"].as_str().expect("validated").to_owned(),
        plan_sha256: obj["plan_sha256"].as_str().expect("validated").to_owned(),
        files: obj["files"].as_u64().expect("validated"),
        packages,
        bytes: obj["bytes"].as_u64().expect("validated"),
        state: RedownloadState::from_str(obj["state"].as_str().expect("validated"))?,
        approval,
    })
}

/// Encodes `plan` to its JSON record, preserving legacy shape when `legacy_approval` is true.
pub fn encode(plan: &RedownloadConsentRecord) -> Result<Value, StoreError> {
    let approval = match &plan.approval {
        None => Value::Null,
        Some(app) => {
            let mut app_map = Map::new();
            app_map.insert("id".into(), Value::String(app.id.clone()));
            app_map.insert("approved_ms".into(), app.approved_ms.into());
            if !app.legacy_approval {
                app_map.insert(
                    "source".into(),
                    Value::String(app.source.as_str().to_owned()),
                );
            }
            Value::Object(app_map)
        }
    };
    let mut map = Map::new();
    map.insert("plan_id".into(), Value::String(plan.plan_id.clone()));
    map.insert(
        "plan_sha256".into(),
        Value::String(plan.plan_sha256.clone()),
    );
    map.insert("files".into(), plan.files.into());
    map.insert(
        "packages".into(),
        Value::Array(plan.packages.iter().cloned().map(Value::String).collect()),
    );
    map.insert("bytes".into(), plan.bytes.into());
    map.insert(
        "state".into(),
        Value::String(plan.state.as_str().to_owned()),
    );
    map.insert("approval".into(), approval);
    Ok(Value::Object(map))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const PLAN_ID: &str = "00000000-0000-4000-8000-000000000001";
    const APPROVAL_ID: &str = "00000000-0000-4000-8000-000000000002";

    fn sha_a() -> String {
        "a".repeat(64)
    }

    fn sha_b() -> String {
        "b".repeat(64)
    }

    fn fresh() -> RedownloadConsentRecord {
        propose(
            None,
            PLAN_ID,
            &sha_a(),
            3,
            vec!["12".into(), "40".into()],
            1_000,
        )
    }

    // --- RedownloadConsentTest.kt (8 tests) ---

    #[test]
    fn a_same_digest_keeps_its_answer_and_follows_the_newest_folder() {
        let declined = decline(Some(&fresh()), &sha_a()).expect("decline");
        let again = propose(
            Some(&declined),
            "00000000-0000-4000-8000-000000000009",
            &sha_a(),
            3,
            vec!["12".into(), "40".into()],
            1_000,
        );
        assert_eq!(RedownloadState::Declined, again.state);
        assert_eq!("00000000-0000-4000-8000-000000000009", again.plan_id);
    }

    #[test]
    fn a_changed_digest_or_a_consumed_plan_starts_unanswered() {
        let approved = approve(&fresh(), ApprovalSource::User, APPROVAL_ID, 5);
        let changed = propose(Some(&approved), PLAN_ID, &sha_b(), 4, vec!["12".into()], 9);
        assert_eq!(RedownloadState::AwaitingConsent, changed.state);
        assert!(changed.approval.is_none());

        let deleting = mark_progress(Some(&approved), &sha_a(), RedownloadState::Deleting, true)
            .expect("deleting");
        let deleted = mark_progress(Some(&deleting), &sha_a(), RedownloadState::Deleted, true)
            .expect("deleted");
        let reproposed = propose(
            Some(&deleted),
            PLAN_ID,
            &sha_a(),
            3,
            vec!["12".into(), "40".into()],
            1_000,
        );
        assert_eq!(RedownloadState::AwaitingConsent, reproposed.state);
        assert!(reproposed.approval.is_none());
    }

    #[test]
    fn only_an_unanswered_plan_of_the_same_digest_takes_an_answer() {
        assert!(answerable(None, &sha_a()).is_err());
        assert!(answerable(Some(&fresh()), &sha_b()).is_err());
        let approved = approve(&fresh(), ApprovalSource::Automatic, APPROVAL_ID, 5);
        assert!(decline(Some(&approved), &sha_a()).is_err());
        let declined = decline(Some(&fresh()), &sha_a()).expect("decline");
        assert!(
            answerable(Some(&declined), &sha_a())
                .expect("answerable")
                .needs_answer()
        );
    }

    #[test]
    fn deletion_needs_an_approval_and_a_run_that_may_continue() {
        let approved = approve(&fresh(), ApprovalSource::User, APPROVAL_ID, 5);
        assert!(mark_progress(Some(&fresh()), &sha_a(), RedownloadState::Deleting, true).is_err());
        assert!(
            mark_progress(Some(&approved), &sha_a(), RedownloadState::Deleting, false).is_err()
        );
        assert!(mark_progress(Some(&approved), &sha_a(), RedownloadState::Deleted, true).is_err());
        assert!(mark_progress(Some(&approved), &sha_a(), RedownloadState::Approved, true).is_err());

        let deleting = mark_progress(Some(&approved), &sha_a(), RedownloadState::Deleting, true)
            .expect("deleting");
        let deleted = mark_progress(Some(&deleting), &sha_a(), RedownloadState::Deleted, false)
            .expect("deleted even after stop");
        assert_eq!(RedownloadState::Deleted, deleted.state);
    }

    #[test]
    fn a_spent_budget_asks_the_same_plan_again_and_downloads_follow_deletion() {
        let approved = approve(&fresh(), ApprovalSource::Automatic, APPROVAL_ID, 5);
        let fresher = require_fresh_consent(Some(&approved), &sha_a()).expect("fresh");
        assert_eq!(RedownloadState::AwaitingConsent, fresher.state);
        assert!(fresher.approval.is_none());
        assert!(require_fresh_consent(Some(&fresher), &sha_a()).is_err());
        assert!(confirm_downloads(Some(&approved)).is_err());

        let deleting = mark_progress(Some(&approved), &sha_a(), RedownloadState::Deleting, true)
            .expect("deleting");
        let deleted = mark_progress(Some(&deleting), &sha_a(), RedownloadState::Deleted, true)
            .expect("deleted");
        assert_eq!(
            RedownloadState::DownloadsConfirmed,
            confirm_downloads(Some(&deleted)).expect("confirm").state
        );
    }

    #[test]
    fn every_saved_state_round_trips_through_its_record() {
        let approved = approve(&fresh(), ApprovalSource::Automatic, APPROVAL_ID, 5);
        let deleting = mark_progress(Some(&approved), &sha_a(), RedownloadState::Deleting, true)
            .expect("deleting");
        let declined = decline(Some(&fresh()), &sha_a()).expect("declined");
        for plan in [fresh(), declined, approved, deleting] {
            let record = encode(&plan).expect("encode");
            validate(&record).expect("validate");
            assert_eq!(plan, decode(&record).expect("decode"));
        }
    }

    #[test]
    fn a_legacy_approval_keeps_its_shape_and_reads_as_the_users() {
        let approved = approve(&fresh(), ApprovalSource::User, APPROVAL_ID, 5);
        let mut record = encode(&approved).expect("encode");
        record["approval"]
            .as_object_mut()
            .expect("approval obj")
            .remove("source");
        validate(&record).expect("validate legacy");
        let legacy = decode(&record).expect("decode legacy");
        let legacy_app = legacy.approval.as_ref().expect("approval");
        assert_eq!(ApprovalSource::User, legacy_app.source);
        assert!(legacy_app.legacy_approval);

        let deleting =
            mark_progress(Some(&legacy), &sha_a(), RedownloadState::Deleting, true).expect("del");
        let encoded_deleting = encode(&deleting).expect("encode");
        assert!(
            !encoded_deleting["approval"]
                .as_object()
                .expect("obj")
                .contains_key("source")
        );
    }

    #[test]
    fn a_record_inconsistent_with_its_state_is_refused() {
        let mut unanswered = encode(&fresh()).expect("encode");
        unanswered["approval"] = json!({
            "id": APPROVAL_ID,
            "approved_ms": 5,
            "source": "user",
        });
        assert!(validate(&unanswered).is_err());

        let approved_plan = approve(&fresh(), ApprovalSource::User, APPROVAL_ID, 5);
        let mut approved = encode(&approved_plan).expect("encode");
        approved["approval"] = Value::Null;
        assert!(validate(&approved).is_err());

        let mut duplicate = encode(&fresh()).expect("encode");
        duplicate["packages"] = json!(["12", "12"]);
        assert!(validate(&duplicate).is_err());
    }

    // --- RedownloadSourceAnswerTest.kt (3 tests) ---

    fn consent(state: RedownloadState, sha: &str) -> RedownloadConsentRecord {
        let approval = if matches!(state, RedownloadState::Approved | RedownloadState::Deleting) {
            Some(RedownloadApproval {
                id: APPROVAL_ID.into(),
                approved_ms: 1,
                source: ApprovalSource::User,
                legacy_approval: false,
            })
        } else {
            None
        };
        RedownloadConsentRecord {
            plan_id: PLAN_ID.into(),
            plan_sha256: sha.to_owned(),
            files: 3,
            packages: vec!["1".into()],
            bytes: 37_896_229,
            state,
            approval,
        }
    }

    #[test]
    fn the_confirmed_download_of_this_runs_own_deletion_answers() {
        assert!(answers_source_download(
            true,
            Some(&consent(RedownloadState::DownloadsConfirmed, &sha_a())),
            Some(&sha_a()),
        ));
    }

    #[test]
    fn an_unconfirmed_or_unfinished_plan_answers_nothing() {
        for state in RedownloadState::ALL {
            if state == RedownloadState::DownloadsConfirmed {
                continue;
            }
            assert!(!answers_source_download(
                true,
                Some(&consent(state, &sha_a())),
                Some(&sha_a()),
            ));
        }
        assert!(!answers_source_download(true, None, Some(&sha_a())));
    }

    #[test]
    fn a_stopped_run_or_another_plans_deletion_answers_nothing() {
        let confirmed = consent(RedownloadState::DownloadsConfirmed, &sha_a());
        assert!(!answers_source_download(
            false,
            Some(&confirmed),
            Some(&sha_a())
        ));
        assert!(!answers_source_download(
            true,
            Some(&confirmed),
            Some(&sha_b())
        ));
        assert!(!answers_source_download(true, Some(&confirmed), None));
        assert!(!answers_source_download(true, Some(&confirmed), Some("")));
        let upper = "A".repeat(64);
        assert!(!answers_source_download(
            true,
            Some(&consent(RedownloadState::DownloadsConfirmed, &upper)),
            Some(&upper),
        ));
    }

    // --- AutomaticRedownloadTest.kt (8 tests) ---

    fn allowed(
        state: Option<RedownloadState>,
        attempts: u32,
        redownloaded: &[&str],
        packages: &[&str],
    ) -> bool {
        let redownloaded_vec: Vec<String> = redownloaded.iter().map(|s| (*s).to_owned()).collect();
        let packages_vec: Vec<String> = packages.iter().map(|s| (*s).to_owned()).collect();
        automatic_allowed(state, attempts, &redownloaded_vec, &packages_vec)
    }

    #[test]
    fn a_fresh_plan_is_approved_automatically() {
        assert!(allowed(
            Some(RedownloadState::AwaitingConsent),
            0,
            &[],
            &["15"]
        ));
        assert!(allowed(
            Some(RedownloadState::AwaitingConsent),
            0,
            &[],
            &["1", "15"]
        ));
    }

    #[test]
    fn a_package_already_redownloaded_in_this_run_is_still_approved_automatically() {
        assert!(allowed(
            Some(RedownloadState::AwaitingConsent),
            0,
            &["15"],
            &["15"]
        ));
        assert!(allowed(
            Some(RedownloadState::AwaitingConsent),
            0,
            &["15"],
            &["1", "15"]
        ));
    }

    #[test]
    fn another_package_after_an_earlier_redownload_is_still_approved() {
        assert!(allowed(
            Some(RedownloadState::AwaitingConsent),
            1,
            &["15"],
            &["21"]
        ));
    }

    #[test]
    fn a_changed_plan_before_any_deletion_is_approved_again() {
        assert!(allowed(
            Some(RedownloadState::AwaitingConsent),
            1,
            &[],
            &["15"]
        ));
    }

    #[test]
    fn a_spent_deletion_budget_is_still_approved_automatically() {
        assert!(allowed(
            Some(RedownloadState::AwaitingConsent),
            2,
            &[],
            &["15"]
        ));
    }

    #[test]
    fn only_an_unapproved_plan_with_packages_is_approved_automatically() {
        for state in RedownloadState::ALL {
            if matches!(
                state,
                RedownloadState::AwaitingConsent | RedownloadState::Declined
            ) {
                assert!(allowed(Some(state), 0, &[], &["15"]));
                continue;
            }
            assert!(!allowed(Some(state), 0, &[], &["15"]));
        }
        assert!(!allowed(None, 0, &[], &["15"]));
        assert!(!allowed(
            Some(RedownloadState::AwaitingConsent),
            0,
            &[],
            &[]
        ));
    }

    #[test]
    fn an_automatic_reapproval_after_an_interrupted_deletion_keeps_its_count() {
        for state in [
            RedownloadState::Deleting,
            RedownloadState::Approved,
            RedownloadState::AwaitingConsent,
        ] {
            assert!(keeps_delete_attempts(
                ApprovalSource::Automatic,
                Some(state)
            ));
        }
        assert!(allowed(
            Some(RedownloadState::AwaitingConsent),
            1,
            &[],
            &["15"]
        ));
        assert!(allowed(
            Some(RedownloadState::AwaitingConsent),
            2,
            &[],
            &["15"]
        ));
    }

    #[test]
    fn the_users_approval_and_a_consumed_plan_start_a_fresh_budget() {
        for state in RedownloadState::ALL {
            assert!(!keeps_delete_attempts(ApprovalSource::User, Some(state)));
        }
        assert!(!keeps_delete_attempts(ApprovalSource::User, None));

        for state in [
            Some(RedownloadState::Deleted),
            Some(RedownloadState::DownloadsConfirmed),
            None,
        ] {
            assert!(!keeps_delete_attempts(ApprovalSource::Automatic, state));
        }
    }
}
