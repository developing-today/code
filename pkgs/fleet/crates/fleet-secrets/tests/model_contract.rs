use fleet_secrets::SecretValue;
use fleet_secrets::model::{
    FieldValue, GuardLevel, LogicalId, MappingVersion, NativeBinding, NativeId, Observation,
    PolicyVersion, Revision, ScopeEpoch, ScopeId,
};

#[test]
fn identity_newtypes_preserve_exact_strings_and_ordering() {
    let lid = LogicalId::new("item-alpha");
    let nid = NativeId::new("native-001");
    let rev = Revision::new("rev-42");
    let sid = ScopeId::new("scope-prod");

    assert_eq!(lid.as_str(), "item-alpha");
    assert_eq!(nid.as_str(), "native-001");
    assert_eq!(rev.as_str(), "rev-42");
    assert_eq!(sid.as_str(), "scope-prod");

    let binding = NativeBinding::new(nid.clone(), rev.clone());
    assert_eq!(binding.native_id, nid);
    assert_eq!(binding.revision, rev);
    assert!(ScopeEpoch(1) < ScopeEpoch(2));
    assert!(MappingVersion(1) < MappingVersion(2));
    assert!(PolicyVersion(1) < PolicyVersion(2));
}

#[test]
fn field_value_tags_protection_and_debug_redaction() {
    let null_val = FieldValue::Null;
    let empty_val = FieldValue::Empty;
    let secret_val = FieldValue::Present(SecretValue::from_resolved("top-secret-pw".to_string()));

    assert_eq!(null_val.tag(), "null");
    assert!(!null_val.is_protected());
    assert_eq!(empty_val.tag(), "empty");
    assert!(!empty_val.is_protected());
    assert_eq!(secret_val.tag(), "present");
    assert!(secret_val.is_protected());

    let dbg = format!("{secret_val:?}");
    assert!(!dbg.contains("top-secret-pw"));

    let obs: Observation<FieldValue> = Observation::Known(FieldValue::Empty);
    assert!(matches!(obs, Observation::Known(FieldValue::Empty)));
    assert_ne!(GuardLevel::AtomicPrecondition, GuardLevel::Unguarded);
}
