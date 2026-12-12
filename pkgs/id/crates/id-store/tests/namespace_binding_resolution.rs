#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_core::graph::namespace_binding::{
    BindingComparison, BindingMode, LogicalObjectId, NamespaceBinding, OpenedNamespaceBinding,
};
use id_core::signed_envelope::LogicalGraphId;
use id_store::name_candidates::{ComparisonProfile, NameCandidateError, NamePath};
use id_store::namespace_binding_resolution::{
    BindingPriorityMatch, BindingQuorumMatch, BindingUpstream, resolve_priority_bindings,
    resolve_quorum_bindings,
};
use id_store::resolution_chain::QuorumPolicy;

const NOW: u64 = 100;

fn signer_key(seed: u8) -> [u8; 32] {
    SigningKey::from_bytes(&[seed; 32])
        .verifying_key()
        .to_bytes()
}

fn binding(
    seed: u8,
    namespace_id: LogicalGraphId,
    path: &[&str],
    comparison: BindingComparison,
    target: u8,
    expires_at: u64,
) -> OpenedNamespaceBinding {
    let key = SigningKey::from_bytes(&[seed; 32]);
    NamespaceBinding::new(
        namespace_id,
        path.iter().map(|part| (*part).to_owned()).collect(),
        comparison,
        LogicalObjectId::new([target; 32]),
        BindingMode::FollowCurrent,
        None,
        expires_at,
        None,
    )
    .unwrap()
    .sign(&format!("publisher-{seed}"), &key)
    .unwrap()
}

fn model_eligible(
    upstream: &BindingUpstream<'_>,
    binding: &OpenedNamespaceBinding,
    namespace_id: &LogicalGraphId,
    query: &NamePath,
    now: u64,
) -> bool {
    let record = binding.binding();
    if !upstream
        .authorized_publishers
        .contains(&binding.envelope().body.key)
        || record.namespace_id != *namespace_id
        || now >= record.lease_expires_at
    {
        return false;
    }
    let profile = match record.comparison {
        BindingComparison::Exact => ComparisonProfile::Exact,
        BindingComparison::NfkcCaseFold => ComparisonProfile::NfkcCaseFold,
    };
    if profile != query.profile() {
        return false;
    }
    let Ok(path) = NamePath::new(record.path_components.clone(), profile) else {
        return false;
    };
    path.comparison_key() == query.comparison_key()
}

/// Independent reference model for ordered first-match over eligible records.
fn model_priority(
    namespace_id: &LogicalGraphId,
    query: &NamePath,
    now: u64,
    upstreams: &[BindingUpstream<'_>],
) -> Option<BindingPriorityMatch> {
    for upstream in upstreams {
        let mut candidates = upstream
            .bindings
            .iter()
            .filter(|binding| model_eligible(upstream, binding, namespace_id, query, now))
            .cloned()
            .collect::<Vec<_>>();
        candidates.sort_by_key(|binding| binding.id().content_id().digest().to_vec());
        if !candidates.is_empty() {
            return Some(BindingPriorityMatch {
                authority: upstream.authority.to_owned(),
                candidates,
            });
        }
    }
    None
}

/// Independent reference model for distinct-upstream quorum and collisions.
fn model_quorum(
    namespace_id: &LogicalGraphId,
    query: &NamePath,
    now: u64,
    upstreams: &[BindingUpstream<'_>],
    required: usize,
) -> Option<BindingQuorumMatch> {
    let mut groups: BTreeMap<LogicalObjectId, BTreeMap<usize, Vec<OpenedNamespaceBinding>>> =
        BTreeMap::new();
    for (index, upstream) in upstreams.iter().enumerate() {
        let mut eligible = upstream
            .bindings
            .iter()
            .filter(|binding| model_eligible(upstream, binding, namespace_id, query, now))
            .cloned()
            .collect::<Vec<_>>();
        eligible.sort_by_key(|binding| binding.id().content_id().digest().to_vec());
        for binding in eligible {
            groups
                .entry(binding.binding().target)
                .or_default()
                .entry(index)
                .or_default()
                .push(binding);
        }
    }
    let (target, by_upstream) = groups
        .into_iter()
        .filter(|(_, by_upstream)| by_upstream.len() >= required)
        .min_by(|(left_target, left), (right_target, right)| {
            left.keys()
                .next()
                .cmp(&right.keys().next())
                .then_with(|| left_target.cmp(right_target))
        })?;
    let mut agreeing_authorities = Vec::new();
    let mut candidates = Vec::new();
    for (index, mut bindings) in by_upstream {
        agreeing_authorities.push(upstreams[index].authority.to_owned());
        candidates.append(&mut bindings);
    }
    Some(BindingQuorumMatch {
        target,
        agreeing_authorities,
        candidates,
    })
}

#[test]
fn binding_priority_and_quorum_match_the_reference_model() {
    let namespace = LogicalGraphId::new([0x11; 32]);
    let other_namespace = LogicalGraphId::new([0x99; 32]);
    let query = NamePath::new(["worlds", "chess"], ComparisonProfile::Exact).unwrap();
    let first = vec![
        binding(
            1,
            namespace,
            &["worlds", "chess"],
            BindingComparison::Exact,
            0x11,
            200,
        ),
        binding(
            1,
            namespace,
            &["worlds", "chess"],
            BindingComparison::Exact,
            0x11,
            220,
        ),
        binding(
            1,
            namespace,
            &["worlds", "chess"],
            BindingComparison::Exact,
            0x22,
            220,
        ),
        binding(
            9,
            namespace,
            &["worlds", "chess"],
            BindingComparison::Exact,
            0x33,
            220,
        ),
        binding(
            1,
            namespace,
            &["worlds", "chess"],
            BindingComparison::Exact,
            0x44,
            100,
        ),
        binding(
            1,
            namespace,
            &["worlds", "checkers"],
            BindingComparison::Exact,
            0x55,
            220,
        ),
        binding(
            1,
            other_namespace,
            &["worlds", "chess"],
            BindingComparison::Exact,
            0x66,
            220,
        ),
    ];
    let second = vec![binding(
        2,
        namespace,
        &["worlds", "chess"],
        BindingComparison::Exact,
        0x11,
        220,
    )];
    let third = vec![binding(
        3,
        namespace,
        &["worlds", "chess"],
        BindingComparison::Exact,
        0x22,
        220,
    )];
    let authorized_first = BTreeSet::from([signer_key(1)]);
    let authorized_second = BTreeSet::from([signer_key(2)]);
    let authorized_third = BTreeSet::from([signer_key(3)]);
    let upstreams = [
        BindingUpstream {
            authority: "community-games",
            bindings: &first,
            authorized_publishers: &authorized_first,
        },
        BindingUpstream {
            authority: "default-upstream",
            bindings: &second,
            authorized_publishers: &authorized_second,
        },
        BindingUpstream {
            authority: "club-games",
            bindings: &third,
            authorized_publishers: &authorized_third,
        },
    ];

    let expected_priority = model_priority(&namespace, &query, NOW, &upstreams);
    let actual_priority = resolve_priority_bindings(&namespace, &query, NOW, &upstreams).unwrap();
    assert_eq!(actual_priority, expected_priority);
    let priority = actual_priority.unwrap();
    assert_eq!(priority.authority, "community-games");
    assert_eq!(priority.candidates.len(), 3);
    assert_eq!(
        priority
            .candidates
            .iter()
            .map(|candidate| candidate.binding().target.as_bytes()[0])
            .collect::<BTreeSet<_>>(),
        BTreeSet::from([0x11, 0x22])
    );

    let policy = QuorumPolicy::new(2).unwrap();
    let expected_quorum = model_quorum(&namespace, &query, NOW, &upstreams, policy.required());
    let actual_quorum =
        resolve_quorum_bindings(&namespace, &query, NOW, &upstreams, policy).unwrap();
    assert_eq!(actual_quorum, expected_quorum);
    let quorum = actual_quorum.unwrap();
    assert_eq!(quorum.target, LogicalObjectId::new([0x11; 32]));
    assert_eq!(
        quorum.agreeing_authorities,
        ["community-games", "default-upstream"]
    );
    // Two same-target candidates from one upstream remain visible but count
    // as only one upstream vote; target 0x22 also has one valid second vote.
    assert_eq!(quorum.candidates.len(), 3);

    let too_large = QuorumPolicy::new(4).unwrap();
    assert!(matches!(
        resolve_quorum_bindings(&namespace, &query, NOW, &upstreams, too_large),
        Err(NameCandidateError::Invalid(_))
    ));
}

#[test]
fn binding_profile_mapping_uses_namepath_normalization_and_excludes_expiry_boundary() {
    let namespace = LogicalGraphId::new([0x41; 32]);
    let query = NamePath::new(["worlds", "chess"], ComparisonProfile::NfkcCaseFold).unwrap();
    let bindings = vec![
        binding(
            4,
            namespace,
            &["WORLDS", "Chess"],
            BindingComparison::NfkcCaseFold,
            0x51,
            200,
        ),
        binding(
            4,
            namespace,
            &["worlds", "chess"],
            BindingComparison::Exact,
            0x52,
            200,
        ),
        binding(
            4,
            namespace,
            &["worlds", "chess"],
            BindingComparison::NfkcCaseFold,
            0x53,
            NOW,
        ),
    ];
    let authorized = BTreeSet::from([signer_key(4)]);
    let upstreams = [BindingUpstream {
        authority: "community-games",
        bindings: &bindings,
        authorized_publishers: &authorized,
    }];
    let result = resolve_priority_bindings(&namespace, &query, NOW, &upstreams)
        .unwrap()
        .unwrap();
    assert_eq!(result.candidates.len(), 1);
    assert_eq!(
        result.candidates[0].binding().target,
        LogicalObjectId::new([0x51; 32])
    );
}
