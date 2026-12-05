//! Tests for the `fleet gh` content throttle gate (code#18375).

use super::*;

use std::cell::Cell;
use std::rc::Rc;

fn args(words: &[&str]) -> Vec<String> {
    words.iter().map(|s| s.to_string()).collect()
}

/// A clock that starts at real time (so ledger rows written with the
/// wall clock fall inside its windows) and only moves when slept.
struct FakeClock {
    now: f64,
    sleeps: Vec<f64>,
}

impl FakeClock {
    fn new() -> Self {
        Self {
            now: SystemClock.now(),
            sleeps: Vec::new(),
        }
    }
}

impl Clock for FakeClock {
    fn now(&self) -> f64 {
        self.now
    }

    fn sleep(&mut self, seconds: f64) {
        self.sleeps.push(seconds);
        self.now += seconds;
    }
}

fn settings(tag: &str, mode: Option<Mode>, max_wait: f64) -> Settings {
    let nonce = format!(
        "{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    );
    let dir = std::env::temp_dir().join(format!("fleet-gh-throttle-test-{tag}-{nonce}"));
    std::fs::create_dir_all(&dir).expect("temp dir");
    Settings {
        state_path: dir.join("content-throttle.sqlite"),
        ledger_path: dir.join("content-ledger.sqlite"),
        job: "fleet-gh".to_string(),
        max_wait,
        mode,
    }
}

fn slot_rows(settings: &Settings) -> Vec<(String, String, Option<String>)> {
    let conn = open_state(&settings.state_path).expect("state");
    let mut stmt = conn
        .prepare("SELECT kind, state, detail FROM slots ORDER BY id")
        .expect("prepare");
    stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .expect("query")
        .map(|r| r.expect("row"))
        .collect()
}

/// The ledger rows this gate wrote (every job but the seeded
/// `other-lane`; the writer's job comes from `FLEET_JOB`).
fn ledger_rows(settings: &Settings) -> Vec<(String, String)> {
    let conn = gh_content_ledger::open_ledger(&settings.ledger_path).expect("ledger");
    let mut stmt = conn
        .prepare("SELECT kind, outcome FROM events WHERE job != 'other-lane' ORDER BY id")
        .expect("prepare");
    stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .expect("query")
        .map(|r| r.expect("row"))
        .collect()
}

fn fill_ledger(settings: &Settings, job: &str, count: usize, at: f64) {
    let conn = gh_content_ledger::open_ledger(&settings.ledger_path).expect("ledger");
    let ts = iso(at);
    for _ in 0..count {
        conn.execute(
            "INSERT INTO events(ts_utc, actor, job, repo, kind, outcome) \
             VALUES(?,'test',?,'o/r','issue_comment','created')",
            rusqlite::params![ts, job],
        )
        .expect("insert");
    }
}

fn comment() -> Vec<String> {
    args(&["issue", "comment", "5", "--repo", "o/r", "--body", "hi"])
}

#[test]
fn every_create_shape_is_gated_and_reads_are_not() {
    let gated = |words: &[&str]| target(&args(words));
    // The #18375 shapes keep their exact (repo, kind).
    assert_eq!(
        gated(&["issue", "comment", "5", "--repo", "o/r", "--body", "hi"]),
        Some(("o/r".to_string(), "issue_comment"))
    );
    assert_eq!(
        gated(&[
            "api",
            "-X",
            "POST",
            "repos/o/r/issues/5/comments",
            "-f",
            "body=hi"
        ]),
        Some(("o/r".to_string(), "issue_comment"))
    );
    // The #2227 remainder shapes: every other classified create.
    assert_eq!(
        gated(&["issue", "create", "--repo", "o/r", "--title", "t"]),
        Some(("o/r".to_string(), "issue"))
    );
    assert_eq!(
        gated(&["pr", "create", "--repo", "o/r", "--title", "t"]),
        Some(("o/r".to_string(), "pr"))
    );
    assert_eq!(
        gated(&["pr", "comment", "5", "--repo", "o/r", "--body", "x"]),
        Some(("o/r".to_string(), "pr_comment"))
    );
    assert_eq!(
        gated(&["pr", "review", "5", "--repo", "o/r", "--approve"]),
        Some(("o/r".to_string(), "review"))
    );
    assert_eq!(
        gated(&["release", "create", "v1", "--repo", "o/r"]),
        Some(("o/r".to_string(), "release"))
    );
    assert_eq!(
        gated(&["gist", "create", "f.txt"]),
        Some(("unknown".to_string(), "gist"))
    );
    // The api POST routes that create the same objects.
    assert_eq!(
        gated(&["api", "-X", "POST", "repos/o/r/issues", "-f", "title=t"]),
        Some(("o/r".to_string(), "issue"))
    );
    assert_eq!(
        gated(&["api", "-X", "POST", "repos/o/r/pulls", "-f", "title=t"]),
        Some(("o/r".to_string(), "pr"))
    );
    assert_eq!(
        gated(&["api", "-X", "POST", "repos/o/r/pulls/5/reviews"]),
        Some(("o/r".to_string(), "review"))
    );
    assert_eq!(
        gated(&["api", "-X", "POST", "repos/o/r/releases"]),
        Some(("o/r".to_string(), "release"))
    );
    assert_eq!(
        gated(&["api", "-X", "POST", "gists", "-f", "public=false"]),
        Some(("unknown".to_string(), "gist"))
    );
    // Reads and in-place POSTs stay ungated.
    assert_eq!(
        gated(&["api", "repos/o/r/issues/5/comments"]),
        None,
        "a GET read is not a create"
    );
    assert_eq!(
        gated(&["api", "-X", "POST", "repos/o/r/issues/5/labels"]),
        None,
        "an in-place POST is ledger-only"
    );
    assert_eq!(gated(&["issue", "view", "5"]), None);
    assert_eq!(
        gated(&["pr", "review", "5", "--repo", "o/r"]),
        None,
        "a bare interactive review files nothing"
    );
}

#[test]
fn the_slot_is_reserved_and_granted_before_the_request_and_released_after() {
    let s = settings("order", None, 1800.0);
    let mut clock = FakeClock::new();
    let seen = Rc::new(Cell::new(false));
    let seen_in_post = Rc::clone(&seen);
    let s_in_post = s.clone();
    let code = run_gated(&s, &mut clock, &comment(), move || {
        // The request runs only once the slot is granted and the
        // ledger row is reserved.
        let slots = slot_rows(&s_in_post);
        assert_eq!(slots.len(), 1);
        assert_eq!(slots[0].0, "issue_comment");
        assert_eq!(slots[0].1, "inflight");
        assert_eq!(
            ledger_rows(&s_in_post),
            vec![("issue_comment".to_string(), "reserved".to_string())]
        );
        seen_in_post.set(true);
        (0, None)
    })
    .expect("granted");
    assert_eq!(code, 0);
    assert!(seen.get(), "the request ran");
    let slots = slot_rows(&s);
    assert_eq!(slots[0].1, "done");
    assert_eq!(slots[0].2.as_deref(), Some("released: created"));
    assert_eq!(
        ledger_rows(&s),
        vec![("issue_comment".to_string(), "created".to_string())]
    );
    assert!(clock.sleeps.is_empty());
}

#[test]
fn a_failed_request_releases_its_slot_as_failed() {
    let s = settings("failed", None, 1800.0);
    let mut clock = FakeClock::new();
    let code = run_gated(&s, &mut clock, &comment(), || (1, None)).expect("granted");
    assert_eq!(code, 1);
    assert_eq!(slot_rows(&s)[0].2.as_deref(), Some("released: failed"));
    assert_eq!(
        ledger_rows(&s),
        vec![("issue_comment".to_string(), "failed".to_string())]
    );
}

#[test]
fn other_calls_pass_through_untouched() {
    let s = settings("passthrough", Some(Mode::Enforce), 0.0);
    let mut clock = FakeClock::new();
    let call = args(&["issue", "view", "5", "--repo", "o/r"]);
    let code = run_gated(&s, &mut clock, &call, || (3, None)).expect("ungated");
    assert_eq!(code, 3);
    assert!(!s.state_path.exists(), "no throttle state for a read");
}

#[test]
fn warn_mode_grants_at_once_and_logs_what_it_would_have_waited() {
    let s = settings("warn", None, 1800.0);
    let mut clock = FakeClock::new();
    run_gated(&s, &mut clock, &comment(), || (0, None)).expect("first");
    // A second comment in the same second would wait out the spacing.
    run_gated(&s, &mut clock, &comment(), || (0, None)).expect("second");
    assert!(clock.sleeps.is_empty(), "warn mode never sleeps");
    let log = std::fs::read_to_string(s.warn_log_path()).expect("warn log");
    let lines: Vec<serde_json::Value> = log
        .lines()
        .map(|l| serde_json::from_str(l).expect("json"))
        .collect();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0]["mode"], "warn");
    assert_eq!(lines[0]["kind"], "issue_comment");
    assert_eq!(lines[0]["repo"], "o/r");
    assert_eq!(lines[0]["binding_constraint"], "spacing");
    assert_eq!(lines[0]["would_wait_seconds"], 1.0);
    assert_eq!(lines[0]["priority"], false);
    assert_eq!(lines[0]["bulk"], false);
    let slots = slot_rows(&s);
    assert_eq!(slots.len(), 2);
    assert!(slots.iter().all(|(_, state, _)| state == "done"));
}

#[test]
fn enforce_mode_waits_out_the_spacing_before_the_request() {
    let s = settings("enforce", Some(Mode::Enforce), 1800.0);
    let mut clock = FakeClock::new();
    run_gated(&s, &mut clock, &comment(), || (0, None)).expect("first");
    run_gated(&s, &mut clock, &comment(), || (0, None)).expect("second");
    assert_eq!(clock.sleeps, vec![1.0]);
    assert!(!s.warn_log_path().exists());
}

#[test]
fn enforce_mode_refuses_past_the_max_wait_without_sending() {
    let s = settings("refuse", Some(Mode::Enforce), 0.0);
    let mut clock = FakeClock::new();
    // Another lane has used the account's whole non-reserved hour.
    fill_ledger(
        &s,
        "other-lane",
        PER_HOUR - BREAKAGE_RESERVE_PER_HOUR,
        clock.now,
    );
    let sent = Rc::new(Cell::new(false));
    let sent_in_post = Rc::clone(&sent);
    let refusal = run_gated(&s, &mut clock, &comment(), move || {
        sent_in_post.set(true);
        (0, None)
    })
    .expect_err("refused");
    assert_eq!(refusal.exit_code(), EXIT_REFUSED);
    match &refusal {
        Refusal::Refused { constraint, wait } => {
            assert_eq!(constraint, "account_hour_reserve");
            assert!(*wait > 3000.0, "an hour-window wait, got {wait}");
        }
        other => panic!("unexpected refusal {other:?}"),
    }
    assert!(refusal.to_string().contains("nothing was filed"));
    assert!(!sent.get(), "nothing was sent to GitHub");
    assert!(ledger_rows(&s).is_empty(), "no ledger row");
    let slots = slot_rows(&s);
    assert_eq!(slots[0].1, "done");
    assert_eq!(slots[0].2.as_deref(), Some("not granted"));
}

#[test]
fn an_open_circuit_refuses_in_warn_mode_too() {
    let s = settings("circuit", None, 1800.0);
    let mut clock = FakeClock::new();
    {
        let conn = open_state(&s.state_path).expect("state");
        init_meta(&conn, clock.now).expect("meta");
        meta_set(&conn, "circuit_open_until", &store_f64(clock.now + 600.0)).expect("set");
        meta_set(&conn, "consecutive_failures", "5").expect("set");
    }
    let sent = Rc::new(Cell::new(false));
    let sent_in_post = Rc::clone(&sent);
    let refusal = run_gated(&s, &mut clock, &comment(), move || {
        sent_in_post.set(true);
        (0, None)
    })
    .expect_err("circuit open");
    assert_eq!(refusal.exit_code(), EXIT_CIRCUIT_OPEN);
    assert!(refusal.to_string().contains("after 5 consecutive"));
    assert!(!sent.get());
    assert!(slot_rows(&s).is_empty(), "no slot is taken");

    // Once the stop is served, the breaker resets and grants.
    clock.now += 601.0;
    run_gated(&s, &mut clock, &comment(), || (0, None)).expect("granted after the stop");
    let conn = open_state(&s.state_path).expect("state");
    assert_eq!(
        meta_get(&conn, "circuit_open_until")
            .expect("get")
            .as_deref(),
        Some("0")
    );
}

#[test]
fn a_fresh_state_file_starts_in_warn_with_the_reference_meta() {
    let s = settings("meta", None, 1800.0);
    let mut clock = FakeClock::new();
    run_gated(&s, &mut clock, &comment(), || (0, None)).expect("granted");
    let conn = open_state(&s.state_path).expect("state");
    assert_eq!(
        meta_get(&conn, "mode").expect("get").as_deref(),
        Some("warn")
    );
    assert!(meta_get(&conn, "warn_since").expect("get").is_some());
    let last = meta_get(&conn, "last_grant_epoch")
        .expect("get")
        .expect("set");
    assert!(last.contains('.'), "stored as a Python float: {last}");
    assert_eq!(mode(&conn, &s), Mode::Warn);
}

#[test]
fn the_stored_mode_applies_without_an_override() {
    let s = settings("stored-mode", None, 1800.0);
    let mut clock = FakeClock::new();
    {
        let conn = open_state(&s.state_path).expect("state");
        init_meta(&conn, clock.now).expect("meta");
        meta_set(&conn, "mode", "enforce").expect("set");
    }
    run_gated(&s, &mut clock, &comment(), || (0, None)).expect("first");
    run_gated(&s, &mut clock, &comment(), || (0, None)).expect("second");
    assert_eq!(clock.sleeps, vec![1.0], "the stored enforce mode waits");
}

#[test]
fn a_dropped_slot_is_released_as_failed() {
    let s = settings("drop", None, 1800.0);
    let mut clock = FakeClock::new();
    let slot = gate_with(&s, &mut clock, &comment())
        .expect("granted")
        .expect("a comment");
    drop(slot);
    assert_eq!(slot_rows(&s)[0].2.as_deref(), Some("released: failed"));
}

#[test]
fn a_create_takes_a_slot_of_its_own_kind() {
    let s = settings("create-kind", None, 1800.0);
    let mut clock = FakeClock::new();
    let create = args(&["issue", "create", "--repo", "o/r", "--title", "t"]);
    let code = run_gated(&s, &mut clock, &create, || (0, None)).expect("granted");
    assert_eq!(code, 0);
    let slots = slot_rows(&s);
    assert_eq!(slots[0].0, "issue");
    assert_eq!(slots[0].2.as_deref(), Some("released: created"));
    assert_eq!(
        ledger_rows(&s),
        vec![("issue".to_string(), "created".to_string())]
    );
}

fn meta_value(settings: &Settings, key: &str) -> Option<String> {
    let conn = open_state(&settings.state_path).expect("state");
    meta_get(&conn, key).expect("get")
}

#[test]
fn five_rate_limited_outcomes_open_the_circuit_and_alert() {
    let s = settings("breaker", None, 1800.0);
    let mut clock = FakeClock::new();
    for i in 1..BREAKER_FAILURES {
        let opened = record_outcome(&s, "rate_limited", clock.now).expect("record");
        assert_eq!(opened, None, "failure {i} must not open the circuit");
        assert_eq!(
            meta_value(&s, "consecutive_failures").as_deref(),
            Some(i.to_string().as_str())
        );
    }
    let (failures, open_until) = record_outcome(&s, "rate_limited", clock.now)
        .expect("record")
        .expect("the fifth failure opens the circuit");
    assert_eq!(failures, BREAKER_FAILURES);
    assert_eq!(open_until, clock.now + BREAKER_OPEN_SECONDS);
    // The reference's alert record landed beside the state file.
    let alerts = std::fs::read_to_string(s.alerts_log_path()).expect("alerts log");
    let lines: Vec<serde_json::Value> = alerts
        .lines()
        .map(|l| serde_json::from_str(l).expect("json"))
        .collect();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0]["event"], "circuit_open");
    assert_eq!(lines[0]["failures"], BREAKER_FAILURES);
    // And the open circuit now refuses a gated create in warn mode.
    let refusal = run_gated(&s, &mut clock, &comment(), || (0, None))
        .expect_err("circuit open");
    assert_eq!(refusal.exit_code(), EXIT_CIRCUIT_OPEN);
}

#[test]
fn a_created_outcome_resets_the_failure_count() {
    let s = settings("breaker-reset", None, 1800.0);
    let mut clock = FakeClock::new();
    for _ in 0..3 {
        record_outcome(&s, "rate_limited", clock.now).expect("record");
    }
    assert_eq!(
        meta_value(&s, "consecutive_failures").as_deref(),
        Some("3")
    );
    record_outcome(&s, "created", clock.now).expect("record");
    assert_eq!(
        meta_value(&s, "consecutive_failures").as_deref(),
        Some("0")
    );
    // A plain failure records nothing in the breaker.
    record_outcome(&s, "failed", clock.now).expect("record");
    assert_eq!(
        meta_value(&s, "consecutive_failures").as_deref(),
        Some("0")
    );
    assert!(!s.alerts_log_path().exists());
}

#[test]
fn an_unwritable_state_path_refuses_as_infra() {
    let mut s = settings("infra", None, 1800.0);
    let blocker = s.state_path.parent().expect("dir").join("not-a-dir");
    std::fs::write(&blocker, b"x").expect("file");
    s.state_path = blocker.join("content-throttle.sqlite");
    let mut clock = FakeClock::new();
    let refusal =
        run_gated(&s, &mut clock, &comment(), || panic!("no request")).expect_err("infra");
    assert_eq!(refusal.exit_code(), EXIT_INFRA);
}
