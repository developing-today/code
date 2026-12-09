#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::admission::AdmissionPipeline;
use id_events::admission::{EVENTS_DOMAIN, EventsAdmission};

#[test]
fn events_domain_constant_matches_contract() {
    assert_eq!(EVENTS_DOMAIN, "id/events");
}

#[test]
fn events_admission_new_exposes_pipeline() {
    let admission = EventsAdmission::new(AdmissionPipeline::default());
    let _pipeline: &AdmissionPipeline = admission.pipeline();
}

#[test]
fn events_admission_empty_batch_returns_empty_outcomes() {
    let admission = EventsAdmission::new(AdmissionPipeline::default());
    let outcomes = admission.admit_batch(&[]);
    assert!(outcomes.is_empty());
}
