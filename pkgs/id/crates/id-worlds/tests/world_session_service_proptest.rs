#![allow(missing_docs)]

use id_worlds::world::{WorldCore, WorldHandle, WorldLimits};
use id_worlds::world_session::{InviteError, MAX_ADMIN_TOKEN_BYTES, WorldService};
use proptest::prelude::*;

fn token_within_limit() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._-]{1,64}"
}

proptest! {
    #[test]
    fn authorize_admin_rejects_all_inputs_when_token_absent_or_empty(
        empty_some in any::<bool>(),
        supplied in proptest::option::of("[a-zA-Z0-9._-]{0,64}"),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build();
        prop_assert!(rt.is_ok());
        if let Ok(runtime) = rt {
            runtime.block_on(async {
                let core = WorldCore::new("world-admin-disabled", WorldLimits::default());
                if let Ok(core) = core {
                    let handle = WorldHandle::spawn(core);
                    let configured = if empty_some { Some(String::new()) } else { None };
                    let service = WorldService::new(handle, configured);
                    let result = service.authorize_admin(supplied.as_deref());
                    assert_eq!(result, Err(InviteError::Disabled));
                    let _ = service.world().shutdown().await;
                }
            });
        }
    }

    #[test]
    fn authorize_admin_accepts_exact_secret_and_rejects_mismatches(
        secret in token_within_limit(),
        other in token_within_limit(),
    ) {
        prop_assume!(secret != other);
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build();
        prop_assert!(rt.is_ok());
        if let Ok(runtime) = rt {
            runtime.block_on(async {
                let core = WorldCore::new("world-admin-auth", WorldLimits::default());
                if let Ok(core) = core {
                    let handle = WorldHandle::spawn(core);
                    let service = WorldService::new(handle, Some(secret.clone()));
                    assert_eq!(service.authorize_admin(Some(secret.as_str())), Ok(()));
                    assert_eq!(service.authorize_admin(None), Err(InviteError::Unauthorized));
                    assert_eq!(
                        service.authorize_admin(Some(other.as_str())),
                        Err(InviteError::Unauthorized)
                    );
                    let _ = service.world().shutdown().await;
                }
            });
        }
    }

    #[test]
    fn authorize_admin_rejects_oversized_supplied_tokens(
        extra in 1_usize..=64_usize,
    ) {
        let oversized = "x".repeat(MAX_ADMIN_TOKEN_BYTES + extra);
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build();
        prop_assert!(rt.is_ok());
        if let Ok(runtime) = rt {
            runtime.block_on(async {
                let core = WorldCore::new("world-admin-oversize", WorldLimits::default());
                if let Ok(core) = core {
                    let handle = WorldHandle::spawn(core);
                    let service = WorldService::new(handle, Some(oversized.clone()));
                    assert_eq!(
                        service.authorize_admin(Some(oversized.as_str())),
                        Err(InviteError::Unauthorized)
                    );
                    let _ = service.world().shutdown().await;
                }
            });
        }
    }

    #[test]
    fn world_service_builder_defaults_and_audit_export_invariants(
        source_only in any::<bool>(),
        trust_key in any::<[u8; 32]>(),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build();
        prop_assert!(rt.is_ok());
        if let Ok(runtime) = rt {
            runtime.block_on(async {
                let core = WorldCore::new("world-service-builders", WorldLimits::default());
                if let Ok(core) = core {
                    let handle = WorldHandle::spawn(core);
                    let service = WorldService::new(handle, None)
                        .with_source_only(source_only)
                        .with_native_enabled()
                        .with_module_trust_keys(vec![trust_key]);
                    assert!(service.records_store().is_none());
                    assert!(service.active_module_hash().await.is_none());
                    assert!(service.active_module_provenance().await.is_none());
                    assert!(service.active_bundle_provenance().await.is_none());
                    let otlp = service.audit_otlp_json();
                    assert!(otlp.is_object());
                    let _ = service.world().shutdown().await;
                }
            });
        }
    }
}
