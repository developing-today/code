//! REC-06 deletion classifier tests (issue #18367, plan step 6).
//!
//! Oracles, per the plan: an independent deletion-authority
//! predicate (written here from the acceptance contract's T05/T06
//! rows, not from the implementation), and a scope-epoch/history
//! lifecycle model driven by generated sequences of ACL shrinks,
//! token revocations, scope epoch changes, moves, real deletions
//! with authoritative or advisory feeds, reviewed confirmations,
//! reappearances and provider degradation.
//!
//! Red state before this slice: `reconcile::deletion` was the inert
//! step-1 placeholder (only an `OWNING_STEP` constant), so the named
//! test could not compile against it — the recorded failing state.

use fleet_secrets::model::{
    LogicalId, NativeBinding, NativeId, Observation, Revision, ScopeEpoch, ScopeId,
};
use fleet_secrets::reconcile::deletion::{
    DeletionAuthority, DeletionEvidence, DeletionInput, Disposition, FeedAuthority, HoldReason,
    Lifecycle, MissingReason, ObservedItem, PriorBinding, ProviderHealth, ReviewedDeletion,
    classify, next_lifecycle,
};
use proptest::prelude::*;

const NATIVE: &str = "item-1";

fn binding(native: &str) -> NativeBinding {
    NativeBinding::new(NativeId::new(native), Revision::new("rev-1"))
}

fn prior(scope: &str, epoch: u64, lifecycle: Lifecycle) -> PriorBinding {
    PriorBinding {
        logical_id: LogicalId::new("logical-1"),
        binding: binding(NATIVE),
        scope_id: ScopeId::new(scope),
        scope_epoch: ScopeEpoch(epoch),
        lifecycle,
    }
}

fn seen(native: &str, scope: &str, epoch: u64) -> Observation<ObservedItem> {
    Observation::Known(ObservedItem {
        binding: binding(native),
        scope_id: ScopeId::new(scope),
        scope_epoch: ScopeEpoch(epoch),
    })
}

fn event(native: &str, scope: &str, epoch: u64, feed: FeedAuthority) -> DeletionEvidence {
    DeletionEvidence::NativeDeletionEvent {
        native_id: NativeId::new(native),
        scope_id: ScopeId::new(scope),
        scope_epoch: ScopeEpoch(epoch),
        feed,
    }
}

fn reviewed(native: &str, scope: &str, epoch: u64) -> DeletionEvidence {
    DeletionEvidence::Reviewed(ReviewedDeletion {
        decision_id: "decision-7".to_string(),
        logical_id: LogicalId::new("logical-1"),
        native_id: NativeId::new(native),
        scope_id: ScopeId::new(scope),
        scope_epoch: ScopeEpoch(epoch),
    })
}

fn omissions(reader: &str) -> Vec<DeletionEvidence> {
    vec![
        DeletionEvidence::ListingOmission {
            reader: reader.to_string(),
            complete_looking: true,
        },
        DeletionEvidence::ListingOmission {
            reader: reader.to_string(),
            complete_looking: true,
        },
        DeletionEvidence::LookupNotFound {
            reader: reader.to_string(),
        },
    ]
}

fn input(
    prior: PriorBinding,
    health: ProviderHealth,
    observation: Observation<ObservedItem>,
    evidence: Vec<DeletionEvidence>,
) -> DeletionInput {
    DeletionInput {
        prior,
        health,
        observation,
        evidence,
    }
}

#[test]
fn same_token_two_lists_and_404_are_not_delete_proof() {
    // One reader credential, two complete-looking listings that both
    // omit the item, and a 404 lookup: an ACL shrink looks exactly
    // like this (FI03). It is not deletion authority.
    let d = classify(&input(
        prior("vault-a", 3, Lifecycle::Live),
        ProviderHealth::Healthy,
        Observation::Absent,
        omissions("reader-1"),
    ));
    assert_eq!(
        d,
        Disposition::MissingUnverifiable(MissingReason::NoAuthority)
    );
    assert!(!d.permits_retirement());

    // Different readers do not make omission independent either.
    let mut more = omissions("reader-1");
    more.extend(omissions("reader-2"));
    let d = classify(&input(
        prior("vault-a", 3, Lifecycle::Live),
        ProviderHealth::Healthy,
        Observation::Absent,
        more,
    ));
    assert!(!d.permits_retirement());
}

#[test]
fn filtered_and_unanswered_lookups_hold_the_base() {
    for (obs, reason) in [
        (Observation::Inaccessible, MissingReason::Inaccessible),
        (Observation::Unknown, MissingReason::Unknown),
    ] {
        let mut evidence = omissions("reader-1");
        // Even an authoritative feed event cannot turn a filtered
        // lookup into absence.
        evidence.push(event(NATIVE, "vault-a", 3, FeedAuthority::Authoritative));
        let d = classify(&input(
            prior("vault-a", 3, Lifecycle::Live),
            ProviderHealth::Healthy,
            obs,
            evidence,
        ));
        assert_eq!(d, Disposition::MissingUnverifiable(reason));
    }
}

#[test]
fn an_authoritative_same_scope_event_confirms_the_deletion() {
    let d = classify(&input(
        prior("vault-a", 3, Lifecycle::Live),
        ProviderHealth::Healthy,
        Observation::Absent,
        vec![event(NATIVE, "vault-a", 3, FeedAuthority::Authoritative)],
    ));
    assert_eq!(
        d,
        Disposition::ConfirmedDeleted(DeletionAuthority::NativeDeletionEvent)
    );
    assert!(d.permits_retirement());
    assert_eq!(
        next_lifecycle(Lifecycle::Live, &d),
        Lifecycle::ConfirmedDeleted
    );
}

#[test]
fn events_that_do_not_match_the_binding_exactly_are_not_authority() {
    let cases = [
        (
            event(NATIVE, "vault-a", 3, FeedAuthority::Advisory),
            MissingReason::AdvisoryFeedOnly,
        ),
        (
            event(NATIVE, "vault-a", 4, FeedAuthority::Authoritative),
            MissingReason::ScopeEpochChanged,
        ),
        (
            event(NATIVE, "vault-b", 3, FeedAuthority::Authoritative),
            MissingReason::EvidenceMismatch,
        ),
        (
            event("item-2", "vault-a", 3, FeedAuthority::Authoritative),
            MissingReason::EvidenceMismatch,
        ),
        (
            reviewed(NATIVE, "vault-a", 2),
            MissingReason::ScopeEpochChanged,
        ),
        (
            reviewed("item-2", "vault-a", 3),
            MissingReason::EvidenceMismatch,
        ),
    ];
    for (evidence, reason) in cases {
        let d = classify(&input(
            prior("vault-a", 3, Lifecycle::Live),
            ProviderHealth::Healthy,
            Observation::Absent,
            vec![evidence.clone()],
        ));
        assert_eq!(
            d,
            Disposition::MissingUnverifiable(reason),
            "evidence {evidence:?}"
        );
    }
}

#[test]
fn a_reviewed_confirmation_is_an_explicit_typed_decision() {
    for obs in [
        Observation::Absent,
        Observation::Inaccessible,
        Observation::Unknown,
    ] {
        let d = classify(&input(
            prior("vault-a", 3, Lifecycle::Live),
            ProviderHealth::Healthy,
            obs,
            vec![reviewed(NATIVE, "vault-a", 3)],
        ));
        assert_eq!(
            d,
            Disposition::ConfirmedDeleted(DeletionAuthority::Reviewed {
                decision_id: "decision-7".to_string()
            })
        );
    }
}

#[test]
fn an_unseen_item_needs_the_review_even_behind_an_authoritative_event() {
    // Found by the lifecycle model: an authoritative event listed before
    // the review must not hide the review when the scan could not see.
    for obs in [Observation::Inaccessible, Observation::Unknown] {
        let event_only = classify(&input(
            prior("vault-a", 3, Lifecycle::Live),
            ProviderHealth::Healthy,
            obs.clone(),
            vec![event(NATIVE, "vault-a", 3, FeedAuthority::Authoritative)],
        ));
        assert!(!event_only.permits_retirement(), "{event_only:?}");
        let d = classify(&input(
            prior("vault-a", 3, Lifecycle::Live),
            ProviderHealth::Healthy,
            obs,
            vec![
                event(NATIVE, "vault-a", 3, FeedAuthority::Authoritative),
                reviewed(NATIVE, "vault-a", 3),
            ],
        ));
        assert_eq!(
            d,
            Disposition::ConfirmedDeleted(DeletionAuthority::Reviewed {
                decision_id: "decision-7".to_string()
            })
        );
    }
}

#[test]
fn a_move_to_another_scope_preserves_the_binding() {
    let d = classify(&input(
        prior("vault-a", 3, Lifecycle::Live),
        ProviderHealth::Healthy,
        seen(NATIVE, "vault-b", 9),
        omissions("reader-1"),
    ));
    assert_eq!(
        d,
        Disposition::Moved {
            scope_id: ScopeId::new("vault-b"),
            scope_epoch: ScopeEpoch(9)
        }
    );
    assert!(!d.permits_retirement());
}

#[test]
fn reappearance_after_a_recorded_deletion_is_a_conflict() {
    for lifecycle in [Lifecycle::ConfirmedDeleted, Lifecycle::Retired] {
        let d = classify(&input(
            prior("vault-a", 3, lifecycle),
            ProviderHealth::Healthy,
            seen(NATIVE, "vault-a", 3),
            vec![],
        ));
        assert_eq!(
            d,
            Disposition::ReappearanceConflict {
                recorded: lifecycle
            }
        );
        assert_eq!(next_lifecycle(lifecycle, &d), lifecycle, "no silent undo");
    }
}

#[test]
fn a_degraded_provider_stops_every_deletion_branch() {
    let d = classify(&input(
        prior("vault-a", 3, Lifecycle::Live),
        ProviderHealth::Degraded,
        Observation::Absent,
        vec![
            event(NATIVE, "vault-a", 3, FeedAuthority::Authoritative),
            reviewed(NATIVE, "vault-a", 3),
        ],
    ));
    assert_eq!(d, Disposition::Hold(HoldReason::ProviderDegraded));
}

#[test]
fn unsupported_items_are_untouched_and_visible_items_are_never_deleted() {
    let d = classify(&input(
        prior("vault-a", 3, Lifecycle::Live),
        ProviderHealth::Healthy,
        Observation::Unsupported,
        vec![reviewed(NATIVE, "vault-a", 3)],
    ));
    assert_eq!(d, Disposition::Untouched);
    let d = classify(&input(
        prior("vault-a", 3, Lifecycle::Live),
        ProviderHealth::Healthy,
        seen(NATIVE, "vault-a", 3),
        vec![event(NATIVE, "vault-a", 3, FeedAuthority::Authoritative)],
    ));
    assert_eq!(d, Disposition::Hold(HoldReason::ContradictoryEvidence));
    let d = classify(&input(
        prior("vault-a", 3, Lifecycle::Live),
        ProviderHealth::Healthy,
        seen(NATIVE, "vault-a", 3),
        vec![],
    ));
    assert_eq!(d, Disposition::Present);
}

#[test]
fn an_item_already_recorded_deleted_stays_deleted_while_gone() {
    let d = classify(&input(
        prior("vault-a", 3, Lifecycle::Retired),
        ProviderHealth::Healthy,
        Observation::Absent,
        omissions("reader-1"),
    ));
    assert_eq!(d, Disposition::AlreadyDeleted);
    assert!(!d.permits_retirement());
}

// ---------------------------------------------------------------- oracle

/// The deletion-authority predicate, restated independently from
/// the acceptance contract (T05/T06, P02): a live, bound item, a
/// healthy provider, and either a complete absence with an
/// authoritative same-native-ID, same-scope, same-epoch event, or a
/// reviewed decision for exactly that binding (which also covers a
/// lookup the scan could not see through, but never a visible or
/// unsupported item).
fn oracle_may_delete(i: &DeletionInput) -> bool {
    let p = &i.prior;
    let exact_event = i.evidence.iter().any(|e| {
        *e == DeletionEvidence::NativeDeletionEvent {
            native_id: p.binding.native_id.clone(),
            scope_id: p.scope_id.clone(),
            scope_epoch: p.scope_epoch,
            feed: FeedAuthority::Authoritative,
        }
    });
    let exact_review = i.evidence.iter().any(|e| match e {
        DeletionEvidence::Reviewed(r) => {
            r.logical_id == p.logical_id
                && r.native_id == p.binding.native_id
                && r.scope_id == p.scope_id
                && r.scope_epoch == p.scope_epoch
        }
        _ => false,
    });
    let live = p.lifecycle == Lifecycle::Live;
    let healthy = i.health == ProviderHealth::Healthy;
    let absent = i.observation == Observation::Absent;
    let unseen = matches!(
        i.observation,
        Observation::Inaccessible | Observation::Unknown
    );
    live && healthy && ((absent && (exact_event || exact_review)) || (unseen && exact_review))
}

fn arb_lifecycle() -> impl Strategy<Value = Lifecycle> {
    prop_oneof![
        Just(Lifecycle::Live),
        Just(Lifecycle::ConfirmedDeleted),
        Just(Lifecycle::Retired)
    ]
}

fn arb_native() -> impl Strategy<Value = &'static str> {
    prop_oneof![Just(NATIVE), Just("item-2")]
}

fn arb_scope() -> impl Strategy<Value = &'static str> {
    prop_oneof![Just("vault-a"), Just("vault-b")]
}

fn arb_evidence() -> impl Strategy<Value = DeletionEvidence> {
    prop_oneof![
        (
            any::<bool>(),
            prop_oneof![Just("reader-1"), Just("reader-2")]
        )
            .prop_map(
                |(complete_looking, reader)| DeletionEvidence::ListingOmission {
                    reader: reader.to_string(),
                    complete_looking,
                }
            ),
        prop_oneof![Just("reader-1"), Just("reader-2")].prop_map(|reader| {
            DeletionEvidence::LookupNotFound {
                reader: reader.to_string(),
            }
        }),
        (arb_native(), arb_scope(), 2u64..5, any::<bool>()).prop_map(
            |(native, scope, epoch, authoritative)| event(
                native,
                scope,
                epoch,
                if authoritative {
                    FeedAuthority::Authoritative
                } else {
                    FeedAuthority::Advisory
                }
            )
        ),
        (arb_native(), arb_scope(), 2u64..5).prop_map(|(n, s, e)| reviewed(n, s, e)),
    ]
}

fn arb_observation() -> impl Strategy<Value = Observation<ObservedItem>> {
    prop_oneof![
        Just(Observation::Absent),
        Just(Observation::Inaccessible),
        Just(Observation::Unknown),
        Just(Observation::Unsupported),
        (arb_native(), arb_scope(), 2u64..5).prop_map(|(n, s, e)| seen(n, s, e)),
    ]
}

fn arb_input() -> impl Strategy<Value = DeletionInput> {
    (
        arb_scope(),
        2u64..5,
        arb_lifecycle(),
        any::<bool>(),
        arb_observation(),
        proptest::collection::vec(arb_evidence(), 0..6),
    )
        .prop_map(
            |(scope, epoch, lifecycle, healthy, observation, evidence)| {
                input(
                    prior(scope, epoch, lifecycle),
                    if healthy {
                        ProviderHealth::Healthy
                    } else {
                        ProviderHealth::Degraded
                    },
                    observation,
                    evidence,
                )
            },
        )
}

proptest! {
    #[test]
    fn retirement_is_permitted_exactly_when_the_oracle_grants_authority(i in arb_input()) {
        let d = classify(&i);
        prop_assert_eq!(d.permits_retirement(), oracle_may_delete(&i), "{:?} -> {:?}", i, d);
    }

    #[test]
    fn omission_and_not_found_alone_never_delete(
        scope in arb_scope(),
        epoch in 2u64..5,
        evidence in proptest::collection::vec(
            prop_oneof![
                (any::<bool>(), prop_oneof![Just("reader-1"), Just("reader-2")]).prop_map(
                    |(c, r)| DeletionEvidence::ListingOmission { reader: r.to_string(), complete_looking: c }
                ),
                Just(DeletionEvidence::LookupNotFound { reader: "reader-1".to_string() }),
            ],
            0..8,
        ),
    ) {
        let d = classify(&input(
            prior(scope, epoch, Lifecycle::Live),
            ProviderHealth::Healthy,
            Observation::Absent,
            evidence,
        ));
        prop_assert_eq!(d, Disposition::MissingUnverifiable(MissingReason::NoAuthority));
    }

    #[test]
    fn a_seen_item_is_never_deleted_and_never_silently_resurrected(i in arb_input()) {
        let d = classify(&i);
        if let Observation::Known(item) = &i.observation {
            prop_assert!(!d.permits_retirement());
            if i.prior.lifecycle != Lifecycle::Live
                && item.binding.native_id == i.prior.binding.native_id
            {
                prop_assert_eq!(d, Disposition::ReappearanceConflict { recorded: i.prior.lifecycle });
            }
        }
    }
}

// ------------------------------------------------- lifecycle model (MBT)

#[derive(Debug, Clone, Copy)]
enum Step {
    /// A per-item ACL shrink: lookups answer 404, listings omit it.
    AclShrink,
    AclRestore,
    /// The reader token is revoked: lookups answer 401/403.
    TokenRevoked,
    TokenRestored,
    /// The scope's membership epoch advances.
    EpochBump,
    /// The caller re-binds the item at the current epoch (only
    /// meaningful when it is seen there).
    Rebind,
    /// The item moves to the other scope.
    Move,
    /// The item is really deleted; the feed reports it.
    Delete {
        authoritative: bool,
    },
    /// Someone reviews the current binding and confirms deletion.
    Review,
    /// The item reappears in its current scope.
    Reappear,
    Degrade,
    Recover,
}

fn arb_step() -> impl Strategy<Value = Step> {
    prop_oneof![
        Just(Step::AclShrink),
        Just(Step::AclRestore),
        Just(Step::TokenRevoked),
        Just(Step::TokenRestored),
        Just(Step::EpochBump),
        Just(Step::Rebind),
        Just(Step::Move),
        any::<bool>().prop_map(|authoritative| Step::Delete { authoritative }),
        Just(Step::Review),
        Just(Step::Reappear),
        Just(Step::Degrade),
        Just(Step::Recover),
    ]
}

struct World {
    exists: bool,
    scope: &'static str,
    epoch: u64,
    visible: bool,
    token_ok: bool,
    healthy: bool,
    feed: Vec<DeletionEvidence>,
    review: Option<DeletionEvidence>,
}

impl World {
    fn scan(&self) -> (Observation<ObservedItem>, Vec<DeletionEvidence>) {
        let mut evidence = self.feed.clone();
        evidence.extend(self.review.clone());
        let observation = if !self.token_ok {
            Observation::Inaccessible
        } else if self.exists && self.visible {
            seen(NATIVE, self.scope, self.epoch)
        } else {
            evidence.extend(omissions("reader-1"));
            Observation::Absent
        };
        (observation, evidence)
    }
}

proptest! {
    #[test]
    fn lifecycle_model_never_deletes_without_authority(
        steps in proptest::collection::vec(arb_step(), 1..16)
    ) {
        let mut world = World {
            exists: true,
            scope: "vault-a",
            epoch: 3,
            visible: true,
            token_ok: true,
            healthy: true,
            feed: Vec::new(),
            review: None,
        };
        let mut bound = prior("vault-a", 3, Lifecycle::Live);
        let mut authoritative_event_since_bind = false;
        for step in steps {
            match step {
                Step::AclShrink => world.visible = false,
                Step::AclRestore => world.visible = true,
                Step::TokenRevoked => world.token_ok = false,
                Step::TokenRestored => world.token_ok = true,
                Step::EpochBump => world.epoch += 1,
                Step::Rebind => {
                    if world.exists && world.scope == bound.scope_id.as_str() {
                        bound.scope_epoch = ScopeEpoch(world.epoch);
                    }
                }
                Step::Move => {
                    world.scope = if world.scope == "vault-a" { "vault-b" } else { "vault-a" };
                }
                Step::Delete { authoritative } => {
                    if world.exists {
                        world.exists = false;
                        let feed = if authoritative {
                            FeedAuthority::Authoritative
                        } else {
                            FeedAuthority::Advisory
                        };
                        world.feed.push(event(NATIVE, world.scope, world.epoch, feed));
                        authoritative_event_since_bind |= authoritative
                            && world.scope == bound.scope_id.as_str()
                            && world.epoch == bound.scope_epoch.0;
                    }
                }
                Step::Review => {
                    world.review = Some(reviewed(
                        NATIVE,
                        bound.scope_id.as_str(),
                        bound.scope_epoch.0,
                    ));
                }
                Step::Reappear => {
                    world.exists = true;
                    world.visible = true;
                    // A reappearance supersedes deletion evidence
                    // gathered before it: the scan that sees the
                    // item again yields Hold(ContradictoryEvidence)
                    // (or ReappearanceConflict), and the caller
                    // resolves that hold by dropping the stale
                    // event/review rather than replaying it as
                    // fresh authority on a later absence. Without
                    // this, Degrade -> Delete{authoritative} ->
                    // Reappear -> AclShrink -> Recover confirms
                    // deletion of a live, merely ACL-hidden item
                    // from the pre-reappearance event.
                    world.feed.clear();
                    world.review = None;
                    authoritative_event_since_bind = false;
                }
                Step::Degrade => world.healthy = false,
                Step::Recover => world.healthy = true,
            }
            let (observation, evidence) = world.scan();
            let i = input(
                bound.clone(),
                if world.healthy { ProviderHealth::Healthy } else { ProviderHealth::Degraded },
                observation.clone(),
                evidence,
            );
            let d = classify(&i);
            prop_assert_eq!(d.permits_retirement(), oracle_may_delete(&i), "{:?}", d);
            match &d {
                Disposition::ConfirmedDeleted(DeletionAuthority::NativeDeletionEvent) => {
                    // A feed confirmation means the item really went,
                    // in the bound scope and epoch.
                    prop_assert!(!world.exists);
                    prop_assert!(authoritative_event_since_bind);
                }
                Disposition::ConfirmedDeleted(DeletionAuthority::Reviewed { .. }) => {
                    prop_assert!(world.review.is_some());
                }
                _ => {
                    if world.exists && world.review.is_none() {
                        prop_assert!(!d.permits_retirement(), "a live item was deleted");
                    }
                }
            }
            if let Observation::Known(_) = observation {
                if bound.lifecycle != Lifecycle::Live {
                    prop_assert_eq!(&d, &Disposition::ReappearanceConflict { recorded: bound.lifecycle });
                }
            }
            if let Disposition::Moved { scope_id, scope_epoch } = &d {
                // The caller's mapping update: same native binding,
                // new scope.
                bound.scope_id = scope_id.clone();
                bound.scope_epoch = *scope_epoch;
                authoritative_event_since_bind = false;
            }
            bound.lifecycle = next_lifecycle(bound.lifecycle, &d);
        }
    }
}
