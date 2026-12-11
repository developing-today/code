use fleet_queue::work::completion::operation::{
    EffectStatus, EffectTarget, LinkKind, MergeMethod,
};

#[test]
fn merge_method_wire_spellings_are_canonical() {
    assert_eq!(MergeMethod::Merge.as_str(), "merge");
    assert_eq!(MergeMethod::Squash.as_str(), "squash");
    assert_eq!(MergeMethod::Rebase.as_str(), "rebase");
}

#[test]
fn effect_target_reports_required_link_and_reference() {
    let merge = EffectTarget::MergePr {
        repo: "developing-today/code".to_string(),
        number: 42,
        expected_head: "deadbeef".to_string(),
        method: MergeMethod::Squash,
    };
    assert_eq!(merge.required_link(), LinkKind::PrFor);
    assert_eq!(merge.reference(), ("developing-today/code", 42));
    assert!(merge.display_ref().contains("42"));

    let close = EffectTarget::CloseIssue {
        repo: "developing-today/code".to_string(),
        number: 10192,
    };
    assert_eq!(close.required_link(), LinkKind::Implements);
    assert_eq!(close.reference(), ("developing-today/code", 10192));
    assert!(close.display_ref().contains("10192"));
}

#[test]
fn effect_status_wire_names_and_readback_flags() {
    for status in [
        EffectStatus::Planned,
        EffectStatus::Sending,
        EffectStatus::Pending,
        EffectStatus::Unknown,
        EffectStatus::Confirmed,
        EffectStatus::Conflict,
        EffectStatus::FailedTerminal,
        EffectStatus::Skipped,
    ] {
        assert!(!status.as_str().is_empty());
    }
    assert!(EffectStatus::Pending.needs_readback());
    assert!(EffectStatus::Unknown.needs_readback());
    assert!(!EffectStatus::Confirmed.needs_readback());
    assert!(!EffectStatus::Skipped.needs_readback());
}
