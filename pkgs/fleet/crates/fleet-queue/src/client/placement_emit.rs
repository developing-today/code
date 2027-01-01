//! Best-effort placement-record emission on the queue-claim path (#4986).
//!
//! After a successful claim (the `GuardOutcome::Serve` arm of
//! `cmd_claim`), the queue client invokes the placement-record PoC
//! binary with answers describing the handoff and logs the emitted
//! record. The claim itself is the placement for queue work (#8187):
//! every claimed task records the claiming lane's option under rule
//! `"exception"` with an E1 exception id citing #8187.
//! Automatic claims can additionally run the machine registry reader
//! before contacting the broker; only its selected machine may claim.
//!
//! Record emission never fails the claim. When `FLEET_PLACEMENT_POLICY`
//! is unset the emitter is fully silent; a missing binary, an
//! unreadable policy, or a record error costs one stderr line and the
//! claim proceeds with its original output and exit code. The separate
//! machine gate is opt-in and fails closed before broker contact.

use serde_json::{Value, json};
use std::io::Write;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

/// Resolve the placement-record binary: explicit override or PATH.
fn record_bin() -> String {
    std::env::var("FLEET_PLACEMENT_RECORD_BIN")
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "placement-record".to_string())
}

/// The policy file this emission evaluates against. None means the
/// wiring is not configured here: skip silently.
fn policy_path() -> Option<String> {
    std::env::var("FLEET_PLACEMENT_POLICY")
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

/// An optional non-empty env value.
fn env_value(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

/// Map a claiming lane to the placement option it runs on.
/// `oc-*` lanes run OpenChamber sessions; `code-*` lanes run
/// Muse sessions. An explicit option supports lane names that do not
/// encode a family; an unknown explicit value suppresses emission rather
/// than falling back to a guess.
pub fn lane_option(lane: &str) -> Option<&'static str> {
    if let Some(option) = env_value("FLEET_PLACEMENT_OPTION") {
        return match option.as_str() {
            "opencode-session" => Some("opencode-session"),
            "aster-codex" => Some("aster-codex"),
            "Muse" => Some("Muse"),
            _ => None,
        };
    }

    if lane.starts_with("oc-") {
        Some("opencode-session")
    } else if lane.starts_with("code-") {
        Some("Muse")
    } else {
        None
    }
}

/// The machine placement selected from the registry before the queue claim.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MachinePlacement {
    pub id: String,
    pub view: String,
    pub tier: i64,
    pub local_id: String,
}

impl MachinePlacement {
    pub fn is_local_machine(&self) -> bool {
        self.id == self.local_id
    }
}

/// Run the registry reader for an automatic queue claim. Machine placement
/// is opt-in until each execution host has a reviewed registry identity.
/// Partial configuration fails closed rather than skipping the machine gate.
pub fn machine_placement_for_claim() -> Result<Option<MachinePlacement>, String> {
    let registry = env_value("FLEET_MACHINE_PLACEMENT_REGISTRY");
    let local_id = env_value("FLEET_MACHINE_ID");
    let (registry, local_id) = match (registry, local_id) {
        (None, None) => return Ok(None),
        (Some(registry), Some(local_id)) => (registry, local_id),
        _ => {
            return Err(
                "machine placement requires both FLEET_MACHINE_PLACEMENT_REGISTRY and FLEET_MACHINE_ID"
                    .to_string(),
            );
        }
    };
    let binary = env_value("FLEET_MACHINE_PLACEMENT_BIN")
        .unwrap_or_else(|| "fleet-machine-placement".to_string());
    let output = Command::new(binary)
        .arg(registry)
        .arg("--select")
        .arg("--json")
        .arg("--require")
        .arg("queue_worker")
        .output()
        .map_err(|e| format!("cannot run machine placement reader: {e}"))?;
    if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(format!("machine placement reader refused: {detail}"));
    }
    let result: Value = serde_json::from_slice(&output.stdout)
        .map_err(|e| format!("machine placement reader returned invalid JSON: {e}"))?;
    let selected = result
        .get("selected")
        .filter(|v| !v.is_null())
        .ok_or_else(|| {
            "machine placement reader found no eligible queue_worker node".to_string()
        })?;
    if selected.get("eligible").and_then(Value::as_bool) != Some(true) {
        return Err("machine placement reader selected an ineligible node".to_string());
    }
    let id = selected
        .get("id")
        .and_then(Value::as_str)
        .ok_or_else(|| "machine placement reader omitted the selected machine id".to_string())?;
    let view = selected
        .get("view")
        .and_then(Value::as_str)
        .ok_or_else(|| "machine placement reader omitted the selected health view".to_string())?;
    let tier = selected
        .get("tier")
        .and_then(Value::as_i64)
        .ok_or_else(|| "machine placement reader omitted the selected tier".to_string())?;
    Ok(Some(MachinePlacement {
        id: id.to_string(),
        view: view.to_string(),
        tier,
        local_id,
    }))
}

/// The current UTC calendar and clock components.
fn now_utc_components() -> (i64, u32, u32, u32, u32, u32) {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let days = seconds.div_euclid(86_400);
    let second_of_day = seconds.rem_euclid(86_400) as u32;
    // Howard Hinnant's civil-from-days algorithm.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = if month <= 2 { y + 1 } else { y };
    (
        year,
        month,
        d,
        second_of_day / 3_600,
        (second_of_day % 3_600) / 60,
        second_of_day % 60,
    )
}

/// Today's UTC date as `YYYY-MM-DD`, for the E1 exception id.
fn today_ymd() -> String {
    let (year, month, day, _, _, _) = now_utc_components();
    format!("{year:04}-{month:02}-{day:02}")
}

/// The UTC read time for an explicit B4 unavailable-quota record.
fn now_rfc3339() -> String {
    let (year, month, day, hour, minute, second) = now_utc_components();
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

/// Build the placement-record answers for a claimed task. The claim
/// is the placement (#8187), so every handoff records an E1
/// exception with the claiming lane's option; the task text names
/// the claimed item for the audit trail. A pool-drawn option may carry
/// an explicit B4 unavailable-read marker when no quota-current source
/// is configured and the runtime names the pool and reason.
pub fn placement_answers(
    task: &Value,
    worker: &str,
    lane: &str,
    option: &str,
    today: &str,
    machine: Option<&MachinePlacement>,
) -> Value {
    let id = task.get("id").and_then(|v| v.as_i64()).unwrap_or(0);
    let kind = task.get("kind").and_then(|v| v.as_str()).unwrap_or("task");
    let title = task.get("title").and_then(|v| v.as_str()).unwrap_or("");
    let mut answers = json!({
        "task": format!("claimed {kind} task {id} ({title}) by {worker}/{lane}"),
        "exception_id": format!("E1-{today}-8187"),
        "exception_option": option,
    });
    if let Some(machine) = machine {
        answers["machine"] = json!(machine.id);
        answers["machine_view"] = json!(format!("{}, tier {}", machine.view, machine.tier));
    }
    if option != "Muse" && env_value("FLEET_PLACEMENT_QUOTA_CURRENT").is_none() {
        if let (Some(pool), Some(_reason)) = (
            env_value("FLEET_PLACEMENT_B4_POOL_ID"),
            env_value("FLEET_PLACEMENT_B4_REASON"),
        ) {
            answers["pool_id"] = json!(pool);
            answers["pool_read_at"] = json!(now_rfc3339());
            answers["pool_read_unobtainable"] = json!(true);
        }
    }
    answers
}

static ANSWERS_SEQ: AtomicU64 = AtomicU64::new(0);

/// Emit the placement record for a freshly claimed task row.
/// Best-effort: returns always, never panics, never alters the claim.
pub fn emit_placement_record(
    row: &Value,
    worker: &str,
    lane: &str,
    machine: Option<&MachinePlacement>,
) {
    let Some(option) = lane_option(lane) else {
        return;
    };
    let Some(policy) = policy_path() else {
        return;
    };
    let answers = placement_answers(row, worker, lane, option, &today_ymd(), machine);
    let path = std::env::temp_dir().join(format!(
        "placement-answers-{}-{}.json",
        std::process::id(),
        ANSWERS_SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let body = serde_json::to_string(&answers).unwrap_or_else(|_| "{}".to_string());
    if std::fs::write(&path, body).is_err() {
        return;
    }
    let mut cmd = std::process::Command::new(record_bin());
    cmd.arg("--policy").arg(&policy).arg("--answers").arg(&path);
    if answers["pool_read_unobtainable"].as_bool() == Some(true) {
        let pool = answers["pool_id"].as_str().unwrap_or("unknown");
        let reason = env_value("FLEET_PLACEMENT_B4_REASON").unwrap_or_default();
        eprintln!("placement-record: B4 quota read unavailable for pool {pool}: {reason}");
    }
    // Optional quota wiring: the dispatcher log path passes the live
    // quota-current read through so pool-drawn options evaluate
    // against the B5 measurement gate instead of erroring.
    if let (Some(qc), Some(pool)) = (
        env_value("FLEET_PLACEMENT_QUOTA_CURRENT"),
        env_value("FLEET_PLACEMENT_POOL"),
    ) {
        cmd.arg("--quota-current").arg(qc).arg("--pool").arg(pool);
    }
    if let Some(hs) = env_value("FLEET_PLACEMENT_HARD_STOPS") {
        cmd.arg("--hard-stops").arg(hs);
    }
    let result = cmd.output();
    let _ = std::fs::remove_file(&path);
    match result {
        Ok(out) if out.status.success() => {
            let record = String::from_utf8_lossy(&out.stdout).trim().to_string();
            eprintln!("placement-record: {record}");
            if let Some(log) = env_value("FLEET_PLACEMENT_LOG") {
                let _ = (|| -> std::io::Result<()> {
                    let mut f = std::fs::OpenOptions::new()
                        .create(true)
                        .append(true)
                        .open(&log)?;
                    writeln!(f, "{record}")?;
                    Ok(())
                })();
            }
        }
        Ok(out) => {
            let code = out
                .status
                .code()
                .map(|c| c.to_string())
                .unwrap_or_else(|| "signal".to_string());
            let detail = String::from_utf8_lossy(&out.stderr).trim().to_string();
            eprintln!("placement-record: recorder exited {code}: {detail}");
        }
        Err(e) => {
            eprintln!("placement-record: recorder unavailable: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    // Env access is process-global (and unsafe on this toolchain),
    // so env-mutating tests serialize on this lock.
    static ENV_LOCK: Mutex<()> = Mutex::new(());

    fn set_env(name: &str, value: &str) {
        // SAFETY: held under ENV_LOCK; no other thread touches env.
        unsafe {
            std::env::set_var(name, value);
        }
    }

    fn remove_env(name: &str) {
        // SAFETY: held under ENV_LOCK; no other thread touches env.
        unsafe {
            std::env::remove_var(name);
        }
    }

    #[test]
    fn lane_option_names_the_claiming_lanes_option() {
        let _guard = ENV_LOCK.lock().unwrap();
        let previous = std::env::var("FLEET_PLACEMENT_OPTION").ok();
        remove_env("FLEET_PLACEMENT_OPTION");
        let inferred = [
            lane_option("oc-code-02"),
            lane_option("oc-anything"),
            lane_option("code-a"),
            lane_option("code-j"),
            lane_option("agent-next-23-local"),
            lane_option(""),
        ];
        if let Some(value) = previous {
            set_env("FLEET_PLACEMENT_OPTION", &value);
        }
        drop(_guard);

        // Oracle: the mapping function itself.
        assert_eq!(
            inferred,
            [
                Some("opencode-session"),
                Some("opencode-session"),
                Some("Muse"),
                Some("Muse"),
                None,
                None,
            ]
        );
    }

    #[test]
    fn explicit_option_records_machine_for_agent_next_lane() {
        let _guard = ENV_LOCK.lock().unwrap();
        let previous = std::env::var("FLEET_PLACEMENT_OPTION").ok();
        set_env("FLEET_PLACEMENT_OPTION", "aster-codex");
        let option = lane_option("agent-next-21-local");
        if let Some(value) = previous {
            set_env("FLEET_PLACEMENT_OPTION", &value);
        } else {
            remove_env("FLEET_PLACEMENT_OPTION");
        }

        drop(_guard);

        // Oracle: the configured option is the recorder's option, and the
        // placement answer carries the machine facts selected before claim.
        let option = option.expect("explicit Codex option should map this lane");
        let answers = placement_answers(
            &json!({"id": 21, "kind": "triage", "title": "machine claim"}),
            "agent-next-21-local",
            "agent-next-21-local",
            option,
            "2026-12-03",
            Some(&MachinePlacement {
                id: "amd-6".to_string(),
                view: "degraded".to_string(),
                tier: 2,
                local_id: "amd-6".to_string(),
            }),
        );
        assert_eq!(answers["exception_option"], json!("aster-codex"));
        assert_eq!(answers["machine"], json!("amd-6"));
        assert_eq!(answers["machine_view"], json!("degraded, tier 2"));
    }

    #[test]
    fn explicit_b4_reliance_records_codex_pool_and_machine() {
        let _guard = ENV_LOCK.lock().unwrap();
        let pool = std::env::var("FLEET_PLACEMENT_B4_POOL_ID").ok();
        let reason = std::env::var("FLEET_PLACEMENT_B4_REASON").ok();
        let quota = std::env::var("FLEET_PLACEMENT_QUOTA_CURRENT").ok();
        set_env("FLEET_PLACEMENT_B4_POOL_ID", "chatgpt-plan");
        set_env(
            "FLEET_PLACEMENT_B4_REASON",
            "quota-current has no monthly Codex observation",
        );
        remove_env("FLEET_PLACEMENT_QUOTA_CURRENT");

        let answers = placement_answers(
            &json!({"id": 21, "kind": "small_fix", "title": "machine claim"}),
            "agent-next-21-local",
            "agent-next-21-local",
            "aster-codex",
            "2026-12-03",
            Some(&MachinePlacement {
                id: "amd-6".to_string(),
                view: "degraded".to_string(),
                tier: 2,
                local_id: "amd-6".to_string(),
            }),
        );

        for (key, value) in [
            ("FLEET_PLACEMENT_B4_POOL_ID", pool),
            ("FLEET_PLACEMENT_B4_REASON", reason),
            ("FLEET_PLACEMENT_QUOTA_CURRENT", quota),
        ] {
            if let Some(value) = value {
                set_env(key, &value);
            } else {
                remove_env(key);
            }
        }

        drop(_guard);

        // Oracle: the placement record carries the exact Codex pool as an
        // explicit B4 reliance, along with the selected machine and tier.
        assert_eq!(answers["exception_option"], json!("aster-codex"));
        assert_eq!(answers["pool_id"], json!("chatgpt-plan"));
        assert_eq!(answers["pool_read_unobtainable"], json!(true));
        let read_at = answers["pool_read_at"].as_str().expect("B4 timestamp");
        assert_eq!(read_at.len(), 20);
        assert_eq!(&read_at[10..11], "T");
        assert!(read_at.ends_with('Z'));
        assert_eq!(answers["machine"], json!("amd-6"));
        assert_eq!(answers["machine_view"], json!("degraded, tier 2"));
    }

    #[test]
    fn configured_quota_source_suppresses_explicit_b4_reliance() {
        let _guard = ENV_LOCK.lock().unwrap();
        let pool = std::env::var("FLEET_PLACEMENT_B4_POOL_ID").ok();
        let reason = std::env::var("FLEET_PLACEMENT_B4_REASON").ok();
        let quota = std::env::var("FLEET_PLACEMENT_QUOTA_CURRENT").ok();
        set_env("FLEET_PLACEMENT_B4_POOL_ID", "chatgpt-plan");
        set_env("FLEET_PLACEMENT_B4_REASON", "test fallback");
        set_env("FLEET_PLACEMENT_QUOTA_CURRENT", "/quota-current.json");

        let answers = placement_answers(
            &json!({"id": 22, "kind": "triage", "title": "machine claim"}),
            "agent-next-21-local",
            "agent-next-21-local",
            "aster-codex",
            "2026-12-03",
            None,
        );

        for (key, value) in [
            ("FLEET_PLACEMENT_B4_POOL_ID", pool),
            ("FLEET_PLACEMENT_B4_REASON", reason),
            ("FLEET_PLACEMENT_QUOTA_CURRENT", quota),
        ] {
            if let Some(value) = value {
                set_env(key, &value);
            } else {
                remove_env(key);
            }
        }

        drop(_guard);

        // Oracle: a configured live quota source remains responsible for
        // B5; the explicit B4 path cannot silently override it.
        assert!(answers.get("pool_read_unobtainable").is_none());
        assert!(answers.get("pool_read_at").is_none());
    }

    #[test]
    fn invalid_explicit_option_suppresses_lane_prefix_inference() {
        let _guard = ENV_LOCK.lock().unwrap();
        let previous = std::env::var("FLEET_PLACEMENT_OPTION").ok();
        set_env("FLEET_PLACEMENT_OPTION", "unrecognized");
        let option = lane_option("oc-code-02");
        if let Some(value) = previous {
            set_env("FLEET_PLACEMENT_OPTION", &value);
        } else {
            remove_env("FLEET_PLACEMENT_OPTION");
        }

        drop(_guard);

        // Oracle: an explicit invalid declaration must not silently change
        // the lane's inferred placement option.
        assert_eq!(option, None);
    }

    #[test]
    fn placement_answers_record_the_8187_exception() {
        // Oracle: the answers JSON handed to placement-record.
        let task = json!({"id": 25572, "kind": "small_fix", "title": "Triage #4986"});
        let a = placement_answers(
            &task,
            "repo-worker-code",
            "oc-code-02",
            "opencode-session",
            "2026-11-27",
            None,
        );
        assert_eq!(a["exception_id"], json!("E1-2026-11-27-8187"));
        assert_eq!(a["exception_option"], json!("opencode-session"));
        assert_eq!(
            a["task"],
            json!("claimed small_fix task 25572 (Triage #4986) by repo-worker-code/oc-code-02")
        );
    }

    #[test]
    fn placement_answers_include_the_selected_machine() {
        // Oracle: the queue-worker placement record schema in §8.
        let answers = placement_answers(
            &json!({"id": 9, "kind": "triage", "title": "T"}),
            "repo-worker-code",
            "oc-code-02",
            "opencode-session",
            "2026-11-27",
            Some(&MachinePlacement {
                id: "amd-6".to_string(),
                view: "healthy".to_string(),
                tier: 1,
                local_id: "amd-6".to_string(),
            }),
        );
        assert_eq!(answers["machine"], json!("amd-6"));
        assert_eq!(answers["machine_view"], json!("healthy, tier 1"));
    }

    #[test]
    fn selected_machine_gate_only_serves_the_registry_choice() {
        // Oracle: selection is global and deterministic; only its selected
        // registry id may advance to the queue broker.
        let selected = MachinePlacement {
            id: "amd-6".to_string(),
            view: "healthy".to_string(),
            tier: 1,
            local_id: "amd-6".to_string(),
        };
        assert!(selected.is_local_machine());
        let other = MachinePlacement {
            local_id: "worker-2".to_string(),
            ..selected
        };
        assert!(!other.is_local_machine());
    }

    #[test]
    fn today_ymd_is_a_calendar_date() {
        // Oracle: SQLite's UTC calendar, independent of the civil-from-days
        // conversion above. Bracket the call in case UTC midnight intervenes.
        let db = rusqlite::Connection::open_in_memory().unwrap();
        let utc_date = || -> String {
            db.query_row("SELECT date('now')", [], |row| row.get(0))
                .unwrap()
        };
        let before = utc_date();
        let actual = today_ymd();
        let after = utc_date();
        assert!(actual == before || actual == after, "{actual}");
    }

    #[test]
    fn emit_without_policy_is_a_silent_no_op() {
        // Oracle: the log file stays absent.
        let _guard = ENV_LOCK.lock().unwrap();
        remove_env("FLEET_PLACEMENT_POLICY");
        let log = std::env::temp_dir().join(format!("placement-noop-{}.log", std::process::id()));
        let _ = std::fs::remove_file(&log);
        set_env("FLEET_PLACEMENT_LOG", log.to_str().unwrap());
        emit_placement_record(&json!({"id": 1}), "w", "oc-x", None);
        assert!(!log.exists());
        remove_env("FLEET_PLACEMENT_LOG");
    }

    #[test]
    fn machine_placement_reads_the_registry_selector_before_claiming() {
        // Oracle: the registry reader's selected machine and health tier.
        let _guard = ENV_LOCK.lock().unwrap();
        let dir = std::env::temp_dir().join(format!("machine-placement-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let fake = dir.join("fleet-machine-placement");
        let args_file = dir.join("args.txt");
        std::fs::write(
            &fake,
            format!(
                "#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}'\nprintf '%s\\n' '{{\"selected\":{{\"id\":\"amd-6\",\"view\":\"healthy\",\"tier\":1,\"eligible\":true}}}}'\n",
                args_file.display()
            ),
        )
        .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        set_env("FLEET_MACHINE_PLACEMENT_REGISTRY", "/registry.yaml");
        set_env("FLEET_MACHINE_ID", "amd-6");
        set_env("FLEET_MACHINE_PLACEMENT_BIN", fake.to_str().unwrap());
        let selected = machine_placement_for_claim().unwrap().unwrap();
        assert_eq!(selected.id, "amd-6");
        assert_eq!(selected.view, "healthy");
        assert_eq!(selected.tier, 1);
        assert!(selected.is_local_machine());
        let args = std::fs::read_to_string(&args_file).unwrap();
        assert_eq!(
            args.lines().collect::<Vec<_>>(),
            [
                "/registry.yaml",
                "--select",
                "--json",
                "--require",
                "queue_worker"
            ]
        );
        remove_env("FLEET_MACHINE_PLACEMENT_REGISTRY");
        remove_env("FLEET_MACHINE_ID");
        remove_env("FLEET_MACHINE_PLACEMENT_BIN");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn machine_placement_requires_registry_and_identity_as_a_pair() {
        let _guard = ENV_LOCK.lock().unwrap();
        remove_env("FLEET_MACHINE_PLACEMENT_REGISTRY");
        remove_env("FLEET_MACHINE_ID");
        remove_env("FLEET_MACHINE_PLACEMENT_BIN");
        assert!(machine_placement_for_claim().unwrap().is_none());

        set_env("FLEET_MACHINE_PLACEMENT_REGISTRY", "/registry.yaml");
        assert!(machine_placement_for_claim().is_err());
        remove_env("FLEET_MACHINE_PLACEMENT_REGISTRY");
    }

    #[test]
    fn emit_through_a_fake_binary_logs_the_record() {
        // Oracle: the appended log file.
        let _guard = ENV_LOCK.lock().unwrap();
        let dir = std::env::temp_dir().join(format!("placement-fake-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let fake = dir.join("placement-record");
        std::fs::write(
            &fake,
            "#!/bin/sh\necho '{\"option\":\"opencode-session\",\"rule\":\"exception\"}'\n",
        )
        .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let log = dir.join("records.log");
        set_env("FLEET_PLACEMENT_POLICY", "/nonexistent/policy.yaml");
        set_env("FLEET_PLACEMENT_RECORD_BIN", fake.to_str().unwrap());
        set_env("FLEET_PLACEMENT_LOG", log.to_str().unwrap());
        emit_placement_record(
            &json!({"id": 9, "kind": "triage", "title": "T"}),
            "repo-worker-code",
            "oc-code-02",
            None,
        );
        let logged = std::fs::read_to_string(&log).unwrap();
        assert!(logged.contains("\"rule\":\"exception\""), "{logged}");
        assert!(
            logged.contains("\"option\":\"opencode-session\""),
            "{logged}"
        );
        remove_env("FLEET_PLACEMENT_POLICY");
        remove_env("FLEET_PLACEMENT_RECORD_BIN");
        remove_env("FLEET_PLACEMENT_LOG");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn emit_with_missing_binary_never_fails_the_claim() {
        // Oracle: return (no panic) with nothing configured to observe.
        let _guard = ENV_LOCK.lock().unwrap();
        set_env("FLEET_PLACEMENT_POLICY", "/nonexistent/policy.yaml");
        set_env(
            "FLEET_PLACEMENT_RECORD_BIN",
            "/nonexistent/placement-record",
        );
        remove_env("FLEET_PLACEMENT_LOG");
        emit_placement_record(&json!({"id": 2}), "w", "code-a", None);
        remove_env("FLEET_PLACEMENT_POLICY");
        remove_env("FLEET_PLACEMENT_RECORD_BIN");
    }

    #[test]
    fn emit_for_an_unmapped_lane_is_a_no_op() {
        // Oracle: the log file stays absent.
        let _guard = ENV_LOCK.lock().unwrap();
        set_env("FLEET_PLACEMENT_POLICY", "/nonexistent/policy.yaml");
        let log =
            std::env::temp_dir().join(format!("placement-unmapped-{}.log", std::process::id()));
        let _ = std::fs::remove_file(&log);
        set_env("FLEET_PLACEMENT_LOG", log.to_str().unwrap());
        emit_placement_record(&json!({"id": 3}), "w", "agent-next-1", None);
        assert!(!log.exists());
        remove_env("FLEET_PLACEMENT_POLICY");
        remove_env("FLEET_PLACEMENT_LOG");
    }
}
