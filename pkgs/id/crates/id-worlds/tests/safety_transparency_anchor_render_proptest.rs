//! Property-based invariants for `safety_transparency` and `chat_anchor_render`.

use id_store::chat_anchor::LinkState;
use id_worlds::chat_anchor_render::render_anchor_header;
use id_worlds::safety_review_queue::ClosureLog;
use id_worlds::safety_transparency::{
    ReadAuthority, TRANSPARENCY_SCHEMA_VERSION, TransparencyAction, TransparencyError, ViewLimits,
    ViewRequest, WorldActor, action_hash, replay,
};
use id_worlds::world::MAX_JOURNAL_VERSION;
use proptest::prelude::*;

struct StaticAuthority(bool);

impl ReadAuthority for StaticAuthority {
    fn may_read(&self, _reader: &str) -> bool {
        self.0
    }
}

fn id_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9._-]{1,18}"
}

fn link_state_strategy() -> impl Strategy<Value = LinkState> {
    prop_oneof![
        Just(LinkState::Current),
        Just(LinkState::Relocated),
        Just(LinkState::Disputed),
        Just(LinkState::Tombstoned),
        Just(LinkState::Unbound),
    ]
}

fn make_moderation_journal(world_id: &str, revocations: usize, torn_tail: bool) -> String {
    use std::fmt::Write as _;
    let mut out = String::new();
    let _ = writeln!(
        &mut out,
        "{{\"entry\":\"created\",\"world_id\":\"{world_id}\",\"version\":{MAX_JOURNAL_VERSION}}}"
    );
    for idx in 0..revocations {
        let pid = u64::try_from(idx + 1).unwrap_or(1);
        let at_ms = 1_700_000_000_000u64.saturating_add(pid.saturating_mul(1_000));
        let _ = writeln!(
            &mut out,
            "{{\"entry\":\"revoked\",\"participant_id\":{pid},\"at_ms\":{at_ms}}}"
        );
    }
    if torn_tail {
        out.push_str("{\"entry\":\"revoked\",\"participant_id\":999");
    }
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn safety_transparency_replay_is_deterministic_bounded_and_authorized(
        world_id in id_strategy(),
        other_world in id_strategy(),
        reader in id_strategy(),
        revocations in 0usize..10usize,
        max_entries in 1usize..6usize,
        torn_tail in any::<bool>(),
    ) {
        prop_assume!(world_id != other_world);
        let journal = make_moderation_journal(&world_id, revocations, torn_tail);
        let closures = ClosureLog::new();
        let req = ViewRequest {
            world_id: &world_id,
            reader: &reader,
            limits: ViewLimits {
                max_entries,
                max_line_bytes: 64 * 1024,
            },
        };

        let denied = replay(journal.as_bytes(), &closures, &req, &StaticAuthority(false));
        prop_assert!(matches!(denied, Err(TransparencyError::NotAuthorized)));

        let wrong_req = ViewRequest {
            world_id: &other_world,
            reader: &reader,
            limits: req.limits,
        };
        let wrong = replay(journal.as_bytes(), &closures, &wrong_req, &StaticAuthority(true));
        prop_assert!(matches!(wrong, Err(TransparencyError::WrongWorld { .. })), "expected WrongWorld");

        let first = replay(journal.as_bytes(), &closures, &req, &StaticAuthority(true));
        let second = replay(journal.as_bytes(), &closures, &req, &StaticAuthority(true));
        prop_assert!(first.is_ok());
        prop_assert!(second.is_ok());

        if let (Ok(v1), Ok(v2)) = (first, second) {
            prop_assert_eq!(&v1, &v2);
            prop_assert_eq!(v1.schema_version, TRANSPARENCY_SCHEMA_VERSION);
            prop_assert_eq!(&v1.world_id, &world_id);
            prop_assert_eq!(v1.journal_torn_tail, torn_tail);
            prop_assert_eq!(
                v1.world_actions.total,
                u64::try_from(revocations).unwrap_or(0)
            );
            prop_assert!(v1.world_actions.entries.len() <= max_entries);
            prop_assert_eq!(v1.world_actions.truncated, revocations > max_entries);
            for entry in v1.entries() {
                prop_assert_eq!(v1.find(entry.action_hash()), Some(entry));
            }
        }
    }

    #[test]
    fn safety_transparency_action_hash_is_deterministic_and_sensitive(
        line_a in 1u64..10_000u64,
        pid_a in 1u64..10_000u64,
        pid_b in 1u64..10_000u64,
        at_ms in proptest::option::of(0u64..10_000_000_000u64),
    ) {
        prop_assume!(pid_a != pid_b);
        let act_a = TransparencyAction::ParticipantRevoked {
            journal_line: line_a,
            participant_id: pid_a,
            by: WorldActor::Admin,
            at_ms,
        };
        let act_b = TransparencyAction::ParticipantRevoked {
            journal_line: line_a,
            participant_id: pid_b,
            by: WorldActor::Admin,
            at_ms,
        };
        let h_a1 = action_hash(&act_a);
        let h_a2 = action_hash(&act_a);
        let h_b = action_hash(&act_b);
        prop_assert_eq!(&h_a1, &h_a2);
        prop_assert_eq!(h_a1.len(), 64);
        prop_assert_ne!(h_a1, h_b);
    }

    #[test]
    fn chat_anchor_header_sanitizes_controls_and_respects_link_state(
        target_id in id_strategy(),
        relation in id_strategy(),
        state in link_state_strategy(),
        surface in proptest::option::of("[a-zA-Z0-9 \n\r\t_-]{1,20}"),
        part_label in proptest::option::of("[a-zA-Z0-9 \n\t_-]{1,12}"),
        fragment in proptest::option::of("[a-z0-9_-]{1,12}"),
    ) {
        let rendered = render_anchor_header(
            &target_id,
            &relation,
            state,
            surface.as_deref(),
            part_label.as_deref(),
            fragment.as_deref(),
        );

        if state == LinkState::Unbound {
            prop_assert_eq!(rendered, None);
        } else {
            prop_assert!(rendered.is_some());
            if let Some(line) = rendered {
                prop_assert!(!line.chars().any(char::is_control));
                prop_assert!(line.starts_with("anchored: "));
                let expected_ref = match &fragment {
                    Some(frag) => format!("id://{target_id}#{frag}"),
                    None => format!("id://{target_id}"),
                };
                prop_assert!(line.contains(&expected_ref));
                prop_assert!(line.contains(&format!("({})", relation)), "line must contain the relation");

                match state {
                    LinkState::Disputed => prop_assert!(line.ends_with(" [disputed]")),
                    LinkState::Tombstoned => {
                        prop_assert!(line.contains("[deleted]("));
                        prop_assert!(line.ends_with(" [tombstoned]"));
                    }
                    LinkState::Current | LinkState::Relocated => {
                        prop_assert!(!line.ends_with(" [disputed]"));
                        prop_assert!(!line.ends_with(" [tombstoned]"));
                    }
                    LinkState::Unbound => {}
                }
            }
        }
    }
}
