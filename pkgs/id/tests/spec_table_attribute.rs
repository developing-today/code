//! Spec-derived test table: Signed Attribute Definitions (issue #20793).
//!
//! Contract source: `pkgs/id/crates/id-core/src/graph/attribute.rs`.
//!
//! - `TenantId::parse` accepts exactly 32 lowercase hex characters and rejects
//!   uppercase, non-hex, short, and long strings with `MalformedScope`.
//! - `AppendMode`, `Audience`, and `AdmissionRule` wire codecs round-trip
//!   bijectively and reject unknown strings; `AppendMode::accepts_submissions`
//!   is false only for `Closed`.
//! - `AttributeScope::validate` and `AttributeDefinition::validate` enforce
//!   non-empty bounded names (`1..=128`, no `'/'`), kinds (`1..=64`), retention
//!   policy IDs (`1..=128`), and `revision >= 1`.
//! - `AttributeDefinition::sign` and `open` preserve the definition and verify
//!   envelope domain (`id/attribute-definition`), tenant context binding, and
//!   non-self-reference.
//! - `authorize_definition` and `check_policy_revision` enforce `TenantAuthority`
//!   define/edit-policy checks, strict `revision + 1`, predecessor chaining,
//!   immutable scope, and default-deny cross-tenant references.
//!
//! Coverage statement: covers `TenantId`, `AppendMode`, `Audience`,
//! `AdmissionRule`, `AttributeScope`, `AttributeDefinition`, `open`,
//! `authorize_definition`, `check_policy_revision`, and `AttributeError::class`.
//!
//! ABI.md Boundary Note (2026-12-31, Run 215):
//! - Audited against `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`,
//!   `pkgs/id/examples/roc-web-wasm/ABI.md`, `pkgs/id/examples/roc-web-wasm/platform.roc`,
//!   and `pkgs/id/examples/roc-stdio/platform.roc`.
//! - Pure Rust spec-table test suite; declares no FFI exports,
//!   host shims, or Roc platform bindings (zero ABI drift).
//! - Refs #20792, Refs #20785.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::{SigningKey, VerifyingKey};
use id_core::graph::attribute::{
    ATTRIBUTE_DEFINITION_DOMAIN, AdmissionRule, AppendMode, AttributeDefinition, AttributeError,
    AttributeScope, Audience, AuthorityOp, MAX_KIND_BYTES, MAX_NAME_BYTES, MAX_POLICY_ID_BYTES,
    TenantAuthority, TenantId, authorize_definition, check_policy_revision, open,
};
use id_core::graph::space_binding::SpaceAddress;
use id_core::graph::term::ObjectRef;
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::{ContentId, HashProfile};

const TENANT_A: &str = "0123456789abcdef0123456789abcdef";
const TENANT_B: &str = "fedcba9876543210fedcba9876543210";

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn content_ref(seed: u8) -> ObjectRef {
    ObjectRef::Content(ContentId::new(HashProfile::RawBlake3_256, [seed; 32]))
}

fn sample_def(tenant: &str, name: &str, revision: u64) -> AttributeDefinition {
    let owner_key = key(1).verifying_key().to_bytes();
    AttributeDefinition {
        scope: AttributeScope {
            tenant: TenantId::parse(tenant).unwrap(),
            owner_space: SpaceAddress::for_key(owner_key).unwrap(),
            target: content_ref(0x11),
            name: name.to_owned(),
        },
        kind: "text".to_owned(),
        schema_ref: Some(content_ref(0x22)),
        audience: Audience::Members,
        append_mode: AppendMode::Moderated,
        admission_rule: AdmissionRule::Admins,
        retention_policy_id: "retain-30d".to_owned(),
        revision,
    }
}

struct MockAuthority {
    allowed: BTreeSet<(String, [u8; 32], u8)>,
    ref_tenants: BTreeMap<[u8; 32], TenantId>,
    shared_pairs: BTreeSet<(String, String)>,
}

impl MockAuthority {
    fn new() -> Self {
        Self {
            allowed: BTreeSet::new(),
            ref_tenants: BTreeMap::new(),
            shared_pairs: BTreeSet::new(),
        }
    }

    fn op_code(op: AuthorityOp) -> u8 {
        match op {
            AuthorityOp::Define => 1,
            AuthorityOp::EditPolicy => 2,
        }
    }

    fn grant(&mut self, tenant: &str, key: &SigningKey, op: AuthorityOp) {
        self.allowed.insert((
            tenant.to_owned(),
            key.verifying_key().to_bytes(),
            Self::op_code(op),
        ));
    }
}

impl TenantAuthority for MockAuthority {
    fn authorize(&self, tenant: &TenantId, principal: &VerifyingKey, op: AuthorityOp) -> bool {
        self.allowed.contains(&(
            tenant.as_str().to_owned(),
            principal.to_bytes(),
            Self::op_code(op),
        ))
    }

    fn tenant_of_reference(&self, reference: &ObjectRef) -> Option<TenantId> {
        let digest = match reference {
            ObjectRef::Envelope(id) => *id.content_id().digest(),
            ObjectRef::Content(id) => *id.digest(),
        };
        self.ref_tenants.get(&digest).cloned()
    }

    fn allows_shared_reference(&self, from: &TenantId, to: &TenantId) -> bool {
        self.shared_pairs
            .contains(&(from.as_str().to_owned(), to.as_str().to_owned()))
    }
}

#[test]
fn tenant_id_parse_table() {
    let ok = TenantId::parse(TENANT_A).unwrap();
    assert_eq!(ok.as_str(), TENANT_A);
    assert_eq!(ok.to_string(), TENANT_A);

    for bad in [
        "",
        "0123456789abcdef",
        "0123456789ABCDEF0123456789ABCDEF",
        "0123456789abcdef0123456789abcdeg",
        "0123456789abcdef0123456789abcdef0",
    ] {
        let err = TenantId::parse(bad).unwrap_err();
        assert!(matches!(err, AttributeError::MalformedScope(_)));
        assert_eq!(err.class(), "malformed");
    }
}

#[test]
fn wire_enum_roundtrip_and_submission_acceptance_table() {
    for (mode, wire, accepts) in [
        (AppendMode::Closed, "closed", false),
        (AppendMode::Open, "open", true),
        (AppendMode::Moderated, "moderated", true),
    ] {
        assert_eq!(mode.as_wire(), wire);
        assert_eq!(AppendMode::from_wire(wire), Some(mode));
        assert_eq!(mode.accepts_submissions(), accepts);
    }
    assert_eq!(AppendMode::from_wire("CLOSED"), None);
    assert_eq!(AppendMode::from_wire("unknown"), None);

    for (aud, wire) in [
        (Audience::Private, "private"),
        (Audience::Members, "members"),
        (Audience::Public, "public"),
    ] {
        assert_eq!(aud.as_wire(), wire);
        assert_eq!(Audience::from_wire(wire), Some(aud));
    }
    assert_eq!(Audience::from_wire("everyone"), None);

    for (rule, wire) in [
        (AdmissionRule::OwnerOnly, "owner_only"),
        (AdmissionRule::Admins, "admins"),
        (AdmissionRule::Members, "members"),
        (AdmissionRule::AdminsAndMembers, "admins_and_members"),
    ] {
        assert_eq!(rule.as_wire(), wire);
        assert_eq!(AdmissionRule::from_wire(wire), Some(rule));
    }
    assert_eq!(AdmissionRule::from_wire("all"), None);
}

#[test]
fn validation_boundaries_and_cbor_roundtrip() {
    let valid = sample_def(TENANT_A, "comments", 1);
    valid.validate().unwrap();
    let bytes = valid.payload_bytes().unwrap();
    let decoded = AttributeDefinition::from_payload(&bytes).unwrap();
    assert_eq!(decoded, valid);

    // Invalid names: empty, slash, oversize
    for bad_name in ["", "a/b", &"x".repeat(MAX_NAME_BYTES + 1)] {
        let mut d = valid.clone();
        d.scope.name = bad_name.to_owned();
        assert!(matches!(
            d.validate(),
            Err(AttributeError::MalformedScope(_))
        ));
    }

    // Invalid kind, retention_policy_id, revision == 0
    let mut bad_kind = valid.clone();
    bad_kind.kind = "k".repeat(MAX_KIND_BYTES + 1);
    assert!(matches!(
        bad_kind.validate(),
        Err(AttributeError::Field { field: "kind", .. })
    ));

    let mut bad_policy = valid.clone();
    bad_policy.retention_policy_id = "p".repeat(MAX_POLICY_ID_BYTES + 1);
    assert!(matches!(
        bad_policy.validate(),
        Err(AttributeError::Field {
            field: "retention_policy",
            ..
        })
    ));

    let mut rev0 = valid.clone();
    rev0.revision = 0;
    assert!(matches!(
        rev0.validate(),
        Err(AttributeError::Field {
            field: "revision",
            ..
        })
    ));
}

#[test]
fn sign_open_and_policy_revision_authorization_table() {
    let owner = key(7);
    let outsider = key(8);
    let dispatch = ProfileDispatch::default();

    let v1_def = sample_def(TENANT_A, "bio", 1);
    let v1 = v1_def.sign("owner", &owner, None).unwrap();
    assert_eq!(v1.envelope.body.domain, ATTRIBUTE_DEFINITION_DOMAIN);
    let reopened = open(v1.envelope.clone(), &dispatch).unwrap();
    assert_eq!(reopened.id, v1.id);
    assert_eq!(reopened.definition, v1_def);

    // Wrong domain rejected before payload decode
    let mut bad_domain_env = v1.envelope.clone();
    bad_domain_env.body.domain = "id/other".to_owned();
    let err = open(bad_domain_env, &dispatch).unwrap_err();
    assert!(matches!(err, AttributeError::WrongDomain(_)));
    assert_eq!(err.class(), "malformed");

    let mut auth = MockAuthority::new();
    assert_eq!(
        authorize_definition(&auth, &v1),
        Err(AttributeError::TenantDenied)
    );
    auth.grant(TENANT_A, &owner, AuthorityOp::Define);
    authorize_definition(&auth, &v1).unwrap();

    // Cross-tenant reference is default-deny, allowed when explicitly shared
    auth.ref_tenants
        .insert([0x22; 32], TenantId::parse(TENANT_B).unwrap());
    assert_eq!(
        authorize_definition(&auth, &v1),
        Err(AttributeError::CrossTenantReference)
    );
    auth.shared_pairs
        .insert((TENANT_A.to_owned(), TENANT_B.to_owned()));
    authorize_definition(&auth, &v1).unwrap();

    // Valid policy revision v2
    let mut v2_def = v1_def.clone();
    v2_def.revision = 2;
    v2_def.append_mode = AppendMode::Open;
    let v2 = v2_def.sign("owner", &owner, Some(v1.id)).unwrap();
    assert_eq!(
        check_policy_revision(&auth, &v1, &v2),
        Err(AttributeError::UnauthorizedPolicyEdit)
    );
    auth.grant(TENANT_A, &owner, AuthorityOp::EditPolicy);
    check_policy_revision(&auth, &v1, &v2).unwrap();

    // Missing predecessor, skipped revision, changed scope, and unauthorized signer
    let v2_no_pred = v2_def.sign("owner", &owner, None).unwrap();
    assert_eq!(
        check_policy_revision(&auth, &v1, &v2_no_pred),
        Err(AttributeError::MissingPredecessor)
    );

    let mut v3_skip = v1_def.clone();
    v3_skip.revision = 3;
    let v3 = v3_skip.sign("owner", &owner, Some(v1.id)).unwrap();
    assert_eq!(
        check_policy_revision(&auth, &v1, &v3),
        Err(AttributeError::RevisionMismatch)
    );

    let mut moved_scope = v2_def.clone();
    moved_scope.scope.name = "bio_moved".to_owned();
    let v2_moved = moved_scope.sign("owner", &owner, Some(v1.id)).unwrap();
    assert_eq!(
        check_policy_revision(&auth, &v1, &v2_moved),
        Err(AttributeError::ScopeChanged)
    );

    let v2_outsider = v2_def.sign("outsider", &outsider, Some(v1.id)).unwrap();
    assert_eq!(
        check_policy_revision(&auth, &v1, &v2_outsider),
        Err(AttributeError::UnauthorizedPolicyEdit)
    );
}
