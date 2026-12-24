//! Property-based tests for `creator_endpoint`, `world_replication_net`, and
//! `world_ssh` (`Refs #20785`).

use ed25519_dalek::SigningKey;
use id_worlds::creator_dashboard::DashboardBuilder;
use id_worlds::creator_endpoint::{
    CallerAuth, ENDPOINT_SCHEMA_VERSION, EndpointError, EndpointRole, OptOutList, serve,
    serve_world, served_world_ids,
};
use id_worlds::world::{JournalEntry, MAX_JOURNAL_VERSION, Records};
use id_worlds::world_replication_net::{
    REPLICA_FRAME_TIMEOUT, REPLICATION_ALPN, ReplicationRequest,
};
use id_worlds::world_session::encode_hex;
use proptest::prelude::*;

fn author_hex(seed: u8) -> String {
    encode_hex(
        &SigningKey::from_bytes(&[seed; 32])
            .verifying_key()
            .to_bytes(),
    )
}

fn minimal_journal(world_id: &str) -> Result<Vec<u8>, TestCaseError> {
    let entry = JournalEntry::Created {
        world_id: world_id.to_owned(),
        version: MAX_JOURNAL_VERSION,
    };
    let mut buf = serde_json::to_vec(&entry)
        .map_err(|e| TestCaseError::fail(format!("serialize journal failed: {e}")))?;
    buf.push(b'\n');
    Ok(buf)
}

proptest! {
    #[test]
    fn creator_endpoint_enforces_author_auth_and_opt_out_filtering(
        author_seed in 0_u8..128_u8,
        other_offset in 1_u8..127_u8,
        w1 in "[a-z][a-z0-9_-]{1,12}",
        suffix in "[a-z0-9]{1,6}",
        ts in 1_000_u64..1_000_000_u64,
    ) {
        let w2 = format!("{w1}-{suffix}");
        let author = author_hex(author_seed);
        let other = author_hex(author_seed.wrapping_add(other_offset));

        let mut builder = DashboardBuilder::new(&author, ts)
            .map_err(|e| TestCaseError::fail(format!("builder failed: {e}")))?;
        let j1 = minimal_journal(&w1)?;
        let j2 = minimal_journal(&w2)?;
        builder
            .add_world(&w1, j1.as_slice(), &Records::new())
            .map_err(|e| TestCaseError::fail(format!("add w1 failed: {e}")))?;
        builder
            .add_world(&w2, j2.as_slice(), &Records::new())
            .map_err(|e| TestCaseError::fail(format!("add w2 failed: {e}")))?;
        let dash = builder.finish(None);

        let mut opt_out = OptOutList::new(&author)
            .map_err(|e| TestCaseError::fail(format!("opt_out failed: {e}")))?;
        opt_out.opt_out(&w2);
        prop_assert!(opt_out.is_opted_out(&w2));
        prop_assert!(!opt_out.is_opted_out(&w1));
        prop_assert_eq!(served_world_ids(&dash, &opt_out), vec![w1.clone()]);

        prop_assert!(matches!(
            serve(&dash, None, &opt_out),
            Err(EndpointError::Unauthenticated)
        ));

        let wrong_caller = CallerAuth {
            author: other,
            role: EndpointRole::Author,
        };
        prop_assert!(matches!(
            serve(&dash, Some(&wrong_caller), &opt_out),
            Err(EndpointError::NotAuthor)
        ));

        let ok_caller = CallerAuth {
            author,
            role: EndpointRole::Author,
        };
        let view = serve(&dash, Some(&ok_caller), &opt_out)
            .map_err(|e| TestCaseError::fail(format!("serve failed: {e}")))?;
        prop_assert_eq!(view.schema_version, ENDPOINT_SCHEMA_VERSION);
        prop_assert!(view.world(&w1).is_some());
        prop_assert!(view.world(&w2).is_none());
        prop_assert!(serve_world(&dash, Some(&ok_caller), &opt_out, &w1).is_ok());
        prop_assert!(serve_world(&dash, Some(&ok_caller), &opt_out, &w2).is_err());
    }

    #[test]
    fn creator_endpoint_rejects_non_author_role(
        seed in any::<u8>(),
        world_id in "[a-z][a-z0-9_-]{1,14}",
    ) {
        let author = author_hex(seed);
        let mut builder = DashboardBuilder::new(&author, 5_000)
            .map_err(|e| TestCaseError::fail(format!("builder failed: {e}")))?;
        let j = minimal_journal(&world_id)?;
        builder
            .add_world(&world_id, j.as_slice(), &Records::new())
            .map_err(|e| TestCaseError::fail(format!("add world failed: {e}")))?;
        let dash = builder.finish(None);
        let opt_out = OptOutList::new(&author)
            .map_err(|e| TestCaseError::fail(format!("opt_out failed: {e}")))?;

        let mod_caller = CallerAuth {
            author,
            role: EndpointRole::Moderator,
        };
        prop_assert!(serve(&dash, Some(&mod_caller), &opt_out).is_err());
        prop_assert!(serve_world(&dash, Some(&mod_caller), &opt_out, &world_id).is_err());
    }

    #[test]
    fn replication_request_json_roundtrip_preserves_fields(
        world in proptest::option::of("[a-z][a-z0-9_-]{1,16}"),
        token in "[A-Za-z0-9_-]{8,32}",
        nonce in any::<[u8; 16]>(),
    ) {
        prop_assert_eq!(REPLICATION_ALPN, b"/id-world-replication/1");
        prop_assert_eq!(REPLICA_FRAME_TIMEOUT.as_secs(), 30);

        let payload = serde_json::json!({
            "world": world,
            "admin_token": token,
            "session_nonce": nonce,
        });
        let req: ReplicationRequest = serde_json::from_value(payload)
            .map_err(|e| TestCaseError::fail(format!("deserialize failed: {e}")))?;
        prop_assert_eq!(req.world.as_deref(), world.as_deref());
        prop_assert_eq!(req.admin_token.as_str(), token.as_str());
        prop_assert_eq!(req.session_nonce, nonce);
    }

    #[test]
    fn replication_request_debug_never_leaks_admin_token(
        world in "[a-z][a-z0-9_-]{1,12}",
        secret_suffix in "[A-Za-z0-9]{12,24}",
        nonce in any::<[u8; 16]>(),
    ) {
        let token = format!("tok-secret-{secret_suffix}");
        let payload = serde_json::json!({
            "world": world,
            "admin_token": token,
            "session_nonce": nonce,
        });
        let req: ReplicationRequest = serde_json::from_value(payload)
            .map_err(|e| TestCaseError::fail(format!("deserialize failed: {e}")))?;
        let dbg = format!("{req:?}");
        prop_assert!(!dbg.contains(&token));
        prop_assert!(!dbg.contains(&secret_suffix));
    }

    #[test]
    fn world_ssh_constants_and_opt_out_idempotence(
        seed in any::<u8>(),
        world_id in "[a-z][a-z0-9_-]{1,16}",
    ) {
        let author = author_hex(seed);
        let mut opt_out = OptOutList::new(&author)
            .map_err(|e| TestCaseError::fail(format!("opt_out failed: {e}")))?;
        opt_out.opt_out(&world_id);
        opt_out.opt_out(&world_id);
        prop_assert!(opt_out.is_opted_out(&world_id));

        #[cfg(feature = "ssh")]
        {
            prop_assert_eq!(id_worlds::world_ssh::SSH_HOST_KEY_FILE, ".ssh-host-key");
            prop_assert_eq!(id_worlds::world_ssh::SSH_TUNNEL_ALPN, b"/id-ssh-tunnel/1");
            prop_assert_eq!(id_worlds::world_ssh::WORLD_EXEC_COMMAND, "id-world/1");
        }
    }
}
