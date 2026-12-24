//! Session-layer admin audit (#1063): one audit line per admin frame, in the
//! actor's record shape. Split out of `world_session/mod.rs` to keep that
//! file under the production-line limit (#13057).

use super::*;

/// Wall-clock milliseconds for session-layer audit records (the actor
/// stamps records with its world clock; hub and session frames are
/// processed before any world clock is involved).
fn audit_now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| u64::try_from(duration.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or(0)
}

/// The bare audit action name of an admin frame, for dispatch sites
/// that refuse several admin frame kinds at one point.
pub(super) fn admin_frame_name(frame: &ClientFrame) -> &'static str {
    match frame {
        ClientFrame::Invite { .. } => "Invite",
        ClientFrame::Compile { .. } => "Compile",
        ClientFrame::CreateWorld { .. } => "CreateWorld",
        ClientFrame::ListWorlds { .. } => "ListWorlds",
        ClientFrame::InstallBegin { .. } => "InstallBegin",
        ClientFrame::EventHistoryAdmin { .. } => "EventHistoryAdmin",
        ClientFrame::DiscoverUpdates { .. } => "DiscoverUpdates",
        ClientFrame::ApplyUpdate { .. } => "ApplyUpdate",
        ClientFrame::SetExecutionProfile { .. } => "SetExecutionProfile",
        ClientFrame::SetPresentationPolicy { .. } => "SetPresentationPolicy",
        _ => "Unknown",
    }
}

/// Emit the one audit line an admin frame produces (#1063): the
/// session-layer half of the audit stream, in the actor's record shape
/// on the same reserved target (`id::audit`). The actor is the literal
/// `admin` — the token itself is a secret and is never recorded. Every
/// dispatch path through this module calls this exactly once per admin
/// frame (the [`frame_admin_token`] set), so every admin frame
/// produces exactly one line, denials included.
pub(super) fn audit_admin_frame(
    world_id: &str,
    action: &str,
    outcome: &str,
    parameters: serde_json::Value,
) {
    emit_audit_record(&AuditRecord {
        schema_version: 2,
        timestamp_ms: audit_now_ms(),
        world_id: world_id.to_owned(),
        actor: "admin".to_owned(),
        action: format!("frame:{action}"),
        parameters,
        outcome: outcome.to_owned(),
        target: world_id.to_owned(),
        correlation_id: next_audit_correlation_id(),
    });
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    proptest! {
        #[test]
        fn admin_frame_name_maps_non_admin_frames_to_unknown(
            cap in ".{0,64}",
            hash in "[0-9a-f]{0,64}",
            data in "[A-Za-z0-9+/=]{0,64}",
        ) {
            let info = ClientFrame::Info { capability: cap };
            prop_assert_eq!(admin_frame_name(&info), "Unknown");

            let blob_put = ClientFrame::BlobPut {
                hash,
                data_base64: data,
            };
            prop_assert_eq!(admin_frame_name(&blob_put), "Unknown");
        }

        #[test]
        fn admin_frame_name_preserves_stable_action_names_for_admin_variants(
            token in ".{0,64}",
            display_name in ".{0,64}",
            expires_in_secs in proptest::option::of(any::<u64>()),
            uses in proptest::option::of(any::<u32>()),
            role in proptest::option::of(".{0,16}"),
            total_bytes in any::<usize>(),
            seed in any::<u64>(),
            bundle_hex in "[0-9a-f]{0,64}",
            approved in any::<bool>(),
        ) {
            let invite = ClientFrame::Invite {
                admin_token: token.clone(),
                display_name,
                expires_in_secs,
                uses,
                role,
            };
            prop_assert_eq!(admin_frame_name(&invite), "Invite");

            let compile = ClientFrame::Compile {
                admin_token: token.clone(),
                files: Vec::new(),
                seed: Some(seed),
                native: approved,
            };
            prop_assert_eq!(admin_frame_name(&compile), "Compile");

            let create_world = ClientFrame::CreateWorld {
                admin_token: token.clone(),
            };
            prop_assert_eq!(admin_frame_name(&create_world), "CreateWorld");

            let list_worlds = ClientFrame::ListWorlds {
                admin_token: token.clone(),
            };
            prop_assert_eq!(admin_frame_name(&list_worlds), "ListWorlds");

            let install_begin = ClientFrame::InstallBegin {
                admin_token: Some(token.clone()),
                total_bytes,
                module_hash: None,
                signature: None,
                seed,
            };
            prop_assert_eq!(admin_frame_name(&install_begin), "InstallBegin");

            let history = ClientFrame::EventHistoryAdmin {
                admin_token: token.clone(),
            };
            prop_assert_eq!(admin_frame_name(&history), "EventHistoryAdmin");

            let discover = ClientFrame::DiscoverUpdates {
                admin_token: Some(token.clone()),
                offered: Vec::new(),
            };
            prop_assert_eq!(admin_frame_name(&discover), "DiscoverUpdates");

            let apply = ClientFrame::ApplyUpdate {
                admin_token: Some(token),
                bundle_hex,
                seed: Some(seed),
                approved,
            };
            prop_assert_eq!(admin_frame_name(&apply), "ApplyUpdate");
        }
    }

    #[test]
    fn audit_now_ms_returns_positive_timestamp() {
        let now = audit_now_ms();
        assert!(now > 0);
    }
}
