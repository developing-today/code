#![allow(missing_docs)]

use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionRejection, GatePolicy, MAX_CONTEXT_BYTES,
    ScopeBindingAuthorizer, SignerDirectory, StaticSignerDirectory,
};

#[test]
fn admission_context_validates_bounds_and_ascii_graphic_fields() {
    let exact = "x".repeat(MAX_CONTEXT_BYTES);
    let ok = AdmissionContext::new("signer-1", exact.clone(), "admission:write");
    assert!(ok.is_ok());
    if let Ok(ctx) = ok {
        assert_eq!(ctx.principal(), "signer-1");
        assert_eq!(ctx.tenant_scope(), exact);
        assert_eq!(ctx.authorization_scope(), "admission:write");
    }

    let too_long = "x".repeat(MAX_CONTEXT_BYTES + 1);
    let cases = [
        (AdmissionContext::new("", "tenant", "write"), "principal"),
        (
            AdmissionContext::new("has space", "tenant", "write"),
            "principal",
        ),
        (
            AdmissionContext::new("signer", too_long, "write"),
            "tenant_scope",
        ),
        (
            AdmissionContext::new("signer", "tenant\n", "write"),
            "tenant_scope",
        ),
        (
            AdmissionContext::new("signer", "tenant", "café"),
            "authorization_scope",
        ),
    ];

    for (result, expected_field) in cases {
        match result {
            Err(err @ AdmissionRejection::InvalidContext { field, .. }) => {
                assert_eq!(field, expected_field);
                assert_eq!(err.class(), "malformed");
                assert!(format!("{err}").contains(expected_field));
            }
            other => {
                assert!(
                    matches!(other, Err(AdmissionRejection::InvalidContext { .. })),
                    "expected InvalidContext for {expected_field}"
                );
            }
        }
    }
}

#[test]
fn gate_policy_filters_domains_and_clamps_payload_budget() {
    let default_policy = GatePolicy::default();
    let hard_budget = default_policy.max_payload_bytes();
    assert!(hard_budget > 0);
    assert!(default_policy.admits_domain("id.world/v1"));
    assert!(!default_policy.admits_domain(""));
    assert!(!default_policy.admits_domain("bad domain"));
    assert!(!default_policy.admits_domain("bad\tdomain"));

    let narrowed = GatePolicy::admitting(["alpha".to_owned(), "beta".to_owned()])
        .with_max_payload_bytes(1024);
    assert_eq!(narrowed.max_payload_bytes(), 1024);
    assert!(narrowed.admits_domain("alpha"));
    assert!(narrowed.admits_domain("beta"));
    assert!(!narrowed.admits_domain("gamma"));

    // Widening past the hard budget clamps back to the profile default budget.
    let clamped = GatePolicy::default().with_max_payload_bytes(u64::MAX);
    assert_eq!(clamped.max_payload_bytes(), hard_budget);
}

#[test]
fn static_signer_directory_registers_and_replaces_keys() {
    let mut dir = StaticSignerDirectory::new();
    assert!(!dir.contains("alice"));
    assert_eq!(dir.key_for("alice"), None);

    let key1 = [0x11u8; 32];
    let key2 = [0x22u8; 32];
    dir.register("alice", key1);
    assert!(dir.contains("alice"));
    assert_eq!(dir.key_for("alice"), Some(key1));

    dir.register("alice", key2);
    assert_eq!(dir.key_for("alice"), Some(key2));
    assert_eq!(dir.key_for("bob"), None);
}

#[test]
fn admission_gate_rejects_malformed_wire_bytes_and_classifies_rejections() {
    let Ok(ctx) = AdmissionContext::new("alice", "tenant-a", "admission:write") else {
        return;
    };
    let gate = AdmissionGate::new(
        GatePolicy::default(),
        StaticSignerDirectory::new(),
        ScopeBindingAuthorizer,
    );
    assert!(format!("{gate:?}").contains("AdmissionGate"));

    for bad_bytes in [b"".as_slice(), b"\xff\xfe\xfd".as_slice()] {
        let res = gate.admit_canonical(bad_bytes, &ctx);
        assert!(matches!(res, Err(AdmissionRejection::Malformed(_))));
        if let Err(err) = res {
            assert_eq!(err.class(), "malformed");
        }
    }

    assert_eq!(AdmissionRejection::BadSignature.class(), "bad_signature");
    assert_eq!(
        AdmissionRejection::SignerBinding {
            signer_id: "alice".to_owned(),
            problem: "unknown signer",
        }
        .class(),
        "signer_binding"
    );
    assert_eq!(
        AdmissionRejection::Unauthorized {
            problem: "scope mismatch".to_owned(),
        }
        .class(),
        "unauthorized"
    );
    assert_eq!(
        AdmissionRejection::Policy {
            problem: "domain refused".to_owned(),
        }
        .class(),
        "policy"
    );
}
