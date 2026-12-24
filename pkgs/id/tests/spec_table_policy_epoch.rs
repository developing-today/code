//! Spec-derived test table (#20793, batch 2): deterministic
//! `FilePolicyEpochSource` and `DurableEpochReauthorizer` state transitions
//! on fixed inputs.
//!
//! Contract source: `pkgs/id/crates/id-store/src/admission.rs`
//! - `POLICY_EPOCH_UNREADABLE` (line 1399)
//! - `PolicyEpochError` (`Missing`, `Corrupt`, `Regression`, `Io`, lines 1405-1429)
//! - `FilePolicyEpochSource` & `parse_epoch_record` (lines 1487-1606)
//! - `DurableEpochReauthorizer` (lines 1623-1673)

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use ed25519_dalek::SigningKey;
use id::admission::{
    DurableEpochReauthorizer, FilePolicyEpochSource, POLICY_EPOCH_UNREADABLE, PolicyEpochError,
    PolicyEpochSource, Reauthorizer,
};
use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const DOMAIN: &str = "id/atlas";
const TENANT: &str = "tenant-a";

static COUNTER: AtomicU64 = AtomicU64::new(0);

fn temp_epoch_path(tag: &str) -> PathBuf {
    let id = COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "id-spec-table-policy-epoch-{}-{tag}-{id}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir.join("policy.epoch")
}

fn minted_receipt() -> (AdmissionReceipt, AdmissionContext) {
    let key = SigningKey::from_bytes(&[41u8; 32]);
    let payload = b"epoch-test".to_vec();
    let body = Body {
        domain: DOMAIN.to_owned(),
        context: TENANT.to_owned(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: "alice".to_owned(),
        key: key.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_owned(),
        payload_id: PayloadId::of(RAW, &payload).unwrap(),
        payload_length: payload.len() as u64,
    };
    let env = Envelope::sign(body, payload, &key).unwrap();
    let ctx = AdmissionContext::new("alice", TENANT, "admission:write").unwrap();
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", key.verifying_key().to_bytes());
    let gate = AdmissionGate::new(
        GatePolicy::admitting([DOMAIN.to_owned()]),
        dir,
        ScopeBindingAuthorizer,
    );
    let receipt = gate.admit(&env, &ctx).unwrap();
    (receipt, ctx)
}

#[test]
fn spec_table_file_policy_epoch_monotonic_transitions() {
    let path = temp_epoch_path("monotonic");
    let src = FilePolicyEpochSource::new(path.clone());
    assert_eq!(src.path(), path.as_path());

    // Missing file fails closed with Missing (not implicit 0)
    assert_eq!(src.current_epoch(), Err(PolicyEpochError::Missing));

    // Monotone advance table: (attempted, expected_result)
    let table: &[(u64, Result<u64, PolicyEpochError>)] = &[
        (0, Ok(0)),
        (
            0,
            Err(PolicyEpochError::Regression {
                current: 0,
                attempted: 0,
            }),
        ),
        (1, Ok(1)),
        (
            0,
            Err(PolicyEpochError::Regression {
                current: 1,
                attempted: 0,
            }),
        ),
        (
            1,
            Err(PolicyEpochError::Regression {
                current: 1,
                attempted: 1,
            }),
        ),
        (42, Ok(42)),
        (
            41,
            Err(PolicyEpochError::Regression {
                current: 42,
                attempted: 41,
            }),
        ),
        (u64::MAX, Ok(u64::MAX)),
        (
            u64::MAX,
            Err(PolicyEpochError::Regression {
                current: u64::MAX,
                attempted: u64::MAX,
            }),
        ),
    ];

    for (attempted, expected) in table {
        let got = src.advance_to(*attempted);
        assert_eq!(&got, expected, "advance_to({attempted})");
        if let Ok(val) = expected {
            // Fresh reader observes the persisted epoch
            let fresh = FilePolicyEpochSource::new(path.clone());
            assert_eq!(fresh.current_epoch(), Ok(*val));
        }
    }

    let _ = fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn spec_table_file_policy_epoch_corrupt_records_never_overwritten() {
    let corrupt_table: &[(&str, &str)] = &[
        ("empty", ""),
        ("newline_only", "\n"),
        ("double_newline", "5\n\n"),
        ("leading_space", " 5\n"),
        ("trailing_space", "5 \n"),
        ("negative", "-1\n"),
        ("plus_sign", "+1\n"),
        ("hex_prefix", "0x10\n"),
        ("non_numeric", "seven\n"),
        ("u64_overflow", "18446744073709551616\n"),
    ];

    for (name, raw) in corrupt_table {
        let path = temp_epoch_path(name);
        fs::write(&path, raw).unwrap();
        let src = FilePolicyEpochSource::new(path.clone());

        assert!(
            matches!(src.current_epoch(), Err(PolicyEpochError::Corrupt { .. })),
            "case {name}: current_epoch must be Corrupt"
        );
        assert!(
            matches!(src.advance_to(99), Err(PolicyEpochError::Corrupt { .. })),
            "case {name}: advance_to must refuse Corrupt without overwriting"
        );
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            *raw,
            "case {name}: corrupt bytes must remain intact"
        );
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    // Valid canonical text without trailing newline is also accepted
    let no_nl = temp_epoch_path("no-nl");
    fs::write(&no_nl, "123").unwrap();
    assert_eq!(
        FilePolicyEpochSource::new(no_nl.clone()).current_epoch(),
        Ok(123)
    );
    let _ = fs::remove_dir_all(no_nl.parent().unwrap());
}

struct CountingInnerReauth {
    calls: Arc<AtomicUsize>,
    allow: bool,
}

impl Reauthorizer for CountingInnerReauth {
    fn policy_epoch(&self) -> u64 {
        999
    }

    fn reauthorize(
        &self,
        _receipt: &AdmissionReceipt,
        _context: &AdmissionContext,
    ) -> Result<(), AdmissionRejection> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if self.allow {
            Ok(())
        } else {
            Err(AdmissionRejection::Unauthorized {
                problem: "inner-denied".to_owned(),
            })
        }
    }
}

#[test]
fn spec_table_durable_epoch_reauthorizer_fail_closed_and_delegation() {
    let (receipt, ctx) = minted_receipt();
    let path = temp_epoch_path("durable-reauth");
    let calls = Arc::new(AtomicUsize::new(0));

    // Case 1: Missing epoch -> sentinel POLICY_EPOCH_UNREADABLE, reauthorize fails closed before inner
    let reauth = DurableEpochReauthorizer::new(
        FilePolicyEpochSource::new(path.clone()),
        CountingInnerReauth {
            calls: calls.clone(),
            allow: true,
        },
    );
    assert_eq!(reauth.policy_epoch(), POLICY_EPOCH_UNREADABLE);
    let missing_err = reauth.reauthorize(&receipt, &ctx).unwrap_err();
    assert_eq!(missing_err.class(), "policy");
    assert_eq!(
        calls.load(Ordering::SeqCst),
        0,
        "inner must not run when epoch missing"
    );

    // Case 2: Corrupt epoch -> sentinel POLICY_EPOCH_UNREADABLE, reauthorize fails closed before inner
    fs::write(&path, "not-a-u64\n").unwrap();
    assert_eq!(reauth.policy_epoch(), POLICY_EPOCH_UNREADABLE);
    let corrupt_err = reauth.reauthorize(&receipt, &ctx).unwrap_err();
    assert_eq!(corrupt_err.class(), "policy");
    assert_eq!(
        calls.load(Ordering::SeqCst),
        0,
        "inner must not run when epoch corrupt"
    );

    // Case 3: Valid epoch -> reports durable epoch (not inner's 999) and delegates to inner
    fs::remove_file(&path).unwrap();
    reauth.source().advance_to(17).unwrap();
    assert_eq!(reauth.policy_epoch(), 17);
    assert!(reauth.reauthorize(&receipt, &ctx).is_ok());
    assert_eq!(calls.load(Ordering::SeqCst), 1);

    // Case 4: Valid epoch + inner denies -> propagates inner's rejection class
    let denying = DurableEpochReauthorizer::new(
        FilePolicyEpochSource::new(path.clone()),
        CountingInnerReauth {
            calls: calls.clone(),
            allow: false,
        },
    );
    let inner_err = denying.reauthorize(&receipt, &ctx).unwrap_err();
    assert_eq!(inner_err.class(), "unauthorized");
    assert_eq!(calls.load(Ordering::SeqCst), 2);

    let _ = fs::remove_dir_all(path.parent().unwrap());
}
