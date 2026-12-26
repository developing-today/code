//! Contract tests for `id_caps::owner_review` against `WANTS_PROTOCOL.md`.
//!
//! Tracks the drift gap where `owner_review` (#8302, parent #6301) is a public
//! `id-caps` module defining per-world audit-log review views (`WorldReview`,
//! `AgentReview`), the one-shot owner approval queue (`ReviewQueue`,
//! `ReviewRequest`, `ReviewDecision`, `ReviewResolution`), and repeated
//! refusal digests (`refusal_digests`, `RefusalDigest`, `RoleEdit`) while
//! `pkgs/id/crates/id-caps/WANTS_PROTOCOL.md` has zero mentions of
//! `owner_review`.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_caps::mcp_bridge::{BridgeSession, ToolAction, v1_tool_definitions};
use id_caps::mcp_policy::{
    AuditEvent, AuditOutcome, CapabilityCeiling, OwnerApproval, PolicyOutcome, PolicySession,
    Quota, RateLimit, RefusalKind, RoleGrant,
};
use id_caps::owner_review::{
    DEFAULT_REVIEW_TTL_SECS, OfferRefusal, ReviewDecision, ReviewError, ReviewQueue,
    ReviewResolution, ReviewVerdict, RoleEdit, WorldReview, refusal_digests, reviewed_roles,
    short_key,
};
use id_caps::role_config::{QuotaClass, ReviewPolicy};
use serde_json::json;

type TestResult = Result<(), Box<dyn std::error::Error>>;

const NOW: u64 = 1_700_000_000;

fn offer_ok(res: Result<u64, OfferRefusal>) -> Result<u64, String> {
    res.map_err(|err| format!("unexpected OfferRefusal: {err:?}"))
}

fn make_grant(agent: u8, role: &str) -> RoleGrant {
    let tools: BTreeSet<String> = ["world.join", "chat.post", "world.leave"]
        .into_iter()
        .map(String::from)
        .collect();
    RoleGrant {
        agent_key: [agent; 32],
        agent_label: String::from(role),
        owner: String::from("drew"),
        world: String::from("atlas"),
        capability_ref: format!("grant-{agent}"),
        ceiling: CapabilityCeiling {
            tools,
            worlds: std::iter::once(String::from("atlas")).collect(),
            object_classes: BTreeSet::new(),
            program_allowlist: BTreeSet::new(),
        },
        role: String::from(role),
        quota_class: QuotaClass {
            budget: Quota {
                frames: 100,
                tool_calls: 100,
                program_invocations: 10,
            },
            replenishment: None,
        },
        rate_limits: vec![RateLimit {
            tool: String::from("chat.post"),
            max_calls: 2,
            window_secs: 60,
        }],
    }
}

fn joined_session(grant: RoleGrant) -> Result<PolicySession, String> {
    let bridge = BridgeSession::start(&v1_tool_definitions()).map_err(|err| format!("{err:?}"))?;
    let mut session = PolicySession::new(grant, bridge, SigningKey::from_bytes(&[9; 32]), NOW);
    let outcome = session.act("world.join", &json!({ "capability": "cap-1" }), NOW);
    if !matches!(outcome, PolicyOutcome::Executed(_)) {
        return Err(format!("expected world.join Executed, got {outcome:?}"));
    }
    Ok(session)
}

const fn queueing_policy() -> ReviewPolicy {
    ReviewPolicy {
        queue_above_ceiling: true,
        digest_every_refusals: 3,
    }
}

fn subscribe_args() -> serde_json::Value {
    json!({ "event_classes": ["chat_posted"] })
}

fn refuse_and_hold(
    session: &mut PolicySession,
    queue: &mut ReviewQueue,
    now: u64,
) -> Result<u64, String> {
    let refused = session.act("screen.subscribe", &subscribe_args(), now);
    if !matches!(
        &refused,
        PolicyOutcome::Refused(refusal) if refusal.kind == RefusalKind::Ceiling
    ) {
        return Err(format!("expected Ceiling refusal, got {refused:?}"));
    }
    offer_ok(queue.offer(
        session,
        &queueing_policy(),
        "screen.subscribe",
        &subscribe_args(),
        now,
    ))
}

#[test]
fn constants_and_short_key_format_match_contract() {
    assert_eq!(DEFAULT_REVIEW_TTL_SECS, 24 * 60 * 60);
    assert_eq!(short_key(&[0x01; 32]), "01010101");
    assert_eq!(short_key(&[0xAB; 32]), "abababab");
}

#[test]
fn one_shot_approval_runs_once_under_owner_authority_without_editing_role() -> TestResult {
    let mut session = joined_session(make_grant(1, "archivist"))?;
    let role_before = session.grant().clone();
    let mut queue = ReviewQueue::default();

    let id = refuse_and_hold(&mut session, &mut queue, NOW + 1)?;
    assert_eq!(queue.pending().len(), 1);
    let req = queue
        .request(id)
        .ok_or_else(|| String::from("expected pending request"))?;
    assert_eq!(req.tool, "screen.subscribe");
    assert_eq!(req.expires_at, NOW + 1 + DEFAULT_REVIEW_TTL_SECS);

    let outcome = queue.approve(id, "drew", &mut session, NOW + 2)?;
    assert!(matches!(
        outcome,
        PolicyOutcome::Executed(ToolAction::SendFrame(_))
    ));

    let last = session
        .audit_events()
        .last()
        .ok_or_else(|| String::from("expected audit event"))?;
    assert_eq!(last.tool, "screen.subscribe");
    assert_eq!(last.outcome, AuditOutcome::Executed);
    assert_eq!(
        last.approved_by,
        Some(OwnerApproval {
            request_id: id,
            approver: String::from("drew"),
        })
    );
    session.verify_audit().map_err(|err| format!("{err:?}"))?;

    // Role stays untouched; next identical call is refused again.
    assert_eq!(session.grant(), &role_before);
    let again = session.act("screen.subscribe", &subscribe_args(), NOW + 3);
    assert!(matches!(
        &again,
        PolicyOutcome::Refused(refusal) if refusal.kind == RefusalKind::Ceiling
    ));

    // One-shot: request cannot be approved twice.
    assert_eq!(
        queue.approve(id, "drew", &mut session, NOW + 4),
        Err(ReviewError::NotPending { request_id: id })
    );
    assert_eq!(
        queue.resolutions(),
        &[ReviewResolution {
            request_id: id,
            agent_key: [1; 32],
            tool: String::from("screen.subscribe"),
            decision: ReviewDecision::Approved { executed: true },
            by: Some(String::from("drew")),
            at: NOW + 2,
        }]
    );
    Ok(())
}

#[test]
fn offer_guards_deny_expiry_owner_and_session_checks() -> TestResult {
    let mut session = joined_session(make_grant(1, "archivist"))?;
    let mut other = joined_session(make_grant(2, "archivist"))?;
    let mut queue = ReviewQueue::new(100);

    // Queueing off refuses offer.
    session.act("screen.subscribe", &subscribe_args(), NOW);
    assert_eq!(
        queue.offer(
            &session,
            &ReviewPolicy::default(),
            "screen.subscribe",
            &subscribe_args(),
            NOW,
        ),
        Err(OfferRefusal::QueueingOff)
    );
    // Mismatched call refuses offer.
    assert_eq!(
        queue.offer(
            &session,
            &queueing_policy(),
            "chat.post",
            &json!({"text": "hi"}),
            NOW,
        ),
        Err(OfferRefusal::NotACeilingRefusal)
    );

    let id = offer_ok(queue.offer(
        &session,
        &queueing_policy(),
        "screen.subscribe",
        &subscribe_args(),
        NOW,
    ))?;
    // Same refusal cannot be held twice.
    assert_eq!(
        queue.offer(
            &session,
            &queueing_policy(),
            "screen.subscribe",
            &subscribe_args(),
            NOW,
        ),
        Err(OfferRefusal::AlreadyHeld { request_id: id })
    );

    // Non-owner and wrong session are rejected.
    assert_eq!(
        queue.approve(id, "mallory", &mut session, NOW + 1),
        Err(ReviewError::NotOwner {
            request_id: id,
            owner: String::from("drew"),
        })
    );
    assert_eq!(
        queue.approve(id, "drew", &mut other, NOW + 1),
        Err(ReviewError::WrongSession { request_id: id })
    );

    // Owner denies: nothing runs in session.
    let before = session.audit_events().len();
    queue.deny(id, "drew", NOW + 2)?;
    assert_eq!(session.audit_events().len(), before);
    assert_eq!(
        queue.resolutions().last().map(|r| &r.decision),
        Some(&ReviewDecision::Denied)
    );

    // Expiry on approve and via sweep.
    let late = refuse_and_hold(&mut session, &mut queue, NOW + 10)?;
    assert_eq!(
        queue.approve(late, "drew", &mut session, NOW + 110),
        Err(ReviewError::Expired { request_id: late })
    );
    let swept = refuse_and_hold(&mut session, &mut queue, NOW + 200)?;
    assert!(queue.expire(NOW + 299).is_empty());
    assert_eq!(queue.expire(NOW + 300), vec![swept]);
    assert!(queue.pending().is_empty());
    Ok(())
}

#[test]
fn world_review_renders_from_serialized_audit_logs_alone_and_tracks_parking() -> TestResult {
    let mut archivist = joined_session(make_grant(1, "archivist"))?;
    let mut queue = ReviewQueue::default();
    archivist.act("chat.post", &json!({"text": "one"}), NOW + 1);
    let id = refuse_and_hold(&mut archivist, &mut queue, NOW + 2)?;
    queue.approve(id, "drew", &mut archivist, NOW + 3)?;

    let mut tight = make_grant(2, "greeter");
    tight.quota_class.budget = Quota {
        frames: 1,
        tool_calls: 10,
        program_invocations: 0,
    };
    let mut greeter = joined_session(tight)?;
    greeter.act("chat.post", &json!({"text": "over"}), NOW + 4);

    let log_a: Vec<AuditEvent> =
        serde_json::from_str(&serde_json::to_string(archivist.audit_events())?)?;
    let log_b: Vec<AuditEvent> =
        serde_json::from_str(&serde_json::to_string(greeter.audit_events())?)?;

    let review = WorldReview::from_audit("atlas", [log_a.as_slice(), log_b.as_slice()], 5);
    assert_eq!(review.agents.len(), 2);
    assert_eq!(
        reviewed_roles(&review),
        BTreeSet::from([String::from("archivist"), String::from("greeter")])
    );

    let first = review
        .agent(&[1; 32])
        .ok_or_else(|| String::from("missing archivist in review"))?;
    assert_eq!(first.executed, 3);
    assert_eq!(first.owner_approved, 1);
    assert_eq!(first.refusals, 1);
    assert!(!first.parked);
    assert!(matches!(
        first.recent.last().map(|line| &line.verdict),
        Some(ReviewVerdict::OwnerApproved { request_id, .. }) if *request_id == id
    ));

    let second = review
        .agent(&[2; 32])
        .ok_or_else(|| String::from("missing greeter in review"))?;
    assert!(second.parked);
    assert_eq!(second.parked_axis.as_deref(), Some("frames"));

    let rendered = review.render();
    assert!(rendered.starts_with("world atlas: 2 agents"));
    assert!(rendered.contains("approved once by drew"));
    assert!(rendered.contains("parked, quota exhausted on the frames axis"));

    // Other worlds are filtered out.
    assert!(
        WorldReview::from_audit("other", [log_a.as_slice()], 5)
            .agents
            .is_empty()
    );
    Ok(())
}

#[test]
fn refusal_digests_surface_actionable_role_edits_and_non_editable_refusals() -> TestResult {
    let mut session = joined_session(make_grant(1, "archivist"))?;
    for at in 0..4 {
        session.act("screen.subscribe", &subscribe_args(), NOW + at);
    }
    for at in 0..5 {
        session.act("chat.post", &json!({"text": "x"}), NOW + 10 + at);
    }
    for at in 0..3 {
        session.act(
            "chat.post",
            &json!({"text": "stale", "screen_revision": 99}),
            NOW + 200 + 100 * at,
        );
    }

    let digests = refusal_digests([session.audit_events()], |_| 3);
    assert_eq!(digests.len(), 3);
    assert_eq!(digests[0].count, 4);
    assert_eq!(
        digests[0].role_edit,
        Some(RoleEdit::AddTool {
            role: String::from("archivist"),
            tool: String::from("screen.subscribe"),
        })
    );
    assert!(digests.iter().any(|d| {
        d.role_edit
            == Some(RoleEdit::RaiseRateLimit {
                role: String::from("archivist"),
                tool: String::from("chat.post"),
                limit: 2,
                window_secs: 60,
            })
    }));
    assert!(digests.iter().any(|d| {
        d.role_edit.is_none()
            && d.render()
                .ends_with("the agent acted on an outdated frame; no role edit fixes this")
    }));

    // Threshold 0 disables digests.
    assert!(refusal_digests([session.audit_events()], |_| 0).is_empty());
    Ok(())
}
