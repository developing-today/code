#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::layout::{
    CAP_LAYOUT_INSPECT_BACKGROUND, CAP_LAYOUT_INSPECT_PAGE, CAP_LAYOUT_INSPECT_PAGES,
    CAP_LAYOUT_SELF, EmbedMode, IntrospectionTier, LayoutError, Rect, SessionDescriptor,
    SessionStatus, inspect_sessions, max_granted_tier, tier_allowed,
};

fn session(id: &str, page: &str, status: SessionStatus, escalated: bool) -> SessionDescriptor {
    SessionDescriptor {
        session_id: id.to_owned(),
        app_id: format!("app-{id}"),
        slot_id: (status == SessionStatus::Foreground).then(|| format!("slot-{id}")),
        page_id: page.to_owned(),
        status,
        mode: EmbedMode::Embed,
        rect: Rect::new(0, 0, 80, 24),
        focused: id == "s-self",
        is_pure: !escalated,
        tick_count: 42,
        last_active_at: 1_700_000_000,
        escalated,
    }
}

#[test]
fn max_granted_tier_enforces_subsumption_wildcard_cap_and_control_char_rejection() {
    assert_eq!(
        IntrospectionTier::from_u8(0),
        Some(IntrospectionTier::SelfOnly)
    );
    assert_eq!(
        IntrospectionTier::from_u8(3),
        Some(IntrospectionTier::Background)
    );
    assert_eq!(IntrospectionTier::from_u8(4), None);
    assert_eq!(IntrospectionTier::Background.as_u8(), 3);
    assert_eq!(
        IntrospectionTier::Background.required_cap(),
        CAP_LAYOUT_INSPECT_BACKGROUND
    );

    assert_eq!(max_granted_tier(std::iter::empty::<&str>()), None);
    assert_eq!(
        max_granted_tier([CAP_LAYOUT_SELF]),
        Some(IntrospectionTier::SelfOnly)
    );
    assert_eq!(
        max_granted_tier([CAP_LAYOUT_INSPECT_PAGE]),
        Some(IntrospectionTier::Page)
    );
    assert_eq!(
        max_granted_tier([CAP_LAYOUT_INSPECT_PAGES]),
        Some(IntrospectionTier::Pages)
    );
    // Wildcard "*" caps at Pages and NEVER grants Background.
    assert_eq!(max_granted_tier(["*"]), Some(IntrospectionTier::Pages));
    assert!(!tier_allowed(IntrospectionTier::Background, ["*"]));
    assert!(tier_allowed(IntrospectionTier::Pages, ["*"]));

    // Control characters in capability string are ignored (fail-closed).
    assert_eq!(max_granted_tier(["layout.inspect.background\n"]), None);
    assert_eq!(
        max_granted_tier([CAP_LAYOUT_INSPECT_BACKGROUND]),
        Some(IntrospectionTier::Background)
    );
}

#[test]
fn inspect_sessions_gates_access_and_redacts_tier3_fields() {
    let sessions = vec![
        session("s-self", "p1", SessionStatus::Foreground, false),
        session("s-peer", "p1", SessionStatus::Foreground, false),
        session("s-other-page", "p2", SessionStatus::Foreground, false),
        session("s-bg", "p2", SessionStatus::Background, true),
        session("s-dead", "p1", SessionStatus::Destroyed, true),
    ];

    assert_eq!(
        inspect_sessions(
            IntrospectionTier::Page,
            [CAP_LAYOUT_SELF],
            "s-self",
            &sessions
        ),
        Err(LayoutError::IntrospectionDenied {
            tier: IntrospectionTier::Page,
            required_cap: CAP_LAYOUT_INSPECT_PAGE,
        })
    );

    // Tier 1 (Page): only requester's page foreground slots, no Tier 3 telemetry.
    let v1 = inspect_sessions(
        IntrospectionTier::Page,
        [CAP_LAYOUT_INSPECT_PAGE],
        "s-self",
        &sessions,
    )
    .unwrap();
    assert_eq!(v1.self_session.as_ref().unwrap().tick_count, None);
    assert_eq!(v1.slots.as_ref().unwrap().len(), 2);
    assert!(v1.background.is_none());

    // Tier 3 (Background): includes Tier 3 telemetry, background, and escalated (excluding Destroyed).
    let v3 = inspect_sessions(
        IntrospectionTier::Background,
        [CAP_LAYOUT_INSPECT_BACKGROUND],
        "s-self",
        &sessions,
    )
    .unwrap();
    assert_eq!(v3.self_session.as_ref().unwrap().tick_count, Some(42));
    assert_eq!(v3.background.as_ref().unwrap().len(), 1);
    assert_eq!(v3.background.as_ref().unwrap()[0].session_id, "s-bg");
    assert_eq!(v3.escalated.as_ref().unwrap().len(), 1);
    assert_eq!(v3.escalated.as_ref().unwrap()[0].session_id, "s-bg");
}
