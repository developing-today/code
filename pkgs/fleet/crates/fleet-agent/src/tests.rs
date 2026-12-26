//! Tests for the agent domain and `fleet shell`.
//!
//! Oracles:
//!
//! * the intake ladder's contract is the design's four rungs in order;
//!   each test scripts what the legs answer and states the rung that
//!   must win, by hand;
//! * the shortlist's order is the intake total order, "lowest rank,
//!   then lowest issue number (oldest)": the property test checks it
//!   against a sort of the same entries;
//! * shell quoting is checked against `/bin/sh` itself: a quoted word,
//!   echoed back by a real shell, must equal the original.
//!
//! No test touches the network, the real bridge, the queue or `gh`:
//! every sub-invocation goes through [`Fake`], and a call no test
//! scripted answers exit 127 so an unplanned call cannot pass quietly.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use proptest::prelude::*;
use serde_json::{Value, json};

use crate::shell::{self, Options, Target};
use crate::shortlist::{self, Entry, Shortlist};
use crate::{
    AgentError, EXIT_DOWN, EXIT_NO_WORK, EXIT_OK, Out, USAGE, USAGE_FOOTER, World, argv, execute,
    verb_usage,
};

static NEXT_DIR: AtomicU32 = AtomicU32::new(0);

struct Fake {
    /// (needle, answers): the first rule whose needle occurs in the
    /// joined command answers; a rule's last answer repeats.
    rules: RefCell<Vec<(String, Vec<Out>)>>,
    calls: RefCell<Vec<String>>,
    attached: RefCell<Vec<String>>,
    env: RefCell<HashMap<String, String>>,
    mcp_exchange_answer: RefCell<Option<Out>>,
    mcp_exchange_calls: RefCell<Vec<(String, Value)>>,
    now: Cell<u64>,
    dir: PathBuf,
}

impl Fake {
    fn new() -> Fake {
        let dir = std::env::temp_dir().join(format!(
            "fleet-agent-test-{}-{}",
            std::process::id(),
            NEXT_DIR.fetch_add(1, Ordering::SeqCst)
        ));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let fake = Fake {
            rules: RefCell::new(Vec::new()),
            calls: RefCell::new(Vec::new()),
            attached: RefCell::new(Vec::new()),
            env: RefCell::new(HashMap::new()),
            mcp_exchange_answer: RefCell::new(None),
            mcp_exchange_calls: RefCell::new(Vec::new()),
            now: Cell::new(1_800_000_000),
            dir,
        };
        fake.set_env("FLEET_SHORTLIST", fake.shortlist_path().to_str().unwrap());
        fake.set_env("FLEET_AGENT_PROFILE", fake.profile_path().to_str().unwrap());
        fake
    }
    fn on_mcp_exchange(&self, answer: Out) -> &Fake {
        *self.mcp_exchange_answer.borrow_mut() = Some(answer);
        self
    }
    fn mcp_exchange_calls(&self) -> Vec<(String, Value)> {
        self.mcp_exchange_calls.borrow().clone()
    }
    fn shortlist_path(&self) -> PathBuf {
        self.dir.join("shortlist.json")
    }
    fn profile_path(&self) -> PathBuf {
        self.dir.join("agent.json")
    }
    fn set_env(&self, key: &str, value: &str) {
        self.env
            .borrow_mut()
            .insert(key.to_string(), value.to_string());
    }
    fn on(&self, needle: &str, answers: Vec<Out>) -> &Fake {
        self.rules.borrow_mut().push((needle.to_string(), answers));
        self
    }
    fn answer(&self, command: String) -> Out {
        self.calls.borrow_mut().push(command.clone());
        let mut rules = self.rules.borrow_mut();
        for (needle, answers) in rules.iter_mut() {
            if command.contains(needle.as_str()) {
                return if answers.len() > 1 {
                    answers.remove(0)
                } else {
                    answers[0].clone()
                };
            }
        }
        Out {
            code: 127,
            stdout: String::new(),
            stderr: format!("not scripted: {command}"),
        }
    }
    fn calls(&self) -> Vec<String> {
        self.calls.borrow().clone()
    }
    fn called(&self, needle: &str) -> bool {
        self.calls().iter().any(|c| c.contains(needle))
    }
    fn seed(&self, entries: Vec<Entry>) {
        shortlist::update(&self.shortlist_path(), self.now.get(), |list| {
            list.entries = entries;
        })
        .expect("seed the shortlist");
    }
}

impl Drop for Fake {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl World for Fake {
    fn fleet(&self, args: &[String]) -> Out {
        self.answer(format!("fleet {}", args.join(" ")))
    }
    fn program(&self, program: &str, args: &[String]) -> Out {
        self.answer(format!("{program} {}", args.join(" ")))
    }
    fn attach(&self, program: &str, args: &[String]) -> i32 {
        self.attached
            .borrow_mut()
            .push(format!("{program} {}", args.join(" ")));
        0
    }
    fn env(&self, key: &str) -> Option<String> {
        self.env.borrow().get(key).cloned()
    }
    fn now(&self) -> u64 {
        self.now.get()
    }
    fn home(&self) -> Option<PathBuf> {
        Some(self.dir.clone())
    }
    fn mcp_bootstrap_exchange(&self, url: &str, body: &Value) -> Out {
        self.mcp_exchange_calls
            .borrow_mut()
            .push((url.to_string(), body.clone()));
        self.mcp_exchange_answer
            .borrow()
            .clone()
            .unwrap_or_else(|| Out {
                code: 127,
                stdout: String::new(),
                stderr: format!("not scripted: mcp_bootstrap_exchange {url}"),
            })
    }
}

fn ok(body: Value) -> Out {
    Out {
        code: 0,
        stdout: body.to_string(),
        stderr: String::new(),
    }
}

fn fail(code: i32, stderr: &str) -> Out {
    Out {
        code,
        stdout: String::new(),
        stderr: stderr.to_string(),
    }
}

fn entry(issue: u64, rank: u64, added_at: u64) -> Entry {
    Entry {
        repo: "developing-today/code".to_string(),
        issue,
        title: format!("issue {issue}"),
        rank,
        why: "test".to_string(),
        labels: Vec::new(),
        added_by: "seed".to_string(),
        added_at,
    }
}

fn issue(number: u64, labels: &[&str]) -> Value {
    json!({
        "number": number,
        "title": format!("issue {number}"),
        "labels": labels.iter().map(|l| json!({"name": l})).collect::<Vec<_>>(),
    })
}

fn run(fake: &Fake, words: &[&str]) -> (Value, i32) {
    execute(fake, &argv(words)).expect("verb runs")
}

fn rung_results(out: &Value) -> Vec<(String, String)> {
    out["tried"]
        .as_array()
        .expect("tried is a list")
        .iter()
        .map(|t| {
            (
                t["rung"].as_str().unwrap().to_string(),
                t["result"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

const INBOX: &str = "fleet bridge inbox";
const CLAIM: &str = "fleet queue claim";
const EMPTY_INBOX: &str = r#"{"messages":[],"next_since_id":0}"#;

fn empty_inbox() -> Out {
    Out {
        code: 0,
        stdout: EMPTY_INBOX.to_string(),
        stderr: String::new(),
    }
}

fn no_claim() -> Out {
    Out {
        code: 5,
        stdout: r#"{"task":null}"#.to_string(),
        stderr: String::new(),
    }
}

// ---- the intake ladder ----

#[test]
fn a_pushed_command_wins_and_the_queue_is_never_asked() {
    let fake = Fake::new();
    fake.on(
        INBOX,
        vec![ok(
            json!({"messages": [{"id": 77, "kind": "command", "body": "rebase PR 12345 on main"}],
                       "next_since_id": 77}),
        )],
    );
    let (out, code) = run(&fake, &["next", "--agent", "muse-3"]);
    assert_eq!(code, EXIT_OK);
    assert_eq!(out["rung"], "push");
    assert_eq!(out["task"]["command_id"], 77);
    assert_eq!(out["task"]["instructions"], "rebase PR 12345 on main");
    // The answer names how to close the loop, with this command's id.
    assert!(out["then"][0].as_str().unwrap().contains("--reply-to 77"));
    // --take with --limit 1: one command is marked read, never a batch.
    assert!(fake.called("fleet bridge inbox --agent muse-3 --commands --take --limit 1"));
    assert!(
        !fake.called(CLAIM),
        "a pushed task must not also claim: {:?}",
        fake.calls()
    );
}

#[test]
fn an_empty_mailbox_falls_to_a_queue_claim() {
    let fake = Fake::new();
    fake.on(INBOX, vec![empty_inbox()]).on(
        CLAIM,
        vec![ok(
            json!({"id": 10811, "queue": "fleet", "status": "claimed",
                       "title": "Add claim tests (#5486)"}),
        )],
    );
    let (out, code) = run(
        &fake,
        &[
            "next",
            "--agent",
            "oc-go-1",
            "--lane",
            "go",
            "--platform",
            "opencode",
            "--remaining-budget-minutes",
            "90",
        ],
    );
    assert_eq!(code, EXIT_OK);
    assert_eq!(out["rung"], "queue");
    assert_eq!(out["task"]["queue_task_id"], 10811);
    assert_eq!(
        rung_results(&out),
        vec![("push".to_string(), "empty".to_string())]
    );
    // For an unrecognized custom lane, the agent remains the fallback
    // worker; the lane and the claimer's own flags are also preserved.
    assert!(fake.called(
        "fleet queue claim --worker oc-go-1 --lane go --lease-seconds 14400 --platform opencode --remaining-budget-minutes 90"
    ));
}

#[test]
fn a_queue_claim_carries_the_claimers_model_leaf_when_given() {
    let fake = Fake::new();
    fake.on(INBOX, vec![empty_inbox()]).on(
        CLAIM,
        vec![ok(
            json!({"id": 10813, "queue": "fleet", "status": "claimed",
                       "title": "Next task"}),
        )],
    );
    let (out, code) = run(
        &fake,
        &[
            "next",
            "--agent",
            "oc-go-1",
            "--lane",
            "go",
            "--model-provider",
            "_openai.main",
            "--model-id",
            "gpt-6-luna",
            "--model-variant",
            "high",
        ],
    );
    assert_eq!(code, EXIT_OK);
    assert_eq!(out["rung"], "queue");
    assert_eq!(out["task"]["queue_task_id"], 10813);
    // The claim stamps the claimer's own serving leaf, so the
    // meta-reviewer's per-model tables can grade it (#1340, #1334).
    assert!(fake.called(
        "fleet queue claim --worker oc-go-1 --lane go --lease-seconds 14400 --model-provider _openai.main --model-id gpt-6-luna --model-variant high"
    ));
}

/// Seed a saved profile carrying a model stamp, as an enrolment
/// with --model-* flags writes it (#4919).
fn seed_stamped_profile(fake: &Fake) {
    std::fs::write(
        fake.profile_path(),
        json!({
            "name": "felix",
            "kind": "muse",
            "groups": ["muse"],
            "enrolled_at": 1,
            "model": {"provider": "muse-lane", "id": "muse-lane", "variant": "high"},
        })
        .to_string(),
    )
    .expect("seed the profile");
}

#[test]
fn next_stamps_the_claim_from_the_profile_when_no_model_flags_are_given() {
    // Oracle (#4919): the effort producer is the profile stamp. A
    // lane enrolled with a stamp claims WITH it — variant included —
    // without repeating --model-* on the run, so the broker writes
    // claim_variant and the completion derive has an effort to
    // propagate. Before this, such a claim went out unstamped.
    let fake = Fake::new();
    seed_stamped_profile(&fake);
    fake.on(INBOX, vec![empty_inbox()]).on(
        CLAIM,
        vec![ok(
            json!({"id": 10814, "queue": "fleet", "status": "claimed",
                       "title": "Next task"}),
        )],
    );
    let (out, code) = run(&fake, &["next", "--agent", "felix", "--lane", "felix"]);
    assert_eq!(code, EXIT_OK);
    assert_eq!(out["rung"], "queue");
    assert!(fake.called(
        "fleet queue claim --worker felix --lane felix --lease-seconds 14400 --model-provider muse-lane --model-id muse-lane --model-variant high"
    ));
}

#[test]
fn nexts_explicit_model_flags_override_the_profile_stamp() {
    // Oracle (#4919): an explicit stamp is the caller's own and
    // wins whole — the profile stamp must not leak into a claim
    // whose caller named a different leaf.
    let fake = Fake::new();
    seed_stamped_profile(&fake);
    fake.on(INBOX, vec![empty_inbox()]).on(
        CLAIM,
        vec![ok(
            json!({"id": 10815, "queue": "fleet", "status": "claimed",
                       "title": "Next task"}),
        )],
    );
    let (out, code) = run(
        &fake,
        &[
            "next",
            "--agent",
            "felix",
            "--lane",
            "felix",
            "--model-provider",
            "_openai.main",
            "--model-id",
            "gpt-6-luna",
            "--model-variant",
            "medium",
        ],
    );
    assert_eq!(code, EXIT_OK);
    assert_eq!(out["rung"], "queue");
    assert!(fake.called(
        "fleet queue claim --worker felix --lane felix --lease-seconds 14400 --model-provider _openai.main --model-id gpt-6-luna --model-variant medium"
    ));
    assert!(
        !fake.called("--model-id muse-lane"),
        "the profile stamp must not ride an explicitly stamped claim"
    );
}

#[test]
fn next_uses_the_registered_worker_for_a_known_lane() {
    // Oracle (#6853): the broker's canonical lane registry binds
    // these lane/worker pairs, and claim/complete must preserve them.
    for (lane, worker) in [
        ("code-i", "repo-worker-code"),
        ("code-a", "repo-worker-code"),
        ("code-b", "repo-worker-code"),
        ("code-g", "repo-worker-code"),
        ("opencode-a", "repo-worker-opencode"),
        ("opencode-b", "repo-worker-opencode"),
        ("openchamber-a", "repo-worker-openchamber"),
        ("openchamber-b", "repo-worker-openchamber"),
        ("nix-a", "repo-worker-nix"),
        ("nix-b", "repo-worker-nix"),
        ("not-code-a", "repo-worker-nix"),
        ("not-code-b", "repo-worker-opencode"),
        ("not-code-c", "repo-worker-code"),
        ("not-code-d", "repo-worker-openchamber"),
        ("not-code-e", "repo-worker-opencode"),
        ("not-code-f", "repo-worker-code"),
        ("not-code-g", "repo-worker-nix"),
        // The `oc-*` scheduled lanes bind to the same worker as the
        // bare family (#13073): a numeric suffix resolves by family,
        // a letter suffix exactly like the bare lane.
        ("oc-code-01", "repo-worker-code"),
        ("oc-code-02", "repo-worker-code"),
        ("oc-code-04", "repo-worker-code"),
        ("oc-code-08", "repo-worker-code"),
        ("oc-opencode-01", "repo-worker-opencode"),
        ("oc-openchamber-01", "repo-worker-openchamber"),
        ("oc-nix-01", "repo-worker-nix"),
        ("oc-not-code-01", "repo-worker-code"),
        ("oc-not-code-a", "repo-worker-nix"),
    ] {
        let fake = Fake::new();
        fake.on(INBOX, vec![empty_inbox()]).on(
            CLAIM,
            vec![ok(
                json!({"id": 10814, "queue": "fleet", "status": "claimed"}),
            )],
        );
        let (out, code) = run(&fake, &["next", "--agent", "code-i", "--lane", lane]);
        assert_eq!(code, EXIT_OK, "lane {lane}");
        assert_eq!(out["rung"], "queue", "lane {lane}");
        assert!(
            fake.called(&format!(
                "fleet queue claim --worker {worker} --lane {lane} --lease-seconds 14400"
            )),
            "lane {lane} must be claimed by {worker}: {:?}",
            fake.calls()
        );
        assert!(
            out["then"][0]
                .as_str()
                .unwrap()
                .contains(&format!("--worker {worker}"))
        );
        assert!(
            out["then"][1]
                .as_str()
                .unwrap()
                .contains(&format!("--worker {worker}"))
        );
    }
}

#[test]
fn next_keeps_the_agent_as_worker_for_an_unknown_oc_lane() {
    // An `oc-` prefix alone does not register a lane: an unknown
    // family under it still falls back to the agent name as worker,
    // so the broker's ownership check keeps its say (#13073).
    let fake = Fake::new();
    fake.on(INBOX, vec![empty_inbox()]).on(
        CLAIM,
        vec![ok(
            json!({"id": 10815, "queue": "fleet", "status": "claimed"}),
        )],
    );
    let (out, code) = run(
        &fake,
        &["next", "--agent", "oc-bogus-02", "--lane", "oc-bogus-02"],
    );
    assert_eq!(code, EXIT_OK);
    assert_eq!(out["rung"], "queue");
    assert!(
        fake.called(
            "fleet queue claim --worker oc-bogus-02 --lane oc-bogus-02 --lease-seconds 14400"
        )
    );
}

#[test]
fn a_queue_claim_carries_the_agent_lease_and_the_handout_names_it() {
    // Oracle (#12618): a claim taken by `next` asks the queue for the
    // agent-work lease explicitly — 14400 seconds, never the queue's
    // 2700-second default, which lapsed mid-task and evaporated the
    // claim — and the task handed to the worker names that lease, so
    // the completion deadline is visible instead of silent.
    let fake = Fake::new();
    fake.on(INBOX, vec![empty_inbox()]).on(
        CLAIM,
        vec![ok(
            json!({"id": 10813, "queue": "fleet", "status": "claimed", "title": "Lease task"}),
        )],
    );
    let (out, code) = run(&fake, &["next", "--agent", "archer"]);
    assert_eq!(code, EXIT_OK);
    assert_eq!(out["rung"], "queue");
    let lane = crate::next::default_lane("archer");
    assert!(
        fake.called(&format!(
            "fleet queue claim --worker archer --lane {lane} --lease-seconds 14400"
        )),
        "the claim argv must carry the agent lease: {:?}",
        fake.calls()
    );
    assert_eq!(out["task"]["lease_seconds"], 14_400);
    assert!(
        out["task"]["instructions"]
            .as_str()
            .unwrap()
            .contains("14400 seconds"),
        "the hand-out must name the lease: {}",
        out["task"]["instructions"]
    );
}

#[test]
fn standalone_agent_gets_a_queue_compatible_unfiltered_default_lane() {
    let fake = Fake::new();
    fake.on(INBOX, vec![empty_inbox()]).on(
        CLAIM,
        vec![ok(
            json!({"id": 10812, "queue": "fleet", "status": "claimed", "title": "Next task"}),
        )],
    );
    let (out, code) = run(&fake, &["next", "--agent", "shed"]);
    assert_eq!(code, EXIT_OK);
    assert_eq!(out["rung"], "queue");
    assert!(fake.called("fleet queue claim --worker shed --lane any-shed"));
    assert!(out["then"][0].as_str().unwrap().contains("--lane any-shed"));
    assert!(out["then"][1].as_str().unwrap().contains("--lane any-shed"));
}

#[test]
fn a_known_lane_agent_name_keeps_its_lane_identity() {
    assert_eq!(crate::next::default_lane("code-b"), "code-b");
    let muse_three = crate::next::default_lane("muse-3");
    let muse_four = crate::next::default_lane("muse-4");
    assert!(muse_three.starts_with("any-muse"));
    assert!(muse_four.starts_with("any-muse"));
    assert_ne!(muse_three, muse_four);
    assert_eq!(muse_three, crate::next::default_lane("muse-3"));
    assert!(crate::next::default_lane("oc-go-1").starts_with("any-ocgo"));
}

#[test]
fn legs_that_are_down_are_named_and_the_shortlist_answers() {
    let fake = Fake::new();
    fake.on(
        INBOX,
        vec![fail(3, "GET to the bridge failed: connection refused")],
    )
    .on(CLAIM, vec![fail(3, "queue broker unreachable")]);
    // Four entries is above the low-water mark of three: a take, not a refill.
    fake.seed(vec![
        entry(900, 5, 10),
        entry(557, 2, 20),
        entry(805, 2, 15),
        entry(1062, 3, 5),
    ]);
    let (out, code) = run(&fake, &["next", "--agent", "muse-3"]);
    assert_eq!(code, EXIT_OK);
    assert_eq!(out["rung"], "shortlist");
    // The intake total order (#16863): lowest rank first (2), then the
    // lowest issue number of the two rank-2 entries (#557) — added_at
    // no longer breaks the tie, so the paths cannot disagree.
    assert_eq!(out["task"]["issue"], 557);
    let tried = rung_results(&out);
    assert_eq!(
        tried,
        vec![
            ("push".to_string(), "down".to_string()),
            ("queue".to_string(), "down".to_string())
        ]
    );
    assert!(
        out["tried"][0]["why"]
            .as_str()
            .unwrap()
            .contains("connection refused")
    );
    // The taken entry is gone from the file and remembered as handed out.
    let list = shortlist::load(&fake.shortlist_path()).unwrap();
    assert_eq!(list.entries.len(), 3);
    assert!(list.recently_handed("developing-today/code", 557));
}

#[test]
fn a_lane_verdict_from_the_broker_is_a_rejected_rung_not_a_down_one() {
    // #6853, criterion 2: the claim reached the broker and the broker
    // refused this lane. The answer is scripted in the queue verb's
    // fallback-switch spelling — exit 6, the verdict in the envelope's
    // error field and repeated in the stderr wrapper — which is how
    // the live recurrence arrived. The rung must read "rejected", not
    // "down": the broker is healthy and answering.
    let fake = Fake::new();
    fake.on(INBOX, vec![empty_inbox()]).on(
        CLAIM,
        vec![Out {
            code: 6,
            stdout: json!({
                "ok": false,
                "fallback": true,
                "switch_to": "github-fallback",
                "verb": "/claim",
                "broker_exit": 4,
                "error": "claim_repo_task: lane code-h belongs to worker repo-worker-nix, not repo-worker-code",
            })
            .to_string(),
            stderr: "repo-queue: primary queue store failed on /claim (exit 4): claim_repo_task: lane code-h belongs to worker repo-worker-nix, not repo-worker-code;          switching this work to the GitHub fallback".to_string(),
        }],
    );
    // Four entries is above the low-water mark of three: a take, not a refill.
    fake.seed(vec![
        entry(900, 5, 10),
        entry(557, 2, 20),
        entry(805, 2, 15),
        entry(1062, 3, 5),
    ]);
    let (out, code) = run(&fake, &["next", "--agent", "code-h"]);
    assert_eq!(code, EXIT_OK);
    assert_eq!(out["rung"], "shortlist");
    let tried = rung_results(&out);
    assert_eq!(
        tried,
        vec![
            ("push".to_string(), "empty".to_string()),
            ("queue".to_string(), "rejected".to_string())
        ]
    );
    let why = out["tried"][1]["why"].as_str().unwrap();
    assert!(
        why.contains("lane code-h belongs to worker repo-worker-nix"),
        "{why}"
    );
    // The wrapper's own sentence is not part of the verdict.
    assert!(!why.contains("switching"), "{why}");
}

#[test]
fn a_lane_verdict_on_the_plain_error_path_is_also_rejected() {
    // With the fallback switch off, the same verdict arrives as a
    // plain error: the broker's exit code, the message on stderr, no
    // envelope. The classification must not depend on the spelling.
    let fake = Fake::new();
    fake.on(INBOX, vec![empty_inbox()]).on(
        CLAIM,
        vec![fail(4, "claim_repo_task: lane code-h is disabled")],
    );
    fake.seed(vec![
        entry(900, 5, 10),
        entry(557, 2, 20),
        entry(805, 2, 15),
        entry(1062, 3, 5),
    ]);
    let (out, code) = run(&fake, &["next", "--agent", "code-h"]);
    assert_eq!(code, EXIT_OK);
    assert_eq!(out["rung"], "shortlist");
    let tried = rung_results(&out);
    assert_eq!(
        tried,
        vec![
            ("push".to_string(), "empty".to_string()),
            ("queue".to_string(), "rejected".to_string())
        ]
    );
    assert!(
        out["tried"][1]["why"]
            .as_str()
            .unwrap()
            .contains("lane code-h is disabled")
    );
}

#[test]
fn a_claim_failure_that_is_not_a_lane_verdict_stays_down() {
    // Only the lane family of `claim_repo_task:` errors is a verdict.
    // A different refusal under the same prefix — here a by-id
    // transfer refusal — keeps the "down" reading it has today, as
    // does any store failure.
    let fake = Fake::new();
    fake.on(INBOX, vec![empty_inbox()]).on(
        CLAIM,
        vec![fail(
            4,
            "claim_repo_task: transfer refused: the claim changed under the transfer",
        )],
    );
    fake.seed(vec![
        entry(900, 5, 10),
        entry(557, 2, 20),
        entry(805, 2, 15),
        entry(1062, 3, 5),
    ]);
    let (out, code) = run(&fake, &["next", "--agent", "code-h"]);
    assert_eq!(code, EXIT_OK);
    assert_eq!(out["rung"], "shortlist");
    let tried = rung_results(&out);
    assert_eq!(
        tried,
        vec![
            ("push".to_string(), "empty".to_string()),
            ("queue".to_string(), "down".to_string())
        ]
    );
}

#[test]
fn a_low_shortlist_makes_this_run_the_filler_and_only_this_run() {
    let fake = Fake::new();
    fake.on(INBOX, vec![empty_inbox()])
        .on(CLAIM, vec![no_claim()])
        .on(
            "labels=now",
            vec![ok(json!([issue(557, &["now"]), issue(1067, &["now"])]))],
        )
        .on(
            "issues/900",
            vec![ok(open_issue(900, &["priority/normal"]))],
        )
        .on("gh api", vec![ok(json!([]))]);
    fake.seed(vec![entry(900, 5, 10), entry(901, 5, 11)]); // two entries: at or under three
    let (out, code) = run(&fake, &["next", "--agent", "muse-3"]);
    assert_eq!(code, EXIT_OK);
    assert_eq!(out["rung"], "refill");
    assert_eq!(out["task"]["purpose"], "refill-shortlist");
    // The filler is handed what GitHub ranks highest, to start from.
    assert_eq!(out["task"]["candidates"][0]["issue"], 557);
    // Nothing was taken: the two entries are still there, and the marker names the filler.
    let list = shortlist::load(&fake.shortlist_path()).unwrap();
    assert_eq!(list.entries.len(), 2);
    assert_eq!(list.refill, Some(("muse-3".to_string(), fake.now.get())));

    // A second run while the marker is fresh keeps working: it takes an entry.
    let (second, _) = run(&fake, &["next", "--agent", "muse-4"]);
    assert_eq!(second["rung"], "shortlist");
    assert_eq!(second["task"]["issue"], 900);

    // Past the marker's window the next low run becomes the filler.
    fake.now.set(fake.now.get() + shortlist::REFILL_FRESH_SECS);
    let (third, _) = run(&fake, &["next", "--agent", "muse-5"]);
    assert_eq!(third["rung"], "refill");
}

#[test]
fn the_priority_rung_skips_holds_and_keeps_owner_parks() {
    let fake = Fake::new();
    fake.on(INBOX, vec![empty_inbox()])
        .on(CLAIM, vec![no_claim()])
        .on(
            "labels=now",
            vec![ok(json!([
                {"number": 12000, "title": "a PR", "labels": [{"name": "now"}], "pull_request": {}},
                issue(100, &["now", "held"]),
                issue(101, &["now", "status/in-progress"]),
                issue(805, &["now", "user/escalated", "status/blocked"]),
                issue(557, &["now"]),
            ]))],
        )
        .on("gh api", vec![ok(json!([]))]);
    let (out, code) = run(&fake, &["next", "--agent", "muse-3", "--no-shortlist"]);
    assert_eq!(code, EXIT_OK);
    assert_eq!(out["rung"], "priority");
    // #100 is held and #101 is being worked: both stay out. #557 is free and
    // older issues sort first by number within a rank, so it is picked.
    assert_eq!(out["task"]["issue"], 557);
    assert_eq!(out["task"]["owner_park"], false);

    // The same host does not hand #557 out twice: the next pick is the owner park.
    let (second, _) = run(&fake, &["next", "--agent", "muse-4", "--no-shortlist"]);
    assert_eq!(second["task"]["issue"], 805);
    assert_eq!(second["task"]["owner_park"], true);
    let text = second["task"]["instructions"].as_str().unwrap();
    assert!(text.contains("not a hold (FDR-0013)"), "{text}");
    assert!(text.contains("decide-and-proceed"), "{text}");
}

#[test]
fn the_priority_rung_never_serves_a_standing_hard_stop_issue() {
    // Oracle (#20592): the epic containers and owner-held issues on the
    // standing hard-stop list stay out of the priority rung even when
    // they carry the rung's label and sort first.
    let fake = Fake::new();
    fake.on(INBOX, vec![empty_inbox()])
        .on(CLAIM, vec![no_claim()])
        .on(
            "labels=now",
            vec![ok(json!([
                issue(1233, &["now"]),
                issue(16842, &["now"]),
                issue(19999, &["now"]),
            ]))],
        )
        .on("gh api", vec![ok(json!([]))]);
    let (out, code) = run(&fake, &["next", "--agent", "muse-3", "--no-shortlist"]);
    assert_eq!(code, EXIT_OK);
    assert_eq!(out["rung"], "priority");
    assert_eq!(out["task"]["issue"], 19999);
}

#[test]
fn refill_candidates_never_include_a_standing_hard_stop_issue() {
    // Oracle (#20592): the refill rung hands the filler its candidates
    // through the same `candidates` rule, so a hard-stop issue is not
    // offered as refill material either.
    let fake = Fake::new();
    fake.on(INBOX, vec![empty_inbox()])
        .on(CLAIM, vec![no_claim()])
        .on(
            "labels=now",
            vec![ok(json!([issue(1234, &["now"]), issue(557, &["now"]),]))],
        )
        .on("gh api", vec![ok(json!([]))]);
    fake.seed(vec![entry(900, 5, 10), entry(901, 5, 11)]);
    let (out, code) = run(&fake, &["next", "--agent", "muse-3"]);
    assert_eq!(code, EXIT_OK);
    assert_eq!(out["rung"], "refill");
    let candidates = out["task"]["candidates"].as_array().unwrap();
    assert_eq!(candidates.len(), 1);
    assert_eq!(candidates[0]["issue"], 557);
}

#[test]
fn the_priority_rung_never_serves_a_meta_epic_issue() {
    // Oracle (#20600): an epic/programme container that is NOT in
    // HARD_STOP_ISSUES stays out of the priority rung. Fixture is
    // #5350's live label set: meta/epic + epic/* + priority/high,
    // no hold/busy/tracker label.
    let fake = Fake::new();
    fake.on(INBOX, vec![empty_inbox()])
        .on(CLAIM, vec![no_claim()])
        .on(
            "labels=now",
            vec![ok(json!([
                issue(5350, &["now", "meta/epic", "epic/atlas", "priority/high"]),
                issue(19999, &["now"]),
            ]))],
        )
        .on("gh api", vec![ok(json!([]))]);
    let (out, code) = run(&fake, &["next", "--agent", "muse-3", "--no-shortlist"]);
    assert_eq!(code, EXIT_OK);
    assert_eq!(out["rung"], "priority");
    assert_eq!(out["task"]["issue"], 19999);
}

#[test]
fn refill_candidates_never_include_an_epic_container() {
    // Oracle (#20600): the refill rung goes through the same
    // `candidates` rule, so an issue carrying only an `epic/*`
    // programme label (no meta/epic) is not offered as refill
    // material either.
    let fake = Fake::new();
    fake.on(INBOX, vec![empty_inbox()])
        .on(CLAIM, vec![no_claim()])
        .on(
            "labels=now",
            vec![ok(json!([
                issue(5350, &["now", "epic/atlas"]),
                issue(557, &["now"]),
            ]))],
        )
        .on("gh api", vec![ok(json!([]))]);
    fake.seed(vec![entry(900, 5, 10), entry(901, 5, 11)]);
    let (out, code) = run(&fake, &["next", "--agent", "muse-3"]);
    assert_eq!(code, EXIT_OK);
    assert_eq!(out["rung"], "refill");
    let candidates = out["task"]["candidates"].as_array().unwrap();
    assert_eq!(candidates.len(), 1);
    assert_eq!(candidates[0]["issue"], 557);
}

#[test]
fn a_listed_issue_that_became_an_epic_container_is_dropped_at_recheck() {
    // Oracle (#20600): the hand-out recheck goes through the same
    // `kept_out` rule, so a listed entry that gained `meta/epic`
    // since it was listed is dropped, not handed out.
    let fake = Fake::new();
    fake.on(INBOX, vec![empty_inbox()])
        .on(CLAIM, vec![no_claim()])
        .on(
            "issues/900",
            vec![ok(open_issue(900, &["now", "meta/epic"]))],
        )
        .on("issues/901", vec![ok(open_issue(901, &["now"]))]);
    fake.seed(vec![
        entry(900, 2, 10),
        entry(901, 2, 11),
        entry(902, 2, 12),
        entry(903, 2, 13),
        entry(904, 2, 14),
    ]);
    let (out, code) = run(&fake, &["next", "--agent", "muse-3"]);
    assert_eq!(code, EXIT_OK);
    assert_eq!(out["rung"], "shortlist");
    assert_eq!(out["task"]["issue"], 901);
    assert_eq!(out["task"]["rechecked"], true);
    let list = shortlist::load(&fake.shortlist_path()).unwrap();
    assert!(!list.has("developing-today/code", 900));
}

#[test]
fn nothing_on_any_rung_is_exit_five_with_every_rung_accounted_for() {
    let fake = Fake::new();
    fake.on(INBOX, vec![empty_inbox()])
        .on(CLAIM, vec![no_claim()])
        .on("gh api", vec![ok(json!([]))]);
    // An empty list is low, so the first run refills; make someone else the filler.
    shortlist::update(&fake.shortlist_path(), fake.now.get(), |list| {
        list.refill = Some(("muse-9".to_string(), fake.now.get()));
    })
    .unwrap();
    let (out, code) = run(&fake, &["next", "--agent", "muse-3"]);
    assert_eq!(code, EXIT_NO_WORK);
    assert_eq!(out["rung"], "none");
    assert!(out["task"].is_null());
    let tried: Vec<String> = rung_results(&out)
        .into_iter()
        .map(|(r, s)| format!("{r}:{s}"))
        .collect();
    assert_eq!(
        tried,
        vec![
            "push:empty",
            "queue:empty",
            "shortlist:empty",
            "priority:empty"
        ]
    );
}

#[test]
fn github_not_answering_is_a_down_rung_not_an_empty_one() {
    let fake = Fake::new();
    fake.on(INBOX, vec![empty_inbox()])
        .on(CLAIM, vec![no_claim()])
        .on("gh api", vec![fail(1, "HTTP 401: Bad credentials")]);
    let (out, code) = run(&fake, &["next", "--agent", "muse-3", "--no-shortlist"]);
    assert_eq!(code, EXIT_NO_WORK);
    assert_eq!(out["tried"][3]["rung"], "priority");
    assert_eq!(out["tried"][3]["result"], "down");
    assert!(
        out["tried"][3]["why"]
            .as_str()
            .unwrap()
            .contains("Bad credentials")
    );
}

#[test]
fn switches_skip_rungs_and_say_so() {
    let fake = Fake::new();
    fake.on("gh api", vec![ok(json!([]))]);
    let (out, _) = run(
        &fake,
        &[
            "next",
            "--agent",
            "muse-3",
            "--no-push",
            "--no-queue",
            "--no-shortlist",
        ],
    );
    let tried: Vec<String> = rung_results(&out)
        .into_iter()
        .map(|(r, s)| format!("{r}:{s}"))
        .collect();
    assert_eq!(
        tried,
        vec![
            "push:skipped",
            "queue:skipped",
            "shortlist:skipped",
            "priority:empty"
        ]
    );
    assert!(!fake.called(INBOX) && !fake.called(CLAIM));
}

#[test]
fn next_refuses_what_it_cannot_mean() {
    let fake = Fake::new();
    let err = |words: &[&str]| execute(&fake, &argv(words)).unwrap_err();
    assert!(
        matches!(err(&["next", "--agent", "muse-3", "--bogus"]), AgentError::Usage(m) if m.contains("--bogus"))
    );
    assert!(matches!(
        err(&["next", "--agent", "Muse 3"]),
        AgentError::Usage(_)
    ));
    assert!(matches!(
        err(&["next", "--agent", "muse-3", "--repo", "code"]),
        AgentError::Usage(_)
    ));
    assert!(matches!(
        err(&["next", "--agent", "muse-3", "extra"]),
        AgentError::Usage(_)
    ));
    // No name anywhere: a usage error that says how to fix it, and no call made.
    assert!(matches!(err(&["next"]), AgentError::Usage(m) if m.contains("fleet agent enroll")));
    assert!(fake.calls().is_empty());
}

// ---- candidates ----

#[test]
fn candidates_rank_across_labels_and_never_repeat_an_issue() {
    let fake = Fake::new();
    fake.on(
        "labels=expedite",
        vec![ok(json!([issue(3418, &["expedite", "now"])]))],
    )
    .on("labels=priority%2Fcritical", vec![ok(json!([]))])
    .on(
        "labels=now",
        vec![ok(json!([
            issue(3418, &["expedite", "now"]),
            issue(557, &["now"])
        ]))],
    )
    .on(
        "labels=priority%2Fhigh",
        vec![ok(json!([issue(796, &["priority/high"])]))],
    )
    // The next-up rule is registered before next: the plain `next`
    // needle is a substring of the next-up query.
    .on(
        "labels=next-up",
        vec![ok(json!([issue(940, &["next-up"])]))],
    )
    .on("labels=next", vec![ok(json!([issue(786, &["next"])]))])
    .on(
        "labels=priority%2Fvery-high",
        vec![ok(json!([issue(900, &["priority/very-high"])]))],
    )
    .on(
        "labels=priority%2Fnormal",
        vec![ok(json!([issue(950, &["priority/normal"])]))],
    )
    .on(
        "labels=priority%2Fmedium",
        vec![ok(json!([issue(960, &["priority/medium"])]))],
    )
    .on(
        "labels=priority%2Flow",
        vec![ok(json!([issue(970, &["priority/low"])]))],
    );
    let found = crate::next::candidates(&fake, "developing-today/code", 10).unwrap();
    let order: Vec<(u64, u64)> = found.iter().map(|e| (e.issue, e.rank)).collect();
    // The full draw (#16863): expedite=0, now=2, priority/high=3,
    // legacy very-high=3 (as high), next-up=4, next=5,
    // priority/normal=6, legacy medium=6 (as normal), priority/low=7;
    // #3418 appears once.
    assert_eq!(
        order,
        vec![
            (3418, 0),
            (557, 2),
            (796, 3),
            (900, 3),
            (940, 4),
            (786, 5),
            (950, 6),
            (960, 6),
            (970, 7)
        ]
    );
    // The label with a slash is percent-encoded in the query.
    assert!(fake.called("labels=priority%2Fcritical"));
}

#[test]
fn candidates_fall_back_from_fleet_gh_to_plain_gh() {
    let fake = Fake::new();
    fake.on("fleet gh api", vec![fail(69, "gh: not in this build")])
        .on("gh api", vec![ok(json!([issue(557, &["now"])]))]);
    let found = crate::next::candidates(&fake, "developing-today/code", 3).unwrap();
    assert_eq!(found[0].issue, 557);
}

#[test]
fn hands_items_and_trackers_are_never_handed_out() {
    // Oracle: FDR-0013 — a hands item is a person's to do; and a
    // tracker indexes work without being work.
    let fake = Fake::new();
    let mut hands = issue(12237, &["now", "user/escalated"]);
    hands["body"] = json!("text\n<!-- hands:v1 kind=interactive-login action=\"Sign in.\" -->");
    let mut decided = issue(805, &["now", "user/escalated"]);
    decided["body"] = json!("<!-- decision:v1 -->\nDecided: option B.");
    fake.on(
        "labels=now",
        vec![ok(json!([
            hands,
            issue(12238, &["now", "kind/tracker"]),
            decided,
        ]))],
    )
    .on("gh api", vec![ok(json!([]))]);
    let found = crate::next::candidates(&fake, "developing-today/code", 10).unwrap();
    // Positive control: the owner park with a decision record stays.
    assert_eq!(found.iter().map(|e| e.issue).collect::<Vec<_>>(), vec![805]);
}

fn count_calls(fake: &Fake, prefix: &str) -> usize {
    fake.calls()
        .iter()
        .filter(|c| c.starts_with(prefix))
        .count()
}

#[test]
fn a_github_route_that_cannot_answer_is_paid_for_once_per_lookup() {
    // Oracle: ten ranked labels are asked (the full intake table,
    // #16863). The route that fails is tried for the first only; the
    // other nine go straight to the route that answered.
    let fake = Fake::new();
    fake.on(
        "fleet gh api",
        vec![fail(3, "fleet gh gave no answer within 45s")],
    )
    .on("gh api", vec![ok(json!([]))]);
    let found = crate::next::candidates(&fake, "developing-today/code", 10).unwrap();
    assert!(found.is_empty());
    assert_eq!(count_calls(&fake, "fleet gh api repos/"), 1);
    assert_eq!(count_calls(&fake, "gh api repos/"), 10);
}

#[test]
fn the_first_github_route_can_be_named_and_the_other_stays_the_fallback() {
    // Named plain: the fleet's rotation is never asked while plain answers.
    let fake = Fake::new();
    fake.set_env("FLEET_AGENT_GH", "plain");
    fake.on("gh api", vec![ok(json!([]))]);
    crate::next::candidates(&fake, "developing-today/code", 10).unwrap();
    assert_eq!(count_calls(&fake, "fleet gh api"), 0);
    assert_eq!(count_calls(&fake, "gh api repos/"), 10);

    // Named plain, but plain is down: the rotation still answers, and
    // is then the route for the rest of the lookup.
    let fake = Fake::new();
    fake.set_env("FLEET_AGENT_GH", "plain");
    fake.on("fleet gh api", vec![ok(json!([issue(557, &["now"])]))])
        .on("gh api", vec![fail(1, "gh: not signed in")]);
    let found = crate::next::candidates(&fake, "developing-today/code", 10).unwrap();
    assert_eq!(found[0].issue, 557);
    assert_eq!(count_calls(&fake, "gh api repos/"), 1);
    assert_eq!(count_calls(&fake, "fleet gh api repos/"), 10);

    // A value that names no route changes nothing: rotation first.
    let fake = Fake::new();
    fake.set_env("FLEET_AGENT_GH", "sideways");
    fake.on("fleet gh api", vec![ok(json!([]))]);
    crate::next::candidates(&fake, "developing-today/code", 10).unwrap();
    assert_eq!(count_calls(&fake, "gh api repos/"), 0);
}

#[test]
fn enrolment_records_the_github_route_that_answered_and_later_lookups_start_there() {
    let fake = Fake::new();
    fake.on("fleet bridge hello", vec![ok(json!({"agent": "codex-2"}))])
        .on(
            "fleet queue health",
            vec![fail(3, "queue broker unreachable")],
        )
        .on(
            "fleet gh api",
            vec![fail(3, "fleet gh gave no answer within 45s")],
        )
        .on("gh api", vec![ok(json!([]))])
        .on(
            "fleet laptop-agent health",
            vec![fail(3, "no leg answered")],
        );
    let (out, code) = run(&fake, &["enroll", "--kind", "codex", "--name", "codex-2"]);
    assert_eq!(code, EXIT_OK);
    assert_eq!(out["legs"][2]["leg"], "github");
    assert_eq!(out["legs"][2]["route"], "plain");
    let saved: Value =
        serde_json::from_str(&std::fs::read_to_string(fake.profile_path()).unwrap()).unwrap();
    assert_eq!(saved["gh"], "plain");
    // One probe went through the rotation at enrolment; no lookup does.
    assert_eq!(count_calls(&fake, "fleet gh api"), 1);
    crate::next::candidates(&fake, "developing-today/code", 10).unwrap();
    assert_eq!(count_calls(&fake, "fleet gh api"), 1);
    assert_eq!(count_calls(&fake, "gh api repos/"), 10);
}

#[test]
fn rank_of_covers_the_full_band_set_and_names_the_legacy_treatment() {
    // Oracle (#16863, doc/agents/priority-model.md): the ratified
    // bands in band order; legacy medium/very-high rank as their
    // re-judged equivalents, never as unlabelled.
    let rank = |labels: &[&str]| {
        shortlist::rank_of(&labels.iter().map(|s| s.to_string()).collect::<Vec<_>>())
    };
    assert_eq!(rank(&["expedite"]), 0);
    assert_eq!(rank(&["priority/critical"]), 1);
    assert_eq!(rank(&["now"]), 2);
    assert_eq!(rank(&["priority/high"]), 3);
    assert_eq!(rank(&["priority/very-high"]), 3, "legacy: as high");
    assert_eq!(rank(&["next-up"]), 4);
    assert_eq!(rank(&["next"]), 5);
    assert_eq!(rank(&["priority/normal"]), 6);
    assert_eq!(rank(&["priority/medium"]), 6, "legacy: as normal");
    assert_eq!(rank(&["priority/low"]), 7);
    assert_eq!(rank(&["kind/bug"]), shortlist::RANK_UNRANKED);
    assert_eq!(rank(&[]), shortlist::RANK_UNRANKED);
    // Several ranked labels: the best rank wins.
    assert_eq!(rank(&["priority/low", "priority/high"]), 3);
    assert_eq!(rank(&["priority/medium", "expedite"]), 0);
}

// ---- the shortlist ----

#[test]
fn shortlist_add_refuses_duplicates_and_recent_hand_outs() {
    let mut list = Shortlist::default();
    assert!(list.add(entry(557, 2, 1)));
    assert!(!list.add(entry(557, 0, 2)), "the same issue is listed once");
    let taken = list.take("muse-3", 100).unwrap();
    assert_eq!(taken.issue, 557);
    assert!(
        !list.add(entry(557, 2, 101)),
        "handed out here inside the window"
    );
    list.prune(100 + shortlist::HANDED_TTL_SECS);
    assert!(list.add(entry(557, 2, 9000)), "the window has passed");
}

#[test]
fn take_never_hands_out_an_issue_already_handed_within_the_window() {
    // Oracle (#14651): a shortlist row can outlive its hand-out: it
    // was written before reservations removed rows, or restored from
    // an old file. take must skip it until the window passes.
    let mut list = Shortlist::default();
    list.entries.push(entry(557, 0, 1));
    list.entries.push(entry(558, 2, 2));
    list.handed.push(shortlist::Handed {
        repo: "developing-today/code".to_string(),
        issue: 557,
        to: "agent-a".to_string(),
        at: 100,
    });
    let taken = list.take("agent-b", 200).unwrap();
    assert_eq!(
        taken.issue, 558,
        "the better-ranked 557 is already handed out"
    );
    assert!(
        list.take("agent-c", 200).is_none(),
        "557 stays unhanded in the window"
    );
    list.prune(100 + shortlist::HANDED_TTL_SECS);
    let taken = list
        .take("agent-c", 100 + shortlist::HANDED_TTL_SECS)
        .unwrap();
    assert_eq!(taken.issue, 557, "the window has passed");
}

#[test]
fn a_priority_reservation_removes_the_shortlist_row_for_the_same_issue() {
    // Oracle (#14651), the reported sequence end to end: issue 557
    // is shortlisted; agent A reserves it through the priority rung
    // (`next --no-shortlist`); agent B then takes from the shortlist
    // before GitHub state changes. B must not get 557 a second time.
    let fake = Fake::new();
    fake.seed(vec![entry(557, 2, 1), entry(558, 2, 2)]);
    let now = fake.now.get();
    let reserved = shortlist::reserve(&fake.shortlist_path(), now, "agent-a", &[entry(557, 2, 1)])
        .unwrap()
        .expect("the priority rung hands out 557");
    assert_eq!(reserved.issue, 557);
    let list = shortlist::load(&fake.shortlist_path()).unwrap();
    assert!(
        !list.has("developing-today/code", 557),
        "the reservation removed the shortlist row"
    );
    assert!(list.has("developing-today/code", 558));
    let (out, code) = run(&fake, &["shortlist", "take", "--agent", "agent-b"]);
    assert_eq!(code, EXIT_OK);
    assert_eq!(out["entry"]["issue"], 558);
    let (out, code) = run(&fake, &["shortlist", "take", "--agent", "agent-c"]);
    assert_eq!(code, EXIT_NO_WORK);
    assert!(out["entry"].is_null());
}

#[test]
fn a_shortlist_file_that_does_not_parse_is_an_error_and_is_left_alone() {
    let fake = Fake::new();
    std::fs::write(fake.shortlist_path(), "{ not a shortlist").unwrap();
    let err = execute(&fake, &argv(&["shortlist", "status"])).unwrap_err();
    assert!(
        matches!(&err, AgentError::Down(m) if m.contains("shortlist.json")),
        "{err:?}"
    );
    assert_eq!(err.exit_code(), EXIT_DOWN);
    assert_eq!(
        std::fs::read_to_string(fake.shortlist_path()).unwrap(),
        "{ not a shortlist"
    );
}

#[test]
fn shortlist_fill_tops_up_to_the_target_and_releases_the_filler() {
    let fake = Fake::new();
    fake.on(
        "labels=now",
        vec![ok(json!([
            issue(1, &["now"]),
            issue(2, &["now"]),
            issue(3, &["now"]),
            issue(4, &["now"])
        ]))],
    )
    .on("gh api", vec![ok(json!([]))]);
    fake.seed(vec![entry(2, 2, 1)]);
    shortlist::update(&fake.shortlist_path(), fake.now.get(), |list| {
        list.refill = Some(("muse-3".to_string(), fake.now.get()));
    })
    .unwrap();
    let (out, code) = run(
        &fake,
        &["shortlist", "fill", "--target", "3", "--agent", "muse-3"],
    );
    assert_eq!(code, EXIT_OK);
    // One entry was there; #2 is already listed; #1 and #3 bring it to three; #4 is not needed.
    assert_eq!(out["added"], 2);
    assert_eq!(out["count"], 3);
    let list = shortlist::load(&fake.shortlist_path()).unwrap();
    let mut issues: Vec<u64> = list.entries.iter().map(|e| e.issue).collect();
    issues.sort();
    assert_eq!(issues, vec![1, 2, 3]);
    assert_eq!(list.refill, None);
    assert!(
        list.entries
            .iter()
            .filter(|e| e.issue != 2)
            .all(|e| e.added_by == "muse-3")
    );
}

#[test]
fn shortlist_take_on_an_empty_list_is_exit_five() {
    let fake = Fake::new();
    let (out, code) = run(&fake, &["shortlist", "take", "--agent", "muse-3"]);
    assert_eq!(code, EXIT_NO_WORK);
    assert!(out["entry"].is_null());
}

proptest! {
    /// Taking until empty yields the entries in the intake total
    /// order — (rank, issue), #16863 — each exactly once, and every
    /// take is remembered. added_at varies freely in the generated
    /// specs and must not move an entry.
    #[test]
    fn take_order_matches_a_sort(specs in proptest::collection::btree_map(1u64..500, (0u64..9, 0u64..1000), 0..12)) {
        let mut list = Shortlist::default();
        for (issue, (rank, added_at)) in &specs {
            list.add(entry(*issue, *rank, *added_at));
        }
        let mut expected: Vec<(u64, u64)> =
            specs.iter().map(|(issue, (rank, _))| (*rank, *issue)).collect();
        expected.sort();
        let mut got = Vec::new();
        while let Some(e) = list.take("muse-3", 5000) {
            got.push((e.rank, e.issue));
        }
        prop_assert_eq!(&got, &expected);
        prop_assert_eq!(list.handed.len(), specs.len());
        prop_assert!(list.entries.is_empty());
    }

    /// Any interleaving of adds, shortlist takes and priority
    /// reservations hands each issue out at most once within the
    /// window (#14651). Every operation happens at one instant, so
    /// no hand-out ages out mid-sequence.
    #[test]
    fn mixed_handouts_never_repeat_an_issue(ops in proptest::collection::vec((0u8..3, 1u64..6, 0u64..7), 0..40)) {
        let mut list = Shortlist::default();
        let mut handed_out: Vec<u64> = Vec::new();
        for (op, issue, rank) in ops {
            let got = match op {
                0 => {
                    list.add(entry(issue, rank, issue));
                    None
                }
                1 => list.take("taker", 1000),
                _ => list.reserve_from("reserver", 1000, &[entry(issue, rank, issue)]),
            };
            if let Some(e) = got {
                prop_assert!(!handed_out.contains(&e.issue), "issue {} handed out twice", e.issue);
                handed_out.push(e.issue);
            }
        }
    }

    /// What is written is what is read back.
    #[test]
    fn the_file_round_trips(specs in proptest::collection::btree_map(1u64..500, (0u64..7, 0u64..1000), 0..8), marker in proptest::option::of(0u64..1000)) {
        let fake = Fake::new();
        let mut list = Shortlist::default();
        for (issue, (rank, added_at)) in &specs {
            list.add(entry(*issue, *rank, *added_at));
        }
        list.refill = marker.map(|at| ("muse-3".to_string(), fake.now.get() - at));
        let want = list.clone();
        shortlist::update(&fake.shortlist_path(), fake.now.get(), |on_disk| *on_disk = list).unwrap();
        prop_assert_eq!(shortlist::load(&fake.shortlist_path()).unwrap(), want);
    }
}

// ---- enrolment ----

#[test]
fn enrolling_registers_the_mailbox_saves_the_profile_and_reports_the_rungs() {
    let fake = Fake::new();
    fake.on(
        "fleet bridge hello",
        vec![ok(json!({"agent": "muse-7", "groups": ["muse", "night"]}))],
    )
    .on(
        "fleet queue health",
        vec![fail(3, "queue broker unreachable")],
    )
    .on(
        "fleet gh api rate_limit",
        vec![ok(json!({"rate": {"remaining": 4000}}))],
    )
    .on(
        "fleet laptop-agent health",
        vec![fail(3, "no leg answered")],
    );
    let (out, code) = run(
        &fake,
        &[
            "enroll",
            "--kind",
            "muse",
            "--name",
            "muse-7",
            "--groups",
            "night,muse",
        ],
    );
    // One answering intake leg is enough to be enrolled.
    assert_eq!(code, EXIT_OK);
    assert_eq!(out["registered"], true);
    // The kind's group comes first; an extra group is added once.
    assert_eq!(out["groups"], json!(["muse", "night"]));
    assert!(fake.called("fleet bridge hello --agent muse-7 --groups muse,night"));
    assert_eq!(
        out["rungs"],
        json!({"push": true, "queue": false, "shortlist": true, "priority": true})
    );
    assert_eq!(out["address"], "agent:muse-7");
    // A leg that is down says what it needs.
    assert_eq!(out["legs"][1]["leg"], "queue");
    assert_eq!(out["legs"][1]["ok"], false);
    assert!(
        out["legs"][1]["needs"]
            .as_str()
            .unwrap()
            .contains("queue broker")
    );
    // The profile lets later verbs know who is asking.
    let saved: Value =
        serde_json::from_str(&std::fs::read_to_string(fake.profile_path()).unwrap()).unwrap();
    assert_eq!(saved["name"], "muse-7");
    assert_eq!(saved["kind"], "muse");

    let fake_next = &fake;
    fake_next
        .on(INBOX, vec![empty_inbox()])
        .on(CLAIM, vec![no_claim()])
        .on("gh api", vec![ok(json!([]))]);
    let (next, _) = run(fake_next, &["next", "--no-shortlist"]);
    assert_eq!(next["agent"], "muse-7", "next reads the saved profile");
}

#[test]
fn enrolling_with_model_flags_records_the_stamp_in_the_profile() {
    // Oracle (#4919): the enrolment is where the lane names its
    // model/effort once; the saved profile is what `next` stamps
    // claims from, so the stamp must be in the file, variant and
    // all, and echoed in the answer for the operator to verify.
    let fake = Fake::new();
    fake.on(
        "fleet bridge hello",
        vec![ok(json!({"agent": "muse-7", "groups": ["muse"]}))],
    )
    .on(
        "fleet queue health",
        vec![fail(3, "queue broker unreachable")],
    )
    .on(
        "fleet gh api rate_limit",
        vec![ok(json!({"rate": {"remaining": 4000}}))],
    )
    .on(
        "fleet laptop-agent health",
        vec![fail(3, "no leg answered")],
    );
    let (out, code) = run(
        &fake,
        &[
            "enroll",
            "--kind",
            "muse",
            "--name",
            "muse-7",
            "--model-provider",
            "muse-lane",
            "--model-id",
            "muse-lane",
            "--model-variant",
            "high",
        ],
    );
    assert_eq!(code, EXIT_OK);
    assert_eq!(
        out["model"],
        json!({"provider": "muse-lane", "id": "muse-lane", "variant": "high"})
    );
    let saved: Value =
        serde_json::from_str(&std::fs::read_to_string(fake.profile_path()).unwrap()).unwrap();
    assert_eq!(
        saved["model"],
        json!({"provider": "muse-lane", "id": "muse-lane", "variant": "high"}),
        "the profile is the durable record the claim path reads"
    );
}

#[test]
fn enrolling_with_a_variant_but_no_leaf_is_a_usage_error() {
    // Oracle (#4919): a variant alone is a half-stamp — the queue
    // claim refuses one, so enrolment must refuse it too, before
    // anything is probed or saved.
    let fake = Fake::new();
    let err = execute(
        &fake,
        &argv(&[
            "enroll",
            "--kind",
            "muse",
            "--name",
            "muse-7",
            "--model-variant",
            "high",
        ]),
    )
    .unwrap_err();
    assert!(matches!(err, AgentError::Usage(_)), "{err:?}");
    assert!(!fake.profile_path().exists());
}

#[test]
fn a_seat_where_no_intake_leg_answers_is_exit_three_and_still_explains_itself() {
    let fake = Fake::new();
    fake.on("fleet ", vec![fail(3, "unreachable")])
        .on("gh ", vec![fail(1, "not signed in")]);
    let (out, code) = run(&fake, &["enroll", "--kind", "generic", "--name", "box-1"]);
    assert_eq!(code, EXIT_DOWN);
    assert_eq!(out["registered"], false);
    assert_eq!(
        out["rungs"],
        json!({"push": false, "queue": false, "shortlist": true, "priority": false})
    );
    assert_eq!(out["legs"].as_array().unwrap().len(), 4);
}

#[test]
fn a_connector_has_an_address_and_no_mailbox() {
    let fake = Fake::new();
    let (out, code) = run(&fake, &["enroll", "--kind", "claude"]);
    assert_eq!(code, EXIT_OK);
    assert_eq!(out["address"], "claude");
    assert_eq!(out["registered"], false);
    assert!(
        fake.calls().is_empty(),
        "no hello for a connector: {:?}",
        fake.calls()
    );
    assert!(!fake.profile_path().exists());
}

#[test]
fn an_http_agent_is_registered_from_this_seat_without_taking_its_profile() {
    let fake = Fake::new();
    fake.on("fleet bridge hello", vec![ok(json!({"agent": "dot"}))])
        .on("fleet ", vec![fail(3, "unreachable")])
        .on("gh ", vec![fail(1, "x")]);
    let (out, code) = run(&fake, &["enroll", "--kind", "dot", "--name", "dot"]);
    assert_eq!(code, EXIT_OK);
    assert_eq!(out["seat"], "http");
    assert_eq!(out["registered"], true);
    assert!(
        out["http"]["routes"][0]
            .as_str()
            .unwrap()
            .contains("/hello")
    );
    assert!(out["profile"].is_null());
    assert!(
        !fake.profile_path().exists(),
        "this seat's own profile must not become dot's"
    );
}

#[test]
fn a_dry_run_registers_nothing_and_saves_nothing() {
    let fake = Fake::new();
    fake.on("fleet bridge health", vec![ok(json!({"ok": true}))])
        .on("fleet ", vec![fail(3, "unreachable")])
        .on("gh ", vec![fail(1, "x")]);
    let (out, code) = run(
        &fake,
        &["enroll", "--kind", "muse", "--name", "muse-7", "--dry-run"],
    );
    assert_eq!(code, EXIT_OK);
    assert_eq!(out["registered"], false);
    assert!(!fake.called("bridge hello"));
    assert!(!fake.profile_path().exists());
}

const BOOTSTRAP_FIXTURE: &str = "fixtureBootstrapTokenValue00000000000003";

#[test]
fn bootstrap_enrolment_exchanges_first_saves_names_and_writes_the_wake_hook() {
    let fake = Fake::new();
    fake.on(
        "fleet bridge exchange",
        vec![ok(json!({
            "agent": "muse-9",
            "kind": "muse",
            "groups": ["muse"],
            "notes_identity": "muse/muse-9",
            "fleet_token_name": "bridge.muse-9-fleet-token",
            "notes_token_name": "bridge.muse-9-token",
            "url": "https://bridge.example",
            "stored": true,
        }))],
    )
    .on("fleet bridge hello", vec![ok(json!({"agent": "muse-9"}))])
    .on(
        "fleet queue health",
        vec![fail(3, "queue broker unreachable")],
    )
    .on(
        "fleet gh api rate_limit",
        vec![ok(json!({"rate": {"remaining": 4000}}))],
    )
    .on(
        "fleet laptop-agent health",
        vec![fail(3, "no leg answered")],
    );
    let (out, code) = run(
        &fake,
        &[
            "enroll",
            "--kind",
            "muse",
            "--name",
            "muse-9",
            "--bootstrap",
            BOOTSTRAP_FIXTURE,
        ],
    );
    assert_eq!(code, EXIT_OK);
    assert_eq!(out["registered"], true);
    // The exchange ran before any probe, and the mint-bound groups
    // are what the enrolment reports.
    assert!(
        fake.calls()[0].contains("fleet bridge exchange --agent muse-9"),
        "calls: {:?}",
        fake.calls()
    );
    assert_eq!(out["groups"], json!(["muse"]));
    assert_eq!(
        out["bootstrap"]["fleet_token_name"],
        "bridge.muse-9-fleet-token"
    );
    assert_eq!(out["bootstrap"]["notes_token_name"], "bridge.muse-9-token");
    assert_eq!(out["bootstrap"]["notes_identity"], "muse/muse-9");
    // The profile records the credential names — and no token value
    // (neither the bootstrap token nor any credential) is in it, in
    // the output, or in the hook files.
    let saved_text = std::fs::read_to_string(fake.profile_path()).unwrap();
    let saved: Value = serde_json::from_str(&saved_text).unwrap();
    assert_eq!(saved["fleet_token_name"], "bridge.muse-9-fleet-token");
    assert_eq!(saved["notes_token_name"], "bridge.muse-9-token");
    assert_eq!(saved["notes_identity"], "muse/muse-9");
    assert!(
        !saved_text.contains(BOOTSTRAP_FIXTURE),
        "the profile must not carry the bootstrap token"
    );
    assert!(
        !out.to_string().contains(BOOTSTRAP_FIXTURE),
        "the output must not carry the bootstrap token"
    );
    // The wake hook: a token-free detector polling this identity's
    // signal path, and a definition whose prompt fetches by name.
    let hook = &out["wake_hook"];
    assert_eq!(hook["id"], "bridge-muse-9");
    assert_eq!(hook["identity"], "muse/muse-9");
    let script = std::fs::read_to_string(
        fake.dir
            .join("hooks")
            .join("scripts")
            .join("bridge-muse-9-signal.sh"),
    )
    .unwrap();
    assert!(
        script.contains("https://bridge.example/muse/muse-9"),
        "{script}"
    );
    assert!(!script.contains(BOOTSTRAP_FIXTURE));
    let definition: Value = serde_json::from_str(
        &std::fs::read_to_string(
            fake.dir
                .join("hooks")
                .join("definitions")
                .join("bridge-muse-9.json"),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(definition["id"], "bridge-muse-9");
    assert_eq!(definition["poll_interval_secs"], 60);
    let prompt = definition["prompt"].as_str().unwrap();
    assert!(prompt.contains("fleet bridge notes inbox"), "{prompt}");
    assert!(
        prompt.contains("bridge.muse-9-token"),
        "the prompt names the token, by name: {prompt}"
    );
    assert!(!prompt.contains(BOOTSTRAP_FIXTURE));
}

#[test]
fn a_refused_exchange_enrols_nothing() {
    let fake = Fake::new();
    fake.on(
        "fleet bridge exchange",
        vec![fail(
            4,
            "the bridge refused the exchange: the bootstrap token is wrong, already used, expired or revoked",
        )],
    );
    let err = execute(
        &fake,
        &argv(&[
            "enroll",
            "--kind",
            "muse",
            "--name",
            "muse-9",
            "--bootstrap",
            BOOTSTRAP_FIXTURE,
        ]),
    )
    .unwrap_err();
    assert!(
        matches!(&err, AgentError::Down(m) if m.contains("nothing was stored")),
        "{err}"
    );
    assert!(
        !fake.profile_path().exists(),
        "no profile after a refused exchange"
    );
    assert!(
        !fake.called("bridge hello"),
        "no hello after a refused exchange: {:?}",
        fake.calls()
    );
    assert!(
        !fake.dir.join("hooks").exists(),
        "no wake hook after a refused exchange"
    );
}

#[test]
fn bootstrap_refuses_dry_run_unsafe_urls_and_invalid_flag_combinations() {
    // Oracle: F29 / IC-2 safety invariants — dry-run, query-string bootstrap URLs,
    // fragments, userinfo, non-loopback HTTP, raw-token store refs, and mismatched flags fail closed.
    let fake = Fake::new();
    let err = |words: &[&str]| execute(&fake, &argv(words)).unwrap_err();
    assert!(
        matches!(err(&["enroll", "--kind", "muse", "--name", "muse-9", "--bootstrap", BOOTSTRAP_FIXTURE, "--dry-run"]), AgentError::Usage(m) if m.contains("dry run"))
    );
    assert!(
        matches!(err(&["enroll", "--kind", "dot", "--name", "dot", "--bootstrap", BOOTSTRAP_FIXTURE, "--dry-run"]), AgentError::Usage(m) if m.contains("dry run"))
    );
    assert!(
        matches!(err(&["enroll", "--kind", "claude", "--bootstrap", BOOTSTRAP_FIXTURE, "--mcp-exchange-url", "https://mcpx.security.cab/oauth/bootstrap/exchange?bootstrap_token=abc"]), AgentError::Usage(m) if m.contains("query"))
    );
    assert!(
        matches!(err(&["enroll", "--kind", "dot", "--name", "dot", "--bootstrap", BOOTSTRAP_FIXTURE, "--mcp-exchange-url", "https://mcpx.security.cab/oauth/bootstrap/exchange#frag"]), AgentError::Usage(m) if m.contains("query"))
    );
    assert!(
        matches!(err(&["enroll", "--kind", "dot", "--name", "dot", "--bootstrap", BOOTSTRAP_FIXTURE, "--mcp-exchange-url", "http://mcpx.security.cab/oauth/bootstrap/exchange"]), AgentError::Usage(m) if m.contains("https://"))
    );
    assert!(
        matches!(err(&["enroll", "--kind", "http", "--name", "bot-1", "--bootstrap", BOOTSTRAP_FIXTURE, "--token-store-ref", "eyJhbGciOiJSUzI1NiJ9.payload.sig"]), AgentError::Usage(m) if m.contains("never a raw token"))
    );
    assert!(
        matches!(err(&["enroll", "--kind", "dot", "--name", "dot", "--mcp-exchange-url", "https://mcpx.security.cab/oauth/bootstrap/exchange"]), AgentError::Usage(m) if m.contains("require --bootstrap"))
    );
    assert!(
        matches!(err(&["enroll", "--kind", "dot", "--name", "dot", "--bootstrap", BOOTSTRAP_FIXTURE, "--bootstrap-env", "FLEET_BOOT"]), AgentError::Usage(m) if m.contains("not both"))
    );
    assert!(
        matches!(err(&["enroll", "--kind", "dot", "--name", "dot", "--bootstrap-env", "ghp_rawtokenvalue"]), AgentError::Usage(m) if m.contains("environment variable name"))
    );
    assert!(fake.calls().is_empty());
    assert!(fake.mcp_exchange_calls().is_empty());
}

#[test]
fn non_binary_seats_mcp_bootstrap_stores_only_non_secret_metadata() {
    // Oracle: F29 / IC-2 contract — dot, claude, http, and chatgpt seats exchange
    // via JSON POST body to mcpx.security.cab/oauth/bootstrap/exchange and persist
    // only non-secret metadata + token_store_ref (zero bootstrap/access/refresh tokens).
    let access_secret = "mcpx_at_secret_never_persist_111";
    let refresh_secret = "mcpx_rt_secret_never_persist_222";
    for (kind, name_args, expected_seat) in [
        ("dot", vec!["--name", "dot-1"], "dot-1"),
        ("claude", vec![], "claude"),
        ("http", vec!["--name", "ext-http"], "ext-http"),
        ("chatgpt", vec!["--name", "gpt-seat"], "gpt-seat"),
    ] {
        let fake = Fake::new();
        fake.on_mcp_exchange(ok(json!({
            "access_token": access_secret,
            "refresh_token": refresh_secret,
            "token_type": "Bearer",
            "expires_in": 3600,
            "scope": "fleet:read fleet:queue",
            "resource": "https://mcpx.security.cab/mcp",
            "agent_id": "agt_disposable_01",
            "seat": expected_seat,
            "repos": ["developing-today/code"],
            "capabilities": ["fleet.enrollment.status", "fleet.repo.pulls.list"],
        })));
        let mut cmd = vec![
            "enroll",
            "--kind",
            kind,
            "--bootstrap",
            BOOTSTRAP_FIXTURE,
            "--mcp-client-id",
            "cli-client-1",
            "--token-store-ref",
            "FLEET_MCP_TOKEN",
        ];
        cmd.extend(name_args);
        let (out, code) = run(&fake, &cmd);
        assert_eq!(code, EXIT_OK, "kind={kind}");
        assert_eq!(out["registered"], true, "kind={kind}");
        assert_eq!(out["bootstrap"]["mode"], "mcp_oauth");
        assert_eq!(out["bootstrap"]["exchanged"], true);
        assert_eq!(out["mcp_enrollment"]["agent_id"], "agt_disposable_01");
        assert_eq!(out["mcp_enrollment"]["seat"], expected_seat);
        assert_eq!(out["mcp_enrollment"]["token_store_ref"], "FLEET_MCP_TOKEN");
        assert_eq!(out["mcp_enrollment"]["expires_at"], 1_800_003_600);
        assert_eq!(out["mcp_enrollment"]["repos"], json!(["developing-today/code"]));

        // Verify IC-2 JSON body was sent, never in URL query or subprocess argv.
        let calls = fake.mcp_exchange_calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0].0,
            crate::enroll::DEFAULT_MCP_EXCHANGE_URL
        );
        assert_eq!(calls[0].1["bootstrap_token"], BOOTSTRAP_FIXTURE);
        assert_eq!(calls[0].1["client_id"], "cli-client-1");
        assert_eq!(calls[0].1["resource"], crate::enroll::DEFAULT_MCP_RESOURCE);
        assert!(fake.calls().is_empty(), "no shell/bridge exec expected");

        // Zero-leak check across saved profile JSON and CLI output JSON.
        let saved_text = std::fs::read_to_string(fake.profile_path()).unwrap();
        let out_text = out.to_string();
        for secret in [BOOTSTRAP_FIXTURE, access_secret, refresh_secret] {
            assert!(
                !saved_text.contains(secret),
                "profile leaked secret for {kind}: {saved_text}"
            );
            assert!(
                !out_text.contains(secret),
                "output leaked secret for {kind}: {out_text}"
            );
        }
        let profile = crate::enroll::read_profile(&fake, None).unwrap();
        let meta = profile.mcp_enrollment.expect("mcp_enrollment persisted");
        assert_eq!(meta.agent_id, "agt_disposable_01");
        assert_eq!(meta.scope, "fleet:read fleet:queue");
        assert_eq!(
            meta.capabilities,
            vec!["fleet.enrollment.status", "fleet.repo.pulls.list"]
        );
    }
}

#[test]
fn mcp_bootstrap_env_reads_token_without_putting_it_in_argv() {
    // Oracle: F29 zero-secret-in-argv contract via --bootstrap-env.
    let fake = Fake::new();
    fake.set_env("MY_BOOT_TOKEN", BOOTSTRAP_FIXTURE);
    fake.on_mcp_exchange(ok(json!({
        "access_token": "at_ephemeral_only",
        "expires_in": 900,
        "scope": "fleet:read",
        "resource": "http://127.0.0.1:8787/mcp",
        "agent_id": "agt_env_01",
    })));
    let (out, code) = run(
        &fake,
        &[
            "enroll",
            "--kind",
            "dot",
            "--name",
            "dot-env",
            "--bootstrap-env",
            "MY_BOOT_TOKEN",
            "--mcp-exchange-url",
            "http://127.0.0.1:8787/oauth/bootstrap/exchange",
            "--mcp-resource",
            "http://127.0.0.1:8787/mcp",
        ],
    );
    assert_eq!(code, EXIT_OK);
    assert_eq!(out["mcp_enrollment"]["agent_id"], "agt_env_01");
    assert_eq!(out["mcp_enrollment"]["expires_at"], 1_800_000_900);
    assert!(!out.to_string().contains(BOOTSTRAP_FIXTURE));
    assert!(!out.to_string().contains("at_ephemeral_only"));
}

#[test]
fn failed_mcp_bootstrap_redacts_secrets_and_writes_no_profile() {
    // Oracle: F29 fail-closed invariant — refused exchange writes nothing and leaks no token.
    let fake = Fake::new();
    fake.on_mcp_exchange(fail(
        3,
        &format!("invalid_grant for {BOOTSTRAP_FIXTURE}"),
    ));
    let err = execute(
        &fake,
        &argv(&[
            "enroll",
            "--kind",
            "dot",
            "--name",
            "dot-fail",
            "--bootstrap",
            BOOTSTRAP_FIXTURE,
        ]),
    )
    .unwrap_err();
    let msg = err.to_string();
    assert!(msg.contains("nothing was stored"), "{msg}");
    assert!(msg.contains("[REDACTED]"), "{msg}");
    assert!(!msg.contains(BOOTSTRAP_FIXTURE), "{msg}");
    assert!(!fake.profile_path().exists());
}

#[test]
fn mcp_bootstrap_refuses_metadata_echoing_raw_token() {
    // Oracle: F29 zero-leak invariant — raw token echoed in metadata field is rejected.
    let leaked_at = "at_echoed_inside_scope_value_999";
    let err = crate::enroll::parse_mcp_exchange_response(
        &json!({
            "agent_id": "agt_bad",
            "access_token": leaked_at,
            "scope": leaked_at,
        })
        .to_string(),
        "dot",
        crate::enroll::DEFAULT_MCP_RESOURCE,
        crate::enroll::DEFAULT_MCP_TOKEN_STORE_REF,
        1_800_000_000,
        BOOTSTRAP_FIXTURE,
    )
    .unwrap_err();
    assert!(
        matches!(&err, AgentError::Down(m) if m.contains("refusing to save")),
        "{err}"
    );
}

proptest! {
    #[test]
    fn mcp_exchange_url_always_rejects_query_and_fragment(
        path in "[a-z0-9/_-]{1,24}",
        tail in "[a-zA-Z0-9=&_-]{0,24}",
        sep in prop_oneof![Just("?"), Just("#")],
    ) {
        // Oracle: IC-2 bootstrap URL invariant — no query or fragment allowed.
        let url = format!("https://mcpx.security.cab/{path}{sep}{tail}");
        prop_assert!(crate::enroll::validate_mcp_exchange_url(&url).is_err());
    }

    #[test]
    fn redact_secrets_removes_every_occurrence(
        secret in "[A-Za-z0-9_-]{8,24}",
        prefix in "[a-z ]{0,10}",
        suffix in "[a-z ]{0,10}",
    ) {
        // Oracle: zero-leak invariant — secret never remains after redact_secrets.
        let raw = format!("{prefix}{secret} mid {secret}{suffix}");
        let redacted = crate::enroll::redact_secrets(&raw, &[secret.as_str()]);
        prop_assert!(!redacted.contains(&secret));
        prop_assert!(redacted.contains("[REDACTED]"));
    }
}

#[test]
fn enrolment_refuses_an_unknown_kind_and_a_bad_name() {
    let fake = Fake::new();
    let err = |words: &[&str]| execute(&fake, &argv(words)).unwrap_err();
    assert!(
        matches!(err(&["enroll", "--kind", "robot", "--name", "r2"]), AgentError::Usage(m) if m.contains("generic"))
    );
    assert!(matches!(
        err(&["enroll", "--kind", "muse", "--name", "Muse_7!"]),
        AgentError::Usage(_)
    ));
    assert!(
        matches!(err(&["enroll", "--kind", "muse"]), AgentError::Usage(m) if m.contains("--name"))
    );
    assert!(fake.calls().is_empty());
}

#[test]
fn every_kind_has_a_usable_row() {
    let table = crate::kinds::table();
    let rows = table["kinds"].as_array().unwrap();
    assert!(rows.len() >= 10);
    for kind in crate::kinds::KINDS {
        assert!(
            crate::check_name("kind", kind.name).is_ok(),
            "{}",
            kind.name
        );
        for group in kind.groups {
            assert!(crate::check_name("group", group).is_ok(), "{group}");
        }
        // A connector is addressed by channel; nothing else has a fixed address.
        assert_eq!(
            kind.address.is_some(),
            kind.seat == crate::kinds::Seat::Connector,
            "{}",
            kind.name
        );
    }
    // The kinds the fleet runs today are all enrolable by name.
    for name in [
        "muse",
        "opencode",
        "openchamber",
        "openclaw",
        "grok",
        "dot",
        "duet",
        "claude",
        "chatgpt",
        "antigravity",
    ] {
        assert!(crate::kinds::kind(name).is_some(), "{name}");
    }
}

// ---- fleet shell ----

fn opts() -> Options {
    Options {
        cwd: None,
        build: false,
        timeout: None,
        detach: false,
    }
}

fn words(list: &[&str]) -> Vec<String> {
    argv(list)
}

#[test]
fn a_laptop_command_goes_through_the_laptop_agent_ladder() {
    let plan = shell::plan(
        Target::Laptop,
        "test".into(),
        &words(&["cargo", "test", "-p", "id-core"]),
        &opts(),
    )
    .unwrap();
    assert_eq!(plan.program, "fleet");
    assert_eq!(
        plan.args,
        argv(&[
            "laptop-agent",
            "exec",
            "--timeout",
            "120",
            "--shell",
            "--",
            "cargo test -p id-core"
        ])
    );
}

#[test]
fn a_build_takes_a_lock_slot_and_an_hour() {
    let plan = shell::plan(
        Target::Laptop,
        "test".into(),
        &words(&["cargo", "test", "-p", "id-core"]),
        &Options {
            cwd: Some("/home/user/code/pkgs/id".into()),
            build: true,
            timeout: None,
            detach: false,
        },
    )
    .unwrap();
    assert_eq!(
        &plan.args[..8],
        argv(&[
            "laptop-agent",
            "exec",
            "--cwd",
            "/home/user/code/pkgs/id",
            "--timeout",
            "3600",
            "--shell",
            "--",
        ])
        .as_slice()
    );
    let command = plan.args.last().unwrap();
    assert!(command.starts_with("~/tools/fleet-build-lock sh -c "));
    assert!(command.contains("cargo-target-broker"));
    assert!(command.contains("cargo test -p id-core"));
}

#[test]
fn a_single_string_cargo_command_uses_the_shared_target_lane() {
    let plan = shell::plan(
        Target::Laptop,
        "test".into(),
        &words(&["cargo test -p 'id core'"]),
        &Options {
            build: true,
            ..opts()
        },
    )
    .unwrap();
    let command = plan.args.last().unwrap();
    assert!(command.starts_with("~/tools/fleet-build-lock sh -c "));
    assert!(command.contains("cargo-target-broker"));
    assert!(command.contains("cargo test -p"));
    assert!(command.contains("id core"));
}

#[test]
fn cargo_formatting_does_not_checkout_and_clean_a_shared_target() {
    let plan = shell::plan(
        Target::Laptop,
        "format".into(),
        &words(&["cargo fmt --check"]),
        &Options {
            build: true,
            ..opts()
        },
    )
    .unwrap();
    let command = plan.args.last().unwrap();
    assert!(command.starts_with("~/tools/fleet-build-lock sh -c "));
    assert!(!command.contains("cargo-target-broker"));
    assert!(command.contains("cargo fmt --check"));
}

#[test]
fn toolchain_prefixed_cargo_builds_use_the_shared_target_lane() {
    let plan = shell::plan(
        Target::Laptop,
        "build".into(),
        &words(&["cargo +stable check -p id-core"]),
        &Options {
            build: true,
            ..opts()
        },
    )
    .unwrap();
    let command = plan.args.last().unwrap();
    assert!(command.contains("cargo-target-broker"));
    assert!(command.contains("cargo +stable check -p id-core"));
}

#[test]
fn manifest_selected_cargo_builds_use_the_selected_workspace_lane() {
    let manifest = "/tmp/other-workspace/Cargo.toml";
    let command_text = format!("cargo test --manifest-path {manifest}");
    let plan = shell::plan(
        Target::Laptop,
        "test".into(),
        &words(&[command_text.as_str()]),
        &Options {
            cwd: Some("caller-workspace".into()),
            build: true,
            ..opts()
        },
    )
    .unwrap();
    let command = plan.args.last().unwrap();
    assert!(command.contains("--workspace-cwd"));
    assert!(command.contains("locate-project --workspace --message-format plain --manifest-path"));
    assert!(command.contains(manifest));
}

#[test]
fn shell_builtins_run_in_a_shell_under_the_build_lock() {
    for command in ["exit 0", ":", "ulimit -n"] {
        let plan = shell::plan(
            Target::Laptop,
            "test".into(),
            &words(&[command]),
            &Options {
                build: true,
                ..opts()
            },
        )
        .unwrap();
        let rendered = plan.args.last().unwrap();
        assert!(
            rendered.starts_with("~/tools/fleet-build-lock sh -c "),
            "{command}: {rendered}"
        );
        assert!(rendered.contains(command), "{command}: {rendered}");
    }
}

#[test]
fn a_build_with_environment_assignment_uses_the_shared_target_lane() {
    let plan = shell::plan(
        Target::Laptop,
        "test".into(),
        &words(&["RUST_LOG=debug cargo test"]),
        &Options {
            cwd: Some("pkgs/id".into()),
            build: true,
            ..opts()
        },
    )
    .unwrap();
    let command = plan.args.last().unwrap();
    assert!(command.starts_with("~/tools/fleet-build-lock sh -c "));
    assert!(command.contains("cargo-target-broker"));
    assert!(command.contains("RUST_LOG=debug cargo test"));
}

#[test]
fn a_compound_build_command_uses_one_lock_and_a_shared_workspace_lane() {
    let plan = shell::plan(
        Target::Laptop,
        "test".into(),
        &words(&["cargo test -p 'id core' && cargo clippy -p id-core"]),
        &Options {
            cwd: Some("pkgs/id".into()),
            build: true,
            ..opts()
        },
    )
    .unwrap();
    let command = plan.args.last().unwrap();
    assert!(command.starts_with("~/tools/fleet-build-lock sh -c "));
    assert!(command.contains("cargo-target-broker"));
    assert!(command.contains("checkout --repo \"$repo\" --profile test"));
    assert!(command.contains("cargo test -p"));
}

/// Waits for a spawned test child up to `deadline`, so an
/// environment-specific hang fails fast with diagnostics instead of
/// stalling the suite. Kills and reaps a child that outlives the
/// deadline and returns `None` (#19344, from #14748).
fn wait_with_deadline(
    child: &mut std::process::Child,
    deadline: std::time::Duration,
) -> Option<std::process::ExitStatus> {
    let start = std::time::Instant::now();
    while start.elapsed() < deadline {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status),
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(10)),
            Err(err) => panic!("try_wait on test child failed: {err}"),
        }
    }
    if let Ok(Some(status)) = child.try_wait() {
        return Some(status);
    }
    let _ = child.kill();
    let _ = child.wait();
    None
}

#[test]
fn a_background_cargo_build_holds_its_target_lease_until_exit() {
    let home = home_with_a_recording_lock();
    let tools = home.join("tools");
    let workspace = home.join("workspace");
    std::fs::create_dir_all(&tools).unwrap();
    std::fs::create_dir_all(&workspace).unwrap();
    std::fs::write(workspace.join("Cargo.toml"), "[workspace]\nmembers = []\n").unwrap();

    let cargo = tools.join("cargo");
    std::fs::write(
        &cargo,
        "#!/bin/sh\nif [ \"$1\" = locate-project ]; then printf '%s/Cargo.toml\\n' \"$PWD\"; exit 0; fi\nprintf started > \"$HOME/started\"\nwhile [ ! -e \"$HOME/release\" ]; do sleep 0.01; done\nprintf finished > \"$HOME/finished\"\n",
    )
    .unwrap();
    let broker = tools.join("cargo-target-broker");
    std::fs::write(
        &broker,
        format!(
            "#!/bin/sh\ncase \"$1\" in checkout) printf '{{\"path\":\"{}\",\"lease\":\"lease-1\"}}\\n' ;; checkin) printf '%s\\n' \"$*\" >> \"$HOME/broker.log\" ;; esac\n",
            home.join("target").display()
        ),
    )
    .unwrap();
    use std::os::unix::fs::PermissionsExt;
    for path in [&cargo, &broker] {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    let plan = shell::plan(
        Target::Local,
        "test".into(),
        &words(&["cargo test & exec true"]),
        &Options {
            cwd: Some("workspace".into()),
            build: true,
            ..opts()
        },
    )
    .unwrap();
    let mut child = std::process::Command::new("/bin/sh")
        .arg("-c")
        .arg(&plan.args[1])
        .env("HOME", &home)
        .env(
            "PATH",
            format!(
                "{}:{}",
                tools.display(),
                std::env::var("PATH").unwrap_or_default()
            ),
        )
        .env_remove("CARGO_TARGET_DIR")
        // The nix check sandbox exports CARGO_BUILD_JOBS, which the lock
        // script honours; clear it so the half-the-cores default is tested.
        .env_remove("CARGO_BUILD_JOBS")
        .current_dir(&home)
        .spawn()
        .unwrap();

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while !home.join("started").exists() && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    if !home.join("started").exists() {
        let _ = child.kill();
        let _ = child.wait();
        panic!("background cargo process did not start");
    }
    let checked_in_early = std::fs::read_to_string(home.join("broker.log"))
        .map(|log| !log.is_empty())
        .unwrap_or(false);
    std::fs::write(home.join("release"), "").unwrap();
    let status =
        wait_with_deadline(&mut child, std::time::Duration::from_secs(60)).unwrap_or_else(|| {
            panic!(
                "background build wrapper did not exit within 60s and was killed \
                 (broker.log={:?} started={} finished={})",
                std::fs::read_to_string(home.join("broker.log")).unwrap_or_default(),
                home.join("started").exists(),
                home.join("finished").exists(),
            )
        });
    assert!(
        status.success(),
        "background build wrapper failed: {status}"
    );
    assert!(
        !checked_in_early,
        "target lease returned while Cargo was active"
    );
    assert!(home.join("finished").exists());
    assert_eq!(
        std::fs::read_to_string(home.join("broker.log")).unwrap(),
        "checkin --lease lease-1\n"
    );
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn a_deadline_wait_collects_a_fast_child() {
    let mut child = std::process::Command::new("/bin/sh")
        .arg("-c")
        .arg("exit 0")
        .spawn()
        .unwrap();
    let status = wait_with_deadline(&mut child, std::time::Duration::from_secs(10))
        .expect("a child that exits at once is collected before the deadline");
    assert!(status.success());
}

#[test]
fn a_deadline_wait_kills_and_reaps_a_hung_child() {
    let mut child = std::process::Command::new("/bin/sh")
        .arg("-c")
        .arg("exec sleep 30")
        .spawn()
        .unwrap();
    let start = std::time::Instant::now();
    let outcome = wait_with_deadline(&mut child, std::time::Duration::from_millis(200));
    assert!(
        outcome.is_none(),
        "a sleeping child should hit the deadline"
    );
    assert!(
        start.elapsed() < std::time::Duration::from_secs(10),
        "the deadline wait took {:?}; it must fail fast",
        start.elapsed()
    );
    let reaped = child.try_wait().unwrap();
    assert!(
        reaped.is_some(),
        "the hung child should be killed and reaped"
    );
}

#[test]
fn a_leased_cargo_run_preserves_the_callers_stdin() {
    let home = std::env::temp_dir().join(format!(
        "fleet-agent-stdin-{}-{}",
        std::process::id(),
        NEXT_DIR.fetch_add(1, Ordering::SeqCst)
    ));
    let tools = home.join("tools");
    let workspace = home.join("workspace");
    std::fs::create_dir_all(&tools).unwrap();
    std::fs::create_dir_all(&workspace).unwrap();
    std::fs::write(workspace.join("Cargo.toml"), "[workspace]\nmembers = []\n").unwrap();

    let cargo = tools.join("cargo");
    std::fs::write(
        &cargo,
        "#!/bin/sh\nif [ \"$1\" = locate-project ]; then printf '%s/Cargo.toml\\n' \"$PWD\"; exit 0; fi\ncat > \"$HOME/input.log\"\n",
    )
    .unwrap();
    let broker = tools.join("cargo-target-broker");
    std::fs::write(
        &broker,
        format!(
            "#!/bin/sh\ncase \"$1\" in checkout) printf '{{\"path\":\"{}\",\"lease\":\"lease-1\"}}\\n' ;; checkin) printf '%s\\n' \"$*\" >> \"$HOME/broker.log\" ;; esac\n",
            home.join("target").display()
        ),
    )
    .unwrap();
    use std::os::unix::fs::PermissionsExt;
    for path in [&cargo, &broker] {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let lock = tools.join("fleet-build-lock");
    std::fs::write(&lock, "#!/bin/sh\nexec \"$@\"\n").unwrap();
    std::fs::set_permissions(&lock, std::fs::Permissions::from_mode(0o755)).unwrap();

    let plan = shell::plan(
        Target::Local,
        "run".into(),
        &words(&["cargo run -- -"]),
        &Options {
            cwd: Some("workspace".into()),
            build: true,
            ..opts()
        },
    )
    .unwrap();
    let mut child = std::process::Command::new("/bin/sh")
        .arg("-c")
        .arg(&plan.args[1])
        .env("HOME", &home)
        .env(
            "PATH",
            format!(
                "{}:{}",
                tools.display(),
                std::env::var("PATH").unwrap_or_default()
            ),
        )
        .current_dir(&home)
        .env_remove("CARGO_TARGET_DIR")
        .env_remove("CARGO_BUILD_JOBS")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    use std::io::Write;
    child.stdin.take().unwrap().write_all(b"payload\n").unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        std::fs::read_to_string(home.join("input.log")).unwrap(),
        "payload\n"
    );
    assert_eq!(
        std::fs::read_to_string(home.join("broker.log")).unwrap(),
        "checkin --lease lease-1\n"
    );
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn cargo_lane_classifier_preserves_global_arguments_and_scans_compound_commands() {
    for (command, should_lease) in [
        ("cargo +1.84.1 test", true),
        ("cargo --config net.offline=true check", true),
        ("cargo --manifest-path=../pkgs/id/Cargo.toml test", true),
        ("/usr/bin/cargo +1.84.1 test", true),
        ("cargo --color always check", true),
        ("cargo fmt --check && cargo test", true),
        ("cargo metadata --format-version 1 && cargo build", true),
        ("cargo fmt --package test", false),
        ("cargo help build", false),
    ] {
        let plan = shell::plan(
            Target::Local,
            "test".into(),
            &words(&[command]),
            &Options {
                build: true,
                ..opts()
            },
        )
        .unwrap();
        let line = plan.args.last().unwrap();
        assert_eq!(
            line.contains("cargo-target-broker"),
            should_lease,
            "unexpected lane classification for {command:?}: {line}"
        );
    }
}

#[test]
fn a_just_build_command_uses_the_shared_target_lane() {
    let plan = shell::plan(
        Target::Laptop,
        "test".into(),
        &words(&["just test"]),
        &Options {
            cwd: Some("pkgs/id".into()),
            build: true,
            ..opts()
        },
    )
    .unwrap();
    let command = plan.args.last().unwrap();
    assert!(command.starts_with("~/tools/fleet-build-lock sh -c "));
    assert!(command.contains("cargo-target-broker"));
    assert!(command.contains("checkout --repo \"$repo\" --profile test"));
    assert!(command.contains("just test"));
}

#[test]
fn codespace_build_uses_shared_lane_tools_when_installed() {
    let plan = shell::plan(
        Target::Codespace("dev".into()),
        "test".into(),
        &words(&["cargo test -p id-core"]),
        &Options {
            cwd: Some("pkgs/id".into()),
            build: true,
            ..opts()
        },
    )
    .unwrap();
    assert_eq!(plan.program, "gh");
    let command = plan.args.last().unwrap();
    assert!(command.contains("fleet-build-lock"));
    assert!(command.contains("cargo-target-broker"));
    assert!(command.contains("cd pkgs/id"));
}

/// A HOME whose `tools/fleet-build-lock` logs its arguments, one per
/// line, and then runs them, like the real wrapper's last line.
fn home_with_a_recording_lock() -> PathBuf {
    let home = std::env::temp_dir().join(format!(
        "fleet-agent-lock-{}-{}",
        std::process::id(),
        NEXT_DIR.fetch_add(1, Ordering::SeqCst)
    ));
    let tools = home.join("tools");
    std::fs::create_dir_all(&tools).expect("tools dir");
    let lock = tools.join("fleet-build-lock");
    std::fs::write(
        &lock,
        "#!/bin/sh\nprintf '%s\\n' \"$@\" >> \"$HOME/lock.log\"\nexec \"$@\"\n",
    )
    .expect("write the lock");
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&lock, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    home
}

#[test]
fn fleet_build_lock_routes_manifest_selected_cargo_through_the_target_broker() {
    let home = std::env::temp_dir().join(format!(
        "fleet-agent-direct-lock-{}-{}",
        std::process::id(),
        NEXT_DIR.fetch_add(1, Ordering::SeqCst)
    ));
    let tools = home.join("tools");
    let workspace = home.join("code/pkgs/id");
    let caller = home.join("caller");
    std::fs::create_dir_all(&tools).unwrap();
    std::fs::create_dir_all(&workspace).unwrap();
    std::fs::create_dir_all(&caller).unwrap();
    std::fs::write(workspace.join("Cargo.toml"), "[workspace]\nmembers = []\n").unwrap();

    let cargo = tools.join("cargo");
    std::fs::write(
        &cargo,
        r#"#!/bin/sh
if [ "$1" = locate-project ]; then
  [ "${MOCK_NO_WORKSPACE:-0}" = 1 ] && exit 1
  shift
  while [ "$#" -gt 0 ]; do
    case "$1" in
      --manifest-path) shift; printf '%s\n' "$1"; exit 0 ;;
      --manifest-path=*) printf '%s\n' "${1#--manifest-path=}"; exit 0 ;;
    esac
    shift
  done
  printf '%s/Cargo.toml\n' "$PWD"
  exit 0
fi
printf '%s|%s|%s|%s\n' "$PWD" "$CARGO_TARGET_DIR" "$CARGO_BUILD_JOBS" "$*" > "$HOME/cargo.log"
"#,
    )
    .unwrap();
    let broker = tools.join("cargo-target-broker");
    std::fs::write(
        &broker,
        "#!/bin/sh\nprintf '%s\\n' \"$*\" > \"$HOME/broker.log\"\nshift\nwhile [ \"$#\" -gt 0 ] && [ \"$1\" != -- ]; do shift; done\n[ \"$#\" -gt 0 ] && shift\nCARGO_TARGET_DIR=\"$HOME/leased-target\"\nexport CARGO_TARGET_DIR\nexec \"$@\"\n",
    )
    .unwrap();
    let flock = tools.join("flock");
    std::fs::write(&flock, "#!/bin/sh\nexit 0\n").unwrap();
    let nproc = tools.join("nproc");
    std::fs::write(&nproc, "#!/bin/sh\nprintf '4\\n'\n").unwrap();

    use std::os::unix::fs::PermissionsExt;
    for path in [&cargo, &broker, &flock, &nproc] {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    let lock_script =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fleet-build-lock");
    let manifest = workspace.join("Cargo.toml").display().to_string();
    let output = std::process::Command::new("bash")
        .arg(&lock_script)
        .args([
            "cargo",
            "test",
            "-p",
            "id-core",
            "--manifest-path",
            manifest.as_str(),
        ])
        .env("HOME", &home)
        .env(
            "PATH",
            format!(
                "{}:{}",
                tools.display(),
                std::env::var("PATH").unwrap_or_default()
            ),
        )
        .env_remove("CARGO_TARGET_DIR")
        .env_remove("CARGO_BUILD_JOBS")
        .current_dir(&caller)
        .output()
        .unwrap();

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        std::fs::read_to_string(home.join("broker.log")).unwrap(),
        format!(
            "exec --repo id --profile test --workspace-cwd {} --wait 900 -- cargo test -p id-core --manifest-path {}\n",
            workspace.display(),
            manifest
        )
    );
    assert_eq!(
        std::fs::read_to_string(home.join("cargo.log")).unwrap(),
        format!(
            "{}|{}|2|test -p id-core --manifest-path {}\n",
            caller.display(),
            home.join("leased-target").display(),
            manifest
        )
    );

    // A word resembling a compile action after help/fmt is an argument,
    // not the command. Conversely, global options and toolchain selection
    // must not make a real compile bypass the broker.
    let initial_broker_log = std::fs::read_to_string(home.join("broker.log")).unwrap();
    for args in [
        vec!["cargo", "help", "build"],
        vec!["cargo", "fmt", "--package", "test"],
    ] {
        let output = std::process::Command::new("bash")
            .arg(&lock_script)
            .args(args)
            .env("HOME", &home)
            .env(
                "PATH",
                format!(
                    "{}:{}",
                    tools.display(),
                    std::env::var("PATH").unwrap_or_default()
                ),
            )
            .env_remove("CARGO_TARGET_DIR")
            .env_remove("CARGO_BUILD_JOBS")
            .current_dir(&caller)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            std::fs::read_to_string(home.join("broker.log")).unwrap(),
            initial_broker_log
        );
    }

    let no_workspace = std::process::Command::new("bash")
        .arg(&lock_script)
        .args(["cargo", "install", "some-crate"])
        .env("HOME", &home)
        .env("MOCK_NO_WORKSPACE", "1")
        .env(
            "PATH",
            format!(
                "{}:{}",
                tools.display(),
                std::env::var("PATH").unwrap_or_default()
            ),
        )
        .env_remove("CARGO_TARGET_DIR")
        .env_remove("CARGO_BUILD_JOBS")
        .current_dir(&caller)
        .output()
        .unwrap();
    assert!(
        no_workspace.status.success(),
        "{}",
        String::from_utf8_lossy(&no_workspace.stderr)
    );
    assert_eq!(
        std::fs::read_to_string(home.join("broker.log")).unwrap(),
        initial_broker_log,
        "a registry install outside a workspace must bypass workspace cleanup"
    );
    assert_eq!(
        std::fs::read_to_string(home.join("cargo.log")).unwrap(),
        format!("{}||2|install some-crate\n", caller.display())
    );

    let path_install = std::process::Command::new("bash")
        .arg(&lock_script)
        .args(["cargo", "install", "--path"])
        .arg(&workspace)
        .env("HOME", &home)
        .env(
            "PATH",
            format!(
                "{}:{}",
                tools.display(),
                std::env::var("PATH").unwrap_or_default()
            ),
        )
        .env_remove("CARGO_TARGET_DIR")
        .env_remove("CARGO_BUILD_JOBS")
        .current_dir(&caller)
        .output()
        .unwrap();
    assert!(
        path_install.status.success(),
        "{}",
        String::from_utf8_lossy(&path_install.stderr)
    );
    assert_eq!(
        std::fs::read_to_string(home.join("broker.log")).unwrap(),
        format!(
            "exec --repo id --profile release --workspace-cwd {} --wait 900 -- cargo install --path {}\n",
            workspace.display(),
            workspace.display()
        )
    );
    assert_eq!(
        std::fs::read_to_string(home.join("cargo.log")).unwrap(),
        format!(
            "{}|{}|2|install --path {}\n",
            caller.display(),
            home.join("leased-target").display(),
            workspace.display()
        )
    );

    for (args, expected_profile) in [
        (vec!["cargo", "+1.84.1", "test"], "test"),
        (
            vec!["cargo", "--config", "net.offline=true", "check"],
            "dev",
        ),
    ] {
        let output = std::process::Command::new("bash")
            .arg(&lock_script)
            .args(&args)
            .env("HOME", &home)
            .env(
                "PATH",
                format!(
                    "{}:{}",
                    tools.display(),
                    std::env::var("PATH").unwrap_or_default()
                ),
            )
            .env_remove("CARGO_TARGET_DIR")
            .env_remove("CARGO_BUILD_JOBS")
            .current_dir(&caller)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let log = std::fs::read_to_string(home.join("broker.log")).unwrap();
        let cargo_args = args[1..].join(" ");
        assert_eq!(
            log,
            format!(
                "exec --repo caller --profile {expected_profile} --wait 900 -- cargo {cargo_args}\n"
            )
        );
    }
    let _ = std::fs::remove_dir_all(&home);
}

fn run_local_plan(home: &std::path::Path, plan: &shell::Plan) -> std::process::Output {
    assert_eq!(plan.program, "sh");
    assert_eq!(plan.args[0], "-lc");
    std::process::Command::new("/bin/sh")
        .arg("-c")
        .arg(&plan.args[1])
        .env("HOME", home)
        .env(
            "PATH",
            format!(
                "{}:{}",
                home.join("tools").display(),
                std::env::var("PATH").unwrap_or_default()
            ),
        )
        .env_remove("CARGO_TARGET_DIR")
        .env_remove("CARGO_BUILD_JOBS")
        .current_dir(home)
        .output()
        .expect("sh runs")
}

#[test]
fn a_local_build_runs_every_part_of_the_command_under_the_lock() {
    // Oracle: a real shell and a recording stand-in for the wrapper.
    // Both halves of `a && b` must run, and the lock must have been
    // given the whole command, once.
    let home = home_with_a_recording_lock();
    std::fs::create_dir_all(home.join("work dir")).unwrap();
    let plan = shell::plan(
        Target::Local,
        "test".into(),
        &words(&["echo first && echo second"]),
        &Options {
            cwd: Some("work dir".into()),
            build: true,
            ..opts()
        },
    )
    .unwrap();
    let out = run_local_plan(&home, &plan);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout), "first\nsecond\n");
    let log = std::fs::read_to_string(home.join("lock.log")).unwrap();
    assert_eq!(log, "sh\n-c\necho first && echo second\n");
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn a_manifest_selected_compound_build_leases_the_target_and_keeps_the_caller_cwd() {
    let home = home_with_a_recording_lock();
    let tools = home.join("tools");
    let workspace = home.join("code/pkgs/id");
    let caller = home.join("caller");
    std::fs::create_dir_all(&workspace).unwrap();
    std::fs::create_dir_all(&caller).unwrap();
    std::fs::write(workspace.join("Cargo.toml"), "[workspace]\nmembers = []\n").unwrap();

    let cargo = tools.join("cargo");
    std::fs::write(
        &cargo,
        r#"#!/bin/sh
if [ "$1" = locate-project ]; then
  [ "${MOCK_NO_WORKSPACE:-0}" = 1 ] && exit 1
  shift
  while [ "$#" -gt 0 ]; do
    case "$1" in
      --manifest-path) shift; printf '%s\n' "$1"; exit 0 ;;
      --manifest-path=*) printf '%s\n' "${1#--manifest-path=}"; exit 0 ;;
    esac
    shift
  done
  printf '%s/Cargo.toml\n' "$PWD"
  exit 0
fi
printf '%s|%s|%s\n' "$PWD" "$CARGO_TARGET_DIR" "$*" >> "$HOME/cargo.log"
"#,
    )
    .unwrap();
    let broker = tools.join("cargo-target-broker");
    std::fs::write(
        &broker,
        format!(
            "#!/bin/sh\ncase \"$1\" in checkout) printf '%s\\n' \"$*\" >> \"$HOME/broker.log\"; printf '{{\"path\":\"{}\",\"lease\":\"lease-1\"}}\\n' ;; checkin) printf '%s\\n' \"$*\" >> \"$HOME/broker.log\" ;; esac\n",
            home.join("target").display()
        ),
    )
    .unwrap();
    use std::os::unix::fs::PermissionsExt;
    for path in [&cargo, &broker] {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    let manifest = "../code/pkgs/id/Cargo.toml";
    let command =
        format!("cargo test --manifest-path {manifest} && cargo check --manifest-path {manifest}");
    let plan = shell::plan(
        Target::Local,
        "test".into(),
        &words(&[command.as_str()]),
        &Options {
            cwd: Some("caller".into()),
            build: true,
            ..opts()
        },
    )
    .unwrap();
    let out = run_local_plan(&home, &plan);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let expected = format!(
        "{}|{}|test --manifest-path {manifest}\n{}|{}|check --manifest-path {manifest}\n",
        caller.display(),
        home.join("target").display(),
        caller.display(),
        home.join("target").display()
    );
    assert_eq!(
        std::fs::read_to_string(home.join("cargo.log")).unwrap(),
        expected
    );
    assert_eq!(
        std::fs::read_to_string(home.join("broker.log")).unwrap(),
        format!(
            "checkout --repo id --profile test --workspace-cwd {} --wait 900 --json\ncheckin --lease lease-1\n",
            workspace.display()
        )
    );
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn a_local_direct_build_enters_the_lock_after_selecting_its_workspace() {
    let home = home_with_a_recording_lock();
    std::fs::create_dir_all(home.join("work dir")).unwrap();
    let plan = shell::plan(
        Target::Local,
        "test".into(),
        &words(&["pwd"]),
        &Options {
            cwd: Some("work dir".into()),
            build: true,
            ..opts()
        },
    )
    .unwrap();
    let out = run_local_plan(&home, &plan);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        format!("{}\n", home.join("work dir").display())
    );
    assert_eq!(
        std::fs::read_to_string(home.join("lock.log")).unwrap(),
        "sh\n-c\npwd\n"
    );
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn a_local_build_on_a_host_without_the_lock_still_runs_and_says_so() {
    let home = std::env::temp_dir().join(format!(
        "fleet-agent-nolock-{}-{}",
        std::process::id(),
        NEXT_DIR.fetch_add(1, Ordering::SeqCst)
    ));
    std::fs::create_dir_all(&home).unwrap();
    let plan = shell::plan(
        Target::Local,
        "test".into(),
        &words(&["echo built"]),
        &Options {
            build: true,
            ..opts()
        },
    )
    .unwrap();
    let out = run_local_plan(&home, &plan);
    assert!(out.status.success());
    assert_eq!(String::from_utf8_lossy(&out.stdout), "built\n");
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("no build lock"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn a_local_command_without_build_is_left_alone() {
    // Positive control: no --build, no wrapper.
    let plan = shell::plan(Target::Local, "test".into(), &words(&["echo hi"]), &opts()).unwrap();
    assert_eq!(plan.args, argv(&["-lc", "echo hi"]));
}

#[test]
fn detach_starts_a_job_and_only_on_the_laptop() {
    let detached = Options {
        cwd: None,
        build: false,
        timeout: None,
        detach: true,
    };
    let plan = shell::plan(
        Target::Laptop,
        "t".into(),
        &words(&["nix", "build"]),
        &detached,
    )
    .unwrap();
    assert_eq!(
        plan.args,
        argv(&["laptop-agent", "run", "--shell", "--", "nix build"])
    );
    assert!(matches!(
        shell::plan(
            Target::Local,
            "t".into(),
            &words(&["nix", "build"]),
            &detached
        ),
        Err(AgentError::Usage(_))
    ));
}

#[test]
fn no_command_opens_a_shell_and_build_flags_then_make_no_sense() {
    let plan = shell::plan(Target::Laptop, "t".into(), &[], &opts()).unwrap();
    assert_eq!(
        (plan.program.as_str(), plan.args),
        ("fleet", argv(&["proxy", "ssh", "--"]))
    );
    let plan = shell::plan(Target::Codespace("cs-1".into()), "t".into(), &[], &opts()).unwrap();
    assert_eq!(
        (plan.program.as_str(), plan.args),
        ("gh", argv(&["codespace", "ssh", "-c", "cs-1"]))
    );
    let build = Options {
        cwd: None,
        build: true,
        timeout: None,
        detach: false,
    };
    assert!(matches!(
        shell::plan(Target::Laptop, "t".into(), &[], &build),
        Err(AgentError::Usage(_))
    ));
}

#[test]
fn a_tilde_is_quoted_so_the_far_shell_does_not_expand_it() {
    // Found by the property test below: a bare `~` came back as the
    // home directory. Oracle: POSIX tilde expansion applies to an
    // unquoted leading tilde only.
    assert_eq!(shell::sh_quote("~"), "'~'");
    assert_eq!(shell::sh_quote("~/tools/x"), "'~/tools/x'");
    assert_eq!(shell::sh_quote("a~b"), "'a~b'");
    // Positive control: a word with none of it stays bare.
    assert_eq!(shell::sh_quote("pkgs/id"), "pkgs/id");
}

#[test]
fn a_single_word_is_a_shell_string_and_several_words_are_quoted() {
    assert_eq!(
        shell::shell_string(&words(&["cd pkgs/id && cargo test"])),
        "cd pkgs/id && cargo test"
    );
    assert_eq!(
        shell::shell_string(&words(&["echo", "two words", "it's"])),
        "echo 'two words' 'it'\\''s'"
    );
}

fn config() -> fleet_config::Config {
    fleet_config::Config::default()
}

#[test]
fn auto_on_the_laptop_runs_here_without_probing() {
    let fake = Fake::new();
    fake.set_env("FLEET_LOCATION", "laptop");
    let (target, because) = shell::resolve(&config(), &fake, "auto", None, None).unwrap();
    assert_eq!(target, Target::Local);
    assert!(because.contains("laptop"));
    assert!(fake.calls().is_empty());
}

#[test]
fn auto_elsewhere_prefers_the_laptop_then_a_codespace_then_here() {
    let fake = Fake::new();
    fake.on("fleet laptop-agent health", vec![ok(json!({"ok": true}))]);
    assert_eq!(
        shell::resolve(&config(), &fake, "auto", None, None)
            .unwrap()
            .0,
        Target::Laptop
    );

    let fake = Fake::new();
    fake.on("fleet laptop-agent health", vec![fail(3, "no leg answered")]).on(
        "gh codespace list",
        vec![ok(json!([{"name": "sleepy", "state": "Shutdown"}, {"name": "awake", "state": "Available"}]))],
    );
    assert_eq!(
        shell::resolve(&config(), &fake, "auto", None, None)
            .unwrap()
            .0,
        Target::Codespace("awake".to_string()),
        "a running codespace is preferred over the first listed"
    );

    let fake = Fake::new();
    fake.on(
        "fleet laptop-agent health",
        vec![fail(3, "no leg answered")],
    )
    .on("gh codespace list", vec![fail(1, "HTTP 403")]);
    let (target, because) = shell::resolve(&config(), &fake, "auto", None, None).unwrap();
    assert_eq!(target, Target::Local);
    assert!(because.contains("running here"), "{because}");
}

#[test]
fn an_explicit_target_is_never_swapped_for_another() {
    let fake = Fake::new();
    fake.on(
        "fleet laptop-agent health",
        vec![fail(3, "no leg answered")],
    );
    // Asked for the laptop while it is down: still the laptop, so the caller
    // sees the failure instead of a build quietly running in a sandbox.
    assert_eq!(
        shell::resolve(&config(), &fake, "laptop", None, None)
            .unwrap()
            .0,
        Target::Laptop
    );
    assert!(fake.calls().is_empty(), "an explicit target is not probed");
    // Asked for a codespace when there is none: an error, not a fallback.
    let fake = Fake::new();
    fake.on("gh codespace list", vec![ok(json!([]))]);
    assert!(matches!(
        shell::resolve(&config(), &fake, "codespace", None, None),
        Err(AgentError::Down(_))
    ));
}

#[test]
fn the_environment_can_pin_auto_and_a_bad_pin_is_refused() {
    let fake = Fake::new();
    fake.set_env("FLEET_SHELL_TARGET", "local");
    assert_eq!(
        shell::resolve(&config(), &fake, "auto", None, None)
            .unwrap()
            .0,
        Target::Local
    );
    fake.set_env("FLEET_SHELL_TARGET", "moon");
    assert!(matches!(
        shell::resolve(&config(), &fake, "auto", None, None),
        Err(AgentError::Usage(_))
    ));
    // An explicit --target wins over the environment.
    assert_eq!(
        shell::resolve(&config(), &fake, "laptop", None, None)
            .unwrap()
            .0,
        Target::Laptop
    );
}

#[test]
fn shell_runs_the_plan_or_prints_it() {
    let fake = Fake::new();
    fake.set_env("FLEET_LOCATION", "sandbox");
    fake.on("fleet laptop-agent health", vec![ok(json!({"ok": true}))]);
    let printed = shell::run(
        &config(),
        &fake,
        &argv(&["--print", "--build", "--", "cargo", "check"]),
    )
    .unwrap();
    match printed {
        shell::Done::Printed(plan) => {
            assert_eq!(plan["target"], "laptop");
            let command = plan["args"][6].as_str().unwrap();
            assert!(command.starts_with("~/tools/fleet-build-lock sh -c "));
            assert!(command.contains("cargo-target-broker"));
            assert!(command.contains("cargo check"));
        }
        shell::Done::Ran(_) => panic!("--print must not run"),
        shell::Done::PrintedCode(_, _) => panic!("--print must not run"),
    }
    assert!(fake.attached.borrow().is_empty());
    let ran = shell::run(&config(), &fake, &argv(&["--", "uname", "-a"])).unwrap();
    assert!(matches!(ran, shell::Done::Ran(0)));
    assert_eq!(
        fake.attached.borrow().as_slice(),
        ["fleet laptop-agent exec --timeout 120 --shell -- uname -a"]
    );
    // A word before `--` is a mistake, not a command.
    assert!(matches!(
        shell::run(&config(), &fake, &argv(&["uname"])),
        Err(AgentError::Usage(_))
    ));
}

#[test]
fn an_actions_plan_is_the_placement_dispatch() {
    let plan = shell::plan(
        Target::Actions("dezren39/fleet".to_string()),
        "test".into(),
        &words(&["cargo", "test", "-p", "fleet-agent"]),
        &opts(),
    )
    .unwrap();
    assert_eq!(plan.program, "fleet");
    assert_eq!(
        plan.args,
        argv(&[
            "queue",
            "dispatch",
            "--repo",
            "dezren39/fleet",
            "--command",
            "cargo test -p fleet-agent",
            "--dispatch",
            "--json",
        ])
    );
    let printed = plan.to_json();
    assert_eq!(printed["target"], "actions");
    assert_eq!(printed["repo"], "dezren39/fleet");
    // No shell to open, no host build lock, no runner cwd.
    assert!(matches!(
        shell::plan(
            Target::Actions("dezren39/fleet".into()),
            "t".into(),
            &[],
            &opts()
        ),
        Err(AgentError::Usage(_))
    ));
    assert!(matches!(
        shell::plan(
            Target::Actions("dezren39/fleet".into()),
            "t".into(),
            &words(&["true"]),
            &Options {
                build: true,
                ..opts()
            },
        ),
        Err(AgentError::Usage(_))
    ));
    assert!(matches!(
        shell::plan(
            Target::Actions("dezren39/fleet".into()),
            "t".into(),
            &words(&["true"]),
            &Options {
                cwd: Some("/tmp".into()),
                ..opts()
            },
        ),
        Err(AgentError::Usage(_))
    ));
}

#[test]
fn actions_resolution_takes_the_flag_then_the_checkout_origin() {
    let fake = Fake::new();
    let (target, _) = shell::resolve(
        &config(),
        &fake,
        "actions",
        None,
        Some("dezren39/fleet".into()),
    )
    .unwrap();
    assert_eq!(target, Target::Actions("dezren39/fleet".to_string()));
    assert!(fake.calls().is_empty(), "an explicit --repo is not probed");

    // No flag: the checkout's origin, in either URL shape.
    for url in [
        "git@github.com:developing-today/code.git\n",
        "https://github.com/developing-today/code.git\n",
    ] {
        let fake = Fake::new();
        fake.on(
            "git remote get-url origin",
            vec![Out {
                code: 0,
                stdout: url.to_string(),
                stderr: String::new(),
            }],
        );
        let (target, _) = shell::resolve(&config(), &fake, "actions", None, None).unwrap();
        assert_eq!(target, Target::Actions("developing-today/code".to_string()));
    }

    // No flag and no usable origin: a clear refusal, never a guess.
    let fake = Fake::new();
    fake.on("git remote get-url origin", vec![fail(128, "no remote")]);
    assert!(matches!(
        shell::resolve(&config(), &fake, "actions", None, None),
        Err(AgentError::Down(_))
    ));
    // A malformed --repo is a usage error.
    let fake = Fake::new();
    assert!(matches!(
        shell::resolve(&config(), &fake, "actions", None, Some("noslash".into())),
        Err(AgentError::Usage(_))
    ));
    // auto never picks actions, even with a repo at hand.
    let fake = Fake::new();
    fake.set_env("FLEET_LOCATION", "laptop");
    assert_eq!(
        shell::resolve(
            &config(),
            &fake,
            "auto",
            None,
            Some("dezren39/fleet".into())
        )
        .unwrap()
        .0,
        Target::Local
    );
}

#[test]
fn an_actions_run_dispatches_waits_and_reports_the_verdict() {
    let fake = Fake::new();
    fake.on(
        "fleet queue dispatch",
        vec![ok(json!({"handle": "fp_test", "state": "queued", "run_url": "https://example.invalid/runs/1"}))],
    )
    .on(
        "fleet queue session result",
        vec![ok(json!({"handle": "fp_test", "state": "succeeded", "terminal": true, "run_url": "https://example.invalid/runs/1"}))],
    );
    let done = shell::run(
        &config(),
        &fake,
        &argv(&[
            "--target",
            "actions",
            "--repo",
            "dezren39/fleet",
            "--",
            "cargo",
            "test",
        ]),
    )
    .unwrap();
    match done {
        shell::Done::PrintedCode(record, code) => {
            assert_eq!(code, 0);
            assert_eq!(record["state"], "succeeded");
            assert_eq!(record["handle"], "fp_test");
        }
        _ => panic!("an actions run prints its record with the verdict code"),
    }
    assert!(fake.called("fleet queue dispatch --repo dezren39/fleet"));
    assert!(fake.called("fleet queue session result fp_test --json"));
    assert!(
        fake.attached.borrow().is_empty(),
        "nothing is attached locally"
    );

    // A failed run is exit 1, with the same record shape.
    let fake = Fake::new();
    fake.on(
        "fleet queue dispatch",
        vec![ok(json!({"handle": "fp_bad", "state": "queued"}))],
    )
    .on(
        "fleet queue session result",
        vec![ok(
            json!({"handle": "fp_bad", "state": "failed", "terminal": true}),
        )],
    );
    let done = shell::run(
        &config(),
        &fake,
        &argv(&[
            "--target",
            "actions",
            "--repo",
            "dezren39/fleet",
            "--",
            "cargo",
            "test",
        ]),
    )
    .unwrap();
    assert!(matches!(done, shell::Done::PrintedCode(_, 1)));
}

#[test]
fn an_actions_detach_returns_the_handle_without_waiting() {
    let fake = Fake::new();
    fake.on(
        "fleet queue dispatch",
        vec![ok(
            json!({"handle": "fp_away", "state": "dispatched", "run_url": null}),
        )],
    );
    let done = shell::run(
        &config(),
        &fake,
        &argv(&[
            "--target",
            "actions",
            "--repo",
            "dezren39/fleet",
            "--detach",
            "--",
            "cargo",
            "build",
        ]),
    )
    .unwrap();
    match done {
        shell::Done::Printed(record) => {
            assert_eq!(record["handle"], "fp_away");
            assert!(record["note"].as_str().unwrap().contains("session result"));
        }
        _ => panic!("a detached actions run prints the dispatch record"),
    }
    assert!(!fake.called("session result"), "detach never polls");
}

#[test]
fn an_actions_wait_that_expires_names_the_reconnect() {
    let fake = Fake::new();
    fake.on(
        "fleet queue dispatch",
        vec![ok(json!({"handle": "fp_slow", "state": "queued"}))],
    )
    .on(
        "fleet queue session result",
        vec![ok(
            json!({"handle": "fp_slow", "state": "running", "terminal": false}),
        )],
    );
    // A zero budget: the first non-terminal answer is already late.
    let err = shell::run(
        &config(),
        &fake,
        &argv(&[
            "--target",
            "actions",
            "--repo",
            "dezren39/fleet",
            "--timeout",
            "0",
            "--",
            "cargo",
            "test",
        ]),
    );
    match err {
        Err(AgentError::Down(msg)) => {
            assert!(msg.contains("fp_slow"), "{msg}");
            assert!(msg.contains("session result"), "{msg}");
        }
        Err(e) => panic!("expected a Down error naming the reconnect, got: {e}"),
        Ok(_) => panic!("expected a Down error naming the reconnect, got a result"),
    }
}

#[test]
fn the_targets_listing_names_actions_and_its_reachability() {
    let fake = Fake::new();
    fake.set_env("FLEET_LOCATION", "laptop");
    fake.on(
        "fleet queue surfaces",
        vec![ok(
            json!({"surfaces": [{"id": "x", "kind": "github-actions"}]}),
        )],
    );
    let done = shell::run(&config(), &fake, &argv(&["targets"])).unwrap();
    match done {
        shell::Done::Printed(listing) => {
            let actions = listing["targets"]
                .as_array()
                .unwrap()
                .iter()
                .find(|t| t["target"] == "actions")
                .expect("actions is listed");
            assert_eq!(actions["reachable"], true);
        }
        _ => panic!("targets prints its listing"),
    }
}

proptest! {
    /// A quoted word, handed to a real shell, comes back unchanged.
    #[test]
    fn sh_quote_survives_a_real_shell(word in "[ -~]{0,24}") {
        let line = format!("printf '%s' {}", shell::sh_quote(&word));
        let out = std::process::Command::new("sh").arg("-c").arg(&line).output().expect("sh runs");
        prop_assert!(out.status.success(), "sh rejected: {}", line);
        prop_assert_eq!(String::from_utf8_lossy(&out.stdout).into_owned(), word);
    }
}

// ---- review fixes: recheck, reservation, pagination, refill, carried flags ----

fn open_issue(number: u64, labels: &[&str]) -> Value {
    let mut v = issue(number, labels);
    v["state"] = json!("open");
    v
}

#[test]
fn a_listed_issue_that_was_held_since_is_dropped_and_the_next_free_one_is_handed_out() {
    // Oracle: AGENTS.md's hold rule — a human hold wins whenever it is
    // set. #900 was free when listed and carries `held` now.
    let fake = Fake::new();
    fake.on(INBOX, vec![empty_inbox()])
        .on(CLAIM, vec![no_claim()])
        .on("issues/900", vec![ok(open_issue(900, &["now", "held"]))])
        .on("issues/901", vec![ok(open_issue(901, &["now"]))]);
    fake.seed(vec![
        entry(900, 2, 10),
        entry(901, 2, 11),
        entry(902, 2, 12),
        entry(903, 2, 13),
        entry(904, 2, 14),
    ]);
    let (out, code) = run(&fake, &["next", "--agent", "muse-3"]);
    assert_eq!(code, EXIT_OK);
    assert_eq!(out["rung"], "shortlist");
    assert_eq!(out["task"]["issue"], 901);
    assert_eq!(out["task"]["rechecked"], true);
    // The held entry is gone from the list and was never the task.
    let list = shortlist::load(&fake.shortlist_path()).unwrap();
    assert!(!list.has("developing-today/code", 900));
    assert_eq!(list.entries.len(), 3);
}

#[test]
fn a_listed_issue_that_closed_or_was_claimed_is_not_handed_out() {
    let fake = Fake::new();
    fake.on(INBOX, vec![empty_inbox()])
        .on(CLAIM, vec![no_claim()])
        .on(
            "issues/900",
            vec![ok({
                let mut v = issue(900, &["now"]);
                v["state"] = json!("closed");
                v
            })],
        )
        .on(
            "issues/901",
            vec![ok(open_issue(901, &["now", "status/in-progress"]))],
        )
        .on("issues/902", vec![ok(open_issue(902, &["priority/high"]))]);
    // Seven entries: dropping two leaves the list above its low-water
    // mark, so the run keeps taking and is not made the filler.
    fake.seed((900..907u64).map(|n| entry(n, 2, n)).collect());
    let (out, _) = run(&fake, &["next", "--agent", "muse-3"]);
    assert_eq!(out["rung"], "shortlist");
    assert_eq!(out["task"]["issue"], 902);
    // The entry carries today's labels, so its rank is today's too.
    assert_eq!(out["task"]["rank"], 3);
    assert_eq!(out["task"]["labels"], json!(["priority/high"]));
}

#[test]
fn when_github_cannot_be_asked_the_listed_issue_is_handed_out_and_says_it_was_not_rechecked() {
    let fake = Fake::new();
    fake.on(INBOX, vec![empty_inbox()])
        .on(CLAIM, vec![no_claim()])
        .on("gh api", vec![fail(1, "gh: no network")]);
    fake.seed(vec![
        entry(900, 2, 10),
        entry(901, 2, 11),
        entry(902, 2, 12),
        entry(903, 2, 13),
    ]);
    let (out, code) = run(&fake, &["next", "--agent", "muse-3"]);
    assert_eq!(code, EXIT_OK);
    assert_eq!(out["task"]["issue"], 900);
    assert_eq!(out["task"]["rechecked"], false);
    assert!(
        out["task"]["recheck_note"]
            .as_str()
            .unwrap()
            .contains("Read the issue for a hold"),
        "{}",
        out["task"]
    );
}

#[test]
fn a_run_of_stale_entries_gives_way_to_the_priority_rung() {
    // The first five listed issues have closed. After five in a row
    // the rung stops and says what it dropped; priority still finds
    // work. Twelve entries keep the list above its low-water mark.
    let fake = Fake::new();
    let closed = |n: u64| {
        let mut v = issue(n, &["now"]);
        v["state"] = json!("closed");
        ok(v)
    };
    fake.on(INBOX, vec![empty_inbox()])
        .on(CLAIM, vec![no_claim()]);
    for n in 900..905u64 {
        fake.on(&format!("issues/{n}"), vec![closed(n)]);
    }
    fake.on("labels=now", vec![ok(json!([issue(557, &["now"])]))])
        .on("gh api", vec![ok(json!([]))]);
    fake.seed((900..912u64).map(|n| entry(n, 2, n)).collect());
    let (out, code) = run(&fake, &["next", "--agent", "muse-3"]);
    assert_eq!(code, EXIT_OK);
    assert_eq!(out["rung"], "priority");
    assert_eq!(out["task"]["issue"], 557);
    let shortlist_try = out["tried"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["rung"] == "shortlist")
        .unwrap();
    assert_eq!(shortlist_try["result"], "empty");
    let why = shortlist_try["why"].as_str().unwrap();
    assert!(why.contains("#900 dropped: it is closed"), "{why}");
    assert_eq!(why.matches("dropped").count(), 5, "{why}");
}

#[test]
fn when_dropping_stale_entries_leaves_the_list_low_this_run_refills_it() {
    let fake = Fake::new();
    fake.on(INBOX, vec![empty_inbox()])
        .on(CLAIM, vec![no_claim()])
        .on(
            "issues/900",
            vec![ok({
                let mut v = issue(900, &["now"]);
                v["state"] = json!("closed");
                v
            })],
        )
        .on("gh api", vec![ok(json!([]))]);
    // Four entries: one drop leaves three, the low-water mark.
    fake.seed((900..904u64).map(|n| entry(n, 2, n)).collect());
    let (out, _) = run(&fake, &["next", "--agent", "muse-3"]);
    assert_eq!(out["rung"], "refill");
    assert_eq!(out["task"]["dropped"], "#900 dropped: it is closed");
    // The three entries that were not read stay listed.
    assert_eq!(
        shortlist::load(&fake.shortlist_path())
            .unwrap()
            .entries
            .len(),
        3
    );
}

#[test]
fn a_host_with_only_a_little_eligible_work_does_it_and_does_not_refill_for_ever() {
    // The review's case: one eligible issue exists. The fill leaves the
    // list under the low-water mark; the next run must take the issue.
    let fake = Fake::new();
    fake.on(INBOX, vec![empty_inbox()])
        .on(CLAIM, vec![no_claim()])
        .on("issues/557", vec![ok(open_issue(557, &["now"]))])
        .on("labels=now", vec![ok(json!([issue(557, &["now"])]))])
        .on("gh api", vec![ok(json!([]))]);
    let (first, _) = run(&fake, &["next", "--agent", "muse-3"]);
    assert_eq!(first["rung"], "refill");
    let (filled, _) = run(&fake, &["shortlist", "fill", "--agent", "muse-3"]);
    assert_eq!(filled["added"], 1);
    assert_eq!(filled["count"], 1);
    // One entry is under the low-water mark of three, and still:
    let (second, _) = run(&fake, &["next", "--agent", "muse-3"]);
    assert_eq!(second["rung"], "shortlist");
    assert_eq!(second["task"]["issue"], 557);
    // With the list empty just after a fill, the run looks further
    // down the ladder; it is not made the filler again.
    let (third, code) = run(&fake, &["next", "--agent", "muse-3"]);
    assert_ne!(third["rung"], "refill");
    assert_eq!(code, EXIT_NO_WORK);
    // Positive control: once the window has passed, a low list is
    // refilled again.
    fake.now.set(fake.now.get() + shortlist::REFILL_FRESH_SECS);
    let (later, _) = run(&fake, &["next", "--agent", "muse-3"]);
    assert_eq!(later["rung"], "refill");
}

#[test]
fn a_rank_is_read_past_its_first_page_when_that_page_holds_nothing_free() {
    // Thirty held issues fill page one of `now`; the free one is on
    // page two. A short page ends the rank: no page three is asked.
    let fake = Fake::new();
    let held: Vec<Value> = (100..130u64).map(|n| issue(n, &["now", "held"])).collect();
    fake.on(
        "labels=now&per_page=30&sort=created&direction=asc&page=2",
        vec![ok(json!([issue(557, &["now"])]))],
    )
    .on("labels=now", vec![ok(Value::Array(held))])
    .on("gh api", vec![ok(json!([]))]);
    let found = crate::next::candidates(&fake, "developing-today/code", 10).unwrap();
    assert_eq!(found.iter().map(|e| e.issue).collect::<Vec<_>>(), vec![557]);
    let now_pages = fake
        .calls()
        .iter()
        .filter(|c| c.contains("labels=now&"))
        .count();
    assert_eq!(now_pages, 2);
    // A rank whose first page is short is asked once.
    assert_eq!(
        fake.calls()
            .iter()
            .filter(|c| c.contains("labels=expedite&"))
            .count(),
        1
    );
}

#[test]
fn a_rank_that_never_ends_is_read_a_bounded_number_of_pages() {
    let fake = Fake::new();
    let held: Vec<Value> = (100..130u64).map(|n| issue(n, &["now", "held"])).collect();
    fake.on("gh api", vec![ok(Value::Array(held))]);
    let found = crate::next::candidates(&fake, "developing-today/code", 10).unwrap();
    assert!(found.is_empty());
    // Ten ranked labels, five pages each at most.
    assert_eq!(count_calls(&fake, "fleet gh api repos/"), 50);
}

#[test]
fn follow_up_commands_carry_the_list_repo_and_profile_the_caller_chose() {
    let fake = Fake::new();
    let list = fake.dir.join("my list.json");
    let list_text = list.to_str().unwrap().to_string();
    fake.on(INBOX, vec![empty_inbox()])
        .on(CLAIM, vec![no_claim()])
        .on("gh api", vec![ok(json!([]))]);
    let (out, _) = run(
        &fake,
        &[
            "next",
            "--agent",
            "muse-3",
            "--repo",
            "developing-today/opencode",
            "--shortlist",
            &list_text,
        ],
    );
    assert_eq!(out["rung"], "refill");
    let quoted = shell::sh_quote(&list_text);
    let lane = crate::next::default_lane("muse-3");
    assert!(quoted.starts_with('\''), "a path with a space is quoted");
    let then: Vec<String> = out["then"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l.as_str().unwrap().to_string())
        .collect();
    assert_eq!(
        then[0],
        format!(
            "fleet agent shortlist fill --agent muse-3 --repo developing-today/opencode --shortlist {quoted}"
        )
    );
    assert!(
        then[1].contains(&format!("--shortlist {quoted}")),
        "{}",
        then[1]
    );
    assert_eq!(
        then[2],
        format!(
            "fleet agent next --agent muse-3 --lane {lane} --repo developing-today/opencode --shortlist {quoted}"
        )
    );
    // The marker went into the chosen file, not the default one.
    assert!(shortlist::load(&list).unwrap().refill.is_some());
    assert!(!fake.shortlist_path().exists());
    // Positive control: with nothing chosen, nothing is carried.
    let plain = Fake::new();
    plain
        .on(INBOX, vec![empty_inbox()])
        .on(CLAIM, vec![no_claim()])
        .on("gh api", vec![ok(json!([]))]);
    let (out, _) = run(&plain, &["next", "--agent", "muse-3"]);
    assert_eq!(
        out["then"][2],
        format!("fleet agent next --agent muse-3 --lane {lane}")
    );
}

#[test]
fn follow_up_commands_carry_the_callers_restrictions_and_disabled_rungs() {
    // Oracle (#22065): a continuation command must preserve the
    // caller's persistent selection restrictions and disabled rungs,
    // with the existing shell quoting, so following `then` behaves
    // like the pickup that produced it. The time-varying
    // --remaining-budget-minutes snapshot is NOT carried.
    let fake = Fake::new();
    fake.on(INBOX, vec![empty_inbox()])
        .on(CLAIM, vec![no_claim()])
        .on("gh api", vec![ok(json!([]))]);
    let (out, _) = run(
        &fake,
        &[
            "next",
            "--agent",
            "muse-3",
            "--filter",
            "repo = code",
            "--queue",
            "fleet",
            "--pool",
            "high",
            "--platform",
            "linux",
            "--model-provider",
            "meta",
            "--model-id",
            "muse",
            "--no-priority",
            "--remaining-budget-minutes",
            "30",
        ],
    );
    assert_eq!(out["rung"], "refill");
    let lane = crate::next::default_lane("muse-3");
    let again = out["then"][2].as_str().unwrap().to_string();
    assert_eq!(
        again,
        format!(
            "fleet agent next --agent muse-3 --lane {lane} --filter 'repo = code' \
             --queue fleet --pool high --platform linux --model-provider meta \
             --model-id muse --no-priority"
        )
    );
    assert!(
        !again.contains("--remaining-budget-minutes"),
        "a stale budget snapshot must not ride into the continuation: {again}"
    );
}

#[test]
fn runs_at_the_same_moment_never_reserve_the_same_issue() {
    // Oracle: eight candidates, twelve concurrent reservations on one
    // file. Each issue is handed to at most one run, all eight are
    // handed out, and the four runs left over get nothing.
    let dir = std::env::temp_dir().join(format!(
        "fleet-agent-reserve-{}-{}",
        std::process::id(),
        NEXT_DIR.fetch_add(1, Ordering::SeqCst)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("shortlist.json");
    let found: Vec<Entry> = (1..=8u64).map(|n| entry(n, 2, n)).collect();
    let picks: Vec<Option<u64>> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..12)
            .map(|i| {
                let file = &file;
                let found = &found;
                scope.spawn(move || {
                    shortlist::reserve(file, 1_800_000_000, &format!("run-{i}"), found)
                        .expect("reserve")
                        .map(|e| e.issue)
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let mut taken: Vec<u64> = picks.iter().flatten().copied().collect();
    taken.sort_unstable();
    assert_eq!(taken, (1..=8u64).collect::<Vec<_>>());
    assert_eq!(picks.iter().filter(|p| p.is_none()).count(), 4);
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- the bridge leg is checked as an agent, not by the public health page ----
//
// Oracle: the review's case. `fleet bridge health` answers anyone; a
// seat that cannot resolve the fleet token must not be told its push
// rung works.

const NO_TOKEN: &str = "secret 'message-bridge.fleet-token' could not be resolved";

#[test]
fn doctor_reads_the_mailbox_as_the_agent_and_a_seat_without_the_token_is_not_ok() {
    let fake = Fake::new();
    // The service is up, and would answer a health check.
    fake.on("fleet bridge health", vec![ok(json!({"ok": true}))])
        .on("fleet bridge inbox", vec![fail(3, NO_TOKEN)])
        .on(
            "fleet queue health",
            vec![fail(3, "queue broker unreachable")],
        )
        .on("fleet gh api", vec![fail(3, "no token")])
        .on("gh api", vec![fail(1, "gh: not signed in")])
        .on(
            "fleet laptop-agent health",
            vec![fail(3, "no leg answered")],
        );
    let (out, code) = run(&fake, &["doctor", "--agent", "muse-7"]);
    // No intake leg answers: that is exit 3, not a healthy seat.
    assert_eq!(code, EXIT_DOWN);
    assert_eq!(out["rungs"]["push"], false);
    assert_eq!(out["legs"][0]["leg"], "bridge");
    assert_eq!(out["legs"][0]["ok"], false);
    assert!(
        out["legs"][0]["detail"]
            .as_str()
            .unwrap()
            .contains("fleet-token"),
        "{}",
        out["legs"][0]
    );
    // The probe read the mailbox without taking anything, and never
    // used the public health page.
    assert!(fake.called("fleet bridge inbox --agent muse-7 --limit 1"));
    assert!(!fake.called("--take"));
    assert!(!fake.called("fleet bridge health"));
}

#[test]
fn doctor_with_a_readable_mailbox_reports_the_push_rung() {
    let fake = Fake::new();
    fake.on("fleet bridge inbox", vec![empty_inbox()])
        .on(
            "fleet queue health",
            vec![fail(3, "queue broker unreachable")],
        )
        .on("fleet gh api", vec![fail(3, "no token")])
        .on("gh api", vec![fail(1, "gh: not signed in")])
        .on(
            "fleet laptop-agent health",
            vec![fail(3, "no leg answered")],
        );
    let (out, code) = run(&fake, &["doctor", "--agent", "muse-7"]);
    assert_eq!(code, EXIT_OK);
    assert_eq!(out["rungs"]["push"], true);
    assert_eq!(out["legs"][0]["detail"], "the mailbox answers");
}

#[test]
fn doctor_names_the_hosted_door_when_the_queue_leg_answers_through_it() {
    // Oracle (#17074 item 3): the queue health answer names the
    // hosted door as its route, so doctor's queue leg reports the
    // door as its route — an off-tailnet seat can see which door
    // its queue leg actually runs on.
    let fake = Fake::new();
    fake.on("fleet bridge inbox", vec![fail(3, NO_TOKEN)])
        .on(
            "fleet queue health",
            vec![Out {
                code: 0,
                stdout: "project: devtoday (resolved via bitwarden)\n\
                         route: hosted door (https://fleet-hosted.developing-today.workers.dev)\n"
                    .to_string(),
                stderr: String::new(),
            }],
        )
        .on("fleet gh api", vec![fail(3, "no token")])
        .on("gh api", vec![fail(1, "gh: not signed in")])
        .on(
            "fleet laptop-agent health",
            vec![fail(3, "no leg answered")],
        );
    let (out, code) = run(&fake, &["doctor", "--agent", "muse-7"]);
    assert_eq!(code, EXIT_OK);
    assert_eq!(out["rungs"]["queue"], true);
    assert_eq!(out["legs"][1]["leg"], "queue");
    assert_eq!(out["legs"][1]["ok"], true);
    assert_eq!(out["legs"][1]["route"], "hosted");
    assert!(
        out["legs"][1]["detail"]
            .as_str()
            .unwrap()
            .contains("hosted door"),
        "{}",
        out["legs"][1]
    );
}

#[test]
fn doctor_without_an_agent_name_does_not_claim_the_push_rung() {
    let fake = Fake::new();
    fake.on("fleet bridge health", vec![ok(json!({"ok": true}))])
        .on(
            "fleet queue health",
            vec![fail(3, "queue broker unreachable")],
        )
        .on(
            "fleet gh api",
            vec![ok(json!({"rate": {"remaining": 4000}}))],
        )
        .on(
            "fleet laptop-agent health",
            vec![fail(3, "no leg answered")],
        );
    let (out, code) = run(&fake, &["doctor"]);
    // GitHub answers, so the seat has an intake leg.
    assert_eq!(code, EXIT_OK);
    assert_eq!(out["agent"], Value::Null);
    assert_eq!(out["rungs"]["push"], false);
    assert_eq!(out["rungs"]["priority"], true);
    assert!(
        out["legs"][0]["detail"]
            .as_str()
            .unwrap()
            .contains("no agent name is known"),
        "{}",
        out["legs"][0]
    );
}

#[test]
fn a_dry_run_enrolment_checks_the_mailbox_without_registering() {
    let fake = Fake::new();
    fake.on("fleet bridge health", vec![ok(json!({"ok": true}))])
        .on("fleet bridge inbox", vec![fail(3, NO_TOKEN)])
        .on("fleet ", vec![fail(3, "unreachable")])
        .on("gh ", vec![fail(1, "x")]);
    let (out, _) = run(
        &fake,
        &["enroll", "--kind", "muse", "--name", "muse-7", "--dry-run"],
    );
    assert_eq!(out["rungs"]["push"], false);
    assert!(fake.called("fleet bridge inbox --agent muse-7 --limit 1"));
    assert!(!fake.called("bridge hello"));
    assert!(!fake.called("--take"));
}

// ---- strict arguments ----
//
// Oracle: doc/agents/operator-script-argument-contract.md — "a
// present-but-valueless option is a usage error, never the default".

#[test]
fn an_option_given_without_a_value_is_a_usage_error_not_the_default() {
    let values = ["--target", "--profile", "--name", "--kind"];
    let switches = ["--dry-run"];
    for line in [
        vec!["--target="],
        vec!["--target", ""],
        vec!["--target", "   "],
        vec!["--target"],
        vec!["--name", "--kind", "muse"],
        vec!["--name", "--kind=muse"],
        vec!["--name", "--dry-run"],
        vec!["--profile", "--", "true"],
    ] {
        let err = crate::parse(&argv(&line), &switches, &values).unwrap_err();
        match err {
            AgentError::Usage(text) => {
                assert!(text.ends_with("needs a value"), "{line:?}: {text}")
            }
            other => panic!("{line:?}: expected a usage error, got {other:?}"),
        }
    }
    // Positive controls: both spellings of a real value parse alike.
    let spaced = crate::parse(&argv(&["--target", "laptop"]), &switches, &values).unwrap();
    let inline = crate::parse(&argv(&["--target=laptop"]), &switches, &values).unwrap();
    assert_eq!(spaced.last("--target").as_deref(), Some("laptop"));
    assert_eq!(inline.last("--target").as_deref(), Some("laptop"));
    // A value that only looks like an option, but is not one, is a value.
    let odd = crate::parse(&argv(&["--name", "--x"]), &switches, &values).unwrap();
    assert_eq!(odd.last("--name").as_deref(), Some("--x"));
}

#[test]
fn a_blank_profile_path_never_falls_back_to_the_default_profile() {
    // The review's case: `--profile=` must not overwrite the default
    // profile. Nothing is probed and nothing is written.
    let fake = Fake::new();
    let err = execute(
        &fake,
        &argv(&["enroll", "--kind", "muse", "--name", "muse-7", "--profile="]),
    )
    .unwrap_err();
    assert!(matches!(err, AgentError::Usage(_)), "{err:?}");
    assert!(fake.calls().is_empty(), "{:?}", fake.calls());
    assert!(!fake.profile_path().exists());
}

// ---- bounded steps ----
//
// Oracle: the contract in `capture`'s doc comment, checked against
// the real /bin/sh: an answer in time is passed through whole; no
// answer in time is exit 3 (down) and a line saying how long.

#[test]
fn a_step_that_answers_in_time_is_passed_through_whole() {
    let mut cmd = std::process::Command::new("/bin/sh");
    cmd.args(["-c", "echo out; echo err >&2; exit 4"]);
    let out = crate::capture(cmd, "probe", std::time::Duration::from_secs(20));
    assert_eq!(out.code, 4);
    assert_eq!(out.stdout, "out\n");
    assert_eq!(out.stderr, "err\n");
}

#[test]
fn a_step_that_does_not_answer_in_time_is_down_not_a_hang() {
    let mut cmd = std::process::Command::new("/bin/sh");
    cmd.args(["-c", "sleep 30"]);
    let started = std::time::Instant::now();
    let out = crate::capture(cmd, "fleet queue health", std::time::Duration::from_secs(1));
    assert!(
        started.elapsed() < std::time::Duration::from_secs(10),
        "the limit must end the wait, not the child's own 30s"
    );
    assert_eq!(out.code, crate::EXIT_DOWN);
    assert!(!out.ok());
    assert_eq!(out.stderr, "fleet queue health gave no answer within 1s");
}

#[test]
fn a_step_that_cannot_start_says_so() {
    let cmd = std::process::Command::new("/nonexistent/fleet-agent-test-binary");
    let out = crate::capture(cmd, "probe", std::time::Duration::from_secs(5));
    assert_eq!(out.code, 127);
    assert!(
        out.stderr.starts_with("cannot run probe: "),
        "{}",
        out.stderr
    );
}

#[test]
fn a_large_output_does_not_block_the_step() {
    // More than a pipe buffer: the step must still finish.
    let mut cmd = std::process::Command::new("/bin/sh");
    cmd.args(["-c", "head -c 300000 /dev/zero | tr '\\0' 'a'"]);
    let out = crate::capture(cmd, "probe", std::time::Duration::from_secs(20));
    assert_eq!(out.code, 0);
    assert_eq!(out.stdout.len(), 300_000);
}

#[test]
fn the_step_limit_is_a_positive_number_of_seconds_or_the_default() {
    let default = std::time::Duration::from_secs(crate::DEFAULT_STEP_TIMEOUT_SECS);
    assert_eq!(crate::step_limit(None), default);
    for junk in ["", "0", "-5", "soon", "1.5"] {
        assert_eq!(crate::step_limit(Some(junk)), default, "{junk:?}");
    }
    assert_eq!(
        crate::step_limit(Some(" 7 ")),
        std::time::Duration::from_secs(7)
    );
}

/// #13175 oracle: every agent verb has its own help — it starts
/// with the verb's own usage line, ends with the shared footer,
/// and is not the shared USAGE; USAGE itself ends with the footer
/// so the two cannot drift apart.
#[test]
fn every_agent_verb_has_its_own_help() {
    for verb in ["kinds", "enroll", "doctor", "next", "shortlist"] {
        let text = verb_usage(verb).unwrap_or_else(|| panic!("{verb} must have usage"));
        assert!(
            text.starts_with(&format!("usage: fleet agent {verb}")),
            "{verb} help must open with its own usage line: {text}"
        );
        assert!(text.ends_with(USAGE_FOOTER), "{verb}: {text}");
        assert_ne!(text, USAGE, "{verb} help must not be the shared text");
    }
    assert!(verb_usage("bogus").is_none());
    assert!(USAGE.ends_with(USAGE_FOOTER));
}

#[test]
fn build_mcp_bootstrap_request_rejects_loopback_prefix_bypass() {
    // Oracle: Challenger 2 #7 — non-loopback hosts starting with localhost/127.0.0.1 must be rejected.
    for bad in [
        "http://localhost.evil.com/mcp",
        "http://127.0.0.1.evil.com/mcp",
        "http://[::1].evil.com/mcp",
        "http://[::1]evil.com/mcp",
        "http://[::1]:evil/mcp",
        "http://localhost:8787.evil.com/mcp",
        "http://localhost:abc/mcp",
        "http://localhost:99999/mcp",
        "http://localhost:/mcp",
        "http://evil.example/mcp",
        "ftp://localhost/mcp",
        "http:///mcp",
    ] {
        assert!(
            crate::enroll::build_mcp_bootstrap_request("mcpx_boot_test", None, Some(bad)).is_err(),
            "expected rejection for --mcp-resource={bad:?}"
        );
    }
    for good in [
        "https://mcpx.security.cab/mcp",
        "http://localhost:8787/mcp",
        "http://localhost/mcp",
        "http://127.0.0.1:8787/mcp",
        "http://127.0.0.1/mcp",
        "http://[::1]:8787/mcp",
        "http://[::1]/mcp",
    ] {
        assert!(
            crate::enroll::build_mcp_bootstrap_request("mcpx_boot_test", None, Some(good)).is_ok(),
            "expected acceptance for --mcp-resource={good:?}"
        );
    }
}
