//! Slice 5 remainder (#13525, design #6436 §8) acceptance: the
//! corpus-wide acceptance harness evaluates the design's eight
//! decidable checks over a completed import — manifest, persisted
//! fidelity report, row/schema records, and the repeat-import plan —
//! and every check names its oracle. The oracle is the design itself:
//! each check is the yes/no query §8 states, run over a fixture
//! corpus whose known counts and scoping are fixed below. Negative
//! cases tamper with one input at a time and require exactly the
//! corresponding check to fail (a check that cannot fail is not a
//! check).

use std::collections::BTreeMap;

use id_import_notion::comments::{CommentClaim, CommentsCoverage};
use id_import_notion::content::{Externalised, LossLedger, MissingFile, ReferenceSurface};
use id_import_notion::databases::{SchemaClaim, SchemaClaimRecord};
use id_import_notion::harness::{CheckStatus, HarnessInputs, evaluate_harness};
use id_import_notion::reimport::{ReimportPlan, plan_reimport};
use id_import_notion::rows::{
    ExternalisedReason, ExternalisedRelation, PropertyClaim, RelationReference, RelationSide,
    RelationType, RowClaimKind, RowConversion,
};
use id_import_notion::{Inventory, InventoryObject, Manifest, NOTION_API_VERSION, Outcome, Stage};
use serde_json::json;

const CLEAN: &str = "aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa";
const MESSY: &str = "bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbbb";
const PUBLISHED: &str = "cccccccc-cccc-cccc-cccc-cccccccccccc";
const DATABASE: &str = "dddddddd-dddd-dddd-dddd-dddddddddddd";
const SOURCE_ONE: &str = "11111111-1111-1111-1111-111111111111";
const SOURCE_TWO: &str = "22222222-2222-2222-2222-222222222222";
const ROW_ONE: &str = "eeeeeeee-eeee-eeee-eeee-eeeeeeeeeeee";
const ROW_TWO: &str = "ffffffff-ffff-ffff-ffff-ffffffffffff";
const OUTSIDE_ROW: &str = "99999999-9999-9999-9999-999999999999";

fn object(id: &str, kind: &str) -> InventoryObject {
    InventoryObject {
        id: id.to_owned(),
        kind: kind.to_owned(),
        parent_id: None,
        source: json!({"object": kind, "id": id}),
    }
}

fn inventory() -> Inventory {
    let mut inventory = Inventory {
        workspace_edition: Some("business".into()),
        ..Inventory::default()
    };
    for (id, kind) in [
        (CLEAN, "page"),
        (MESSY, "page"),
        (PUBLISHED, "page"),
        (ROW_ONE, "page"),
        (ROW_TWO, "page"),
        (DATABASE, "database"),
    ] {
        inventory.objects.insert(id.to_owned(), object(id, kind));
    }
    inventory.visible_shares = vec![PUBLISHED.to_owned()];
    // Data sources carry their parent database id, exactly as the
    // production inventory builder sets it (lib.rs) and as the
    // re-import membership validation requires.
    let mut source_one = object(SOURCE_ONE, "data_source");
    source_one.parent_id = Some(DATABASE.to_owned());
    let mut source_two = object(SOURCE_TWO, "data_source");
    source_two.parent_id = Some(DATABASE.to_owned());
    inventory
        .data_sources
        .insert(DATABASE.to_owned(), vec![source_one, source_two]);
    inventory
}

fn schema_claim(
    source: &str,
    property_id: &str,
    name: &str,
    property_type: &str,
) -> SchemaClaimRecord {
    SchemaClaimRecord {
        database_id: DATABASE.to_owned(),
        database_note_id: "note-database".to_owned(),
        claim: SchemaClaim {
            data_source_id: source.to_owned(),
            property_id: property_id.to_owned(),
            property_name: name.to_owned(),
            property_type: property_type.to_owned(),
            definition: json!({"id": property_id, "type": property_type}),
        },
        superseded: false,
    }
}

fn property_claim(
    source: &str,
    property_id: &str,
    name: &str,
    property_type: &str,
) -> PropertyClaim {
    PropertyClaim {
        kind: RowClaimKind::Value,
        data_source_id: source.to_owned(),
        property_id: property_id.to_owned(),
        property_name: name.to_owned(),
        property_type: property_type.to_owned(),
        value: json!({}),
        definition: None,
    }
}

fn relation_type(source: &str, property_id: &str) -> RelationType {
    RelationType::Single {
        side: RelationSide {
            data_source_id: source.to_owned(),
            property_id: property_id.to_owned(),
        },
    }
}

/// A completed import of the fixture corpus: two plain pages (one
/// degraded by an unfetchable file, one published to the web), and a
/// multi-source database whose sources share a colliding property
/// name with different types, with a relation defined in source one
/// only.
fn completed_manifest() -> Manifest {
    let mut manifest = Manifest::new(
        "ws-fixture".into(),
        vec!["api".into()],
        NOTION_API_VERSION.into(),
        inventory(),
    )
    .unwrap();
    for (page, note) in [
        (CLEAN, "note-clean"),
        (MESSY, "note-messy"),
        (PUBLISHED, "note-published"),
        (ROW_ONE, "note-row-one"),
        (ROW_TWO, "note-row-two"),
    ] {
        manifest.page_id_to_note_id.insert(page.into(), note.into());
    }
    manifest
        .database_id_to_note_id
        .insert(DATABASE.into(), "note-database".into());

    for page in [CLEAN, PUBLISHED, ROW_ONE, ROW_TWO, DATABASE] {
        manifest
            .record_progress(page, Stage::Report, Outcome::Clean, None)
            .unwrap();
    }
    manifest
        .record_progress(
            MESSY,
            Stage::Report,
            Outcome::Degraded,
            Some("one file could not be fetched".into()),
        )
        .unwrap();

    manifest.page_losses.insert(
        MESSY.into(),
        LossLedger {
            per_class: BTreeMap::from([("toggle".to_owned(), 2)]),
            ..LossLedger::default()
        },
    );
    manifest.page_missing_files.insert(
        MESSY.into(),
        vec![MissingFile {
            block_id: "block-file".into(),
            reason: "fetch failed: source returned 404".into(),
        }],
    );
    manifest.page_externalised.insert(
        CLEAN.into(),
        vec![Externalised {
            from_block_id: "block-link".into(),
            target_id: OUTSIDE_ROW.into(),
            surface: ReferenceSurface::InlineLink,
        }],
    );

    for page in [CLEAN, PUBLISHED, ROW_ONE, ROW_TWO] {
        manifest
            .comments_coverage
            .insert(page.into(), CommentsCoverage::Covered);
    }
    manifest
        .comments_coverage
        .insert(MESSY.into(), CommentsCoverage::Unavailable);
    manifest.comment_claims.insert(
        CLEAN.into(),
        vec![CommentClaim {
            comment_id: "comment-1".into(),
            note_id: "note-clean".into(),
            block_id: None,
            discussion_id: "discussion-1".into(),
            parent_comment_id: None,
            author_id: "notion-user-1".into(),
            author_name: None,
            created_time: "2026-01-01T00:00:00.000Z".into(),
            body: "fixture comment".into(),
            resolved: false,
            reported_attachment_count: None,
            has_pending_attachments: None,
            attachments: Vec::new(),
        }],
    );

    manifest.schema_claim_history = vec![
        schema_claim(SOURCE_ONE, "p-name-1", "Name", "title"),
        schema_claim(SOURCE_ONE, "p-status-1", "Status", "select"),
        schema_claim(SOURCE_ONE, "p-rel", "Rel", "relation"),
        schema_claim(SOURCE_TWO, "p-name-2", "Name", "title"),
        schema_claim(SOURCE_TWO, "p-status-2", "Status", "number"),
    ];
    manifest.row_records.insert(
        ROW_ONE.into(),
        RowConversion {
            page_id: ROW_ONE.into(),
            note_id: "note-row-one".into(),
            database_id: DATABASE.into(),
            database_note_id: "note-database".into(),
            data_source_id: SOURCE_ONE.into(),
            claims: vec![
                property_claim(SOURCE_ONE, "p-name-1", "Name", "title"),
                property_claim(SOURCE_ONE, "p-status-1", "Status", "select"),
            ],
            references: vec![RelationReference {
                property_id: "p-rel".into(),
                property_name: "Rel".into(),
                reference_type: relation_type(SOURCE_ONE, "p-rel"),
                target_page_id: ROW_TWO.into(),
                target_note_id: "note-row-two".into(),
            }],
            externalised: vec![],
            not_imported: vec![],
        },
    );
    manifest.row_records.insert(
        ROW_TWO.into(),
        RowConversion {
            page_id: ROW_TWO.into(),
            note_id: "note-row-two".into(),
            database_id: DATABASE.into(),
            database_note_id: "note-database".into(),
            data_source_id: SOURCE_TWO.into(),
            claims: vec![property_claim(SOURCE_TWO, "p-name-2", "Name", "title")],
            references: vec![],
            externalised: vec![ExternalisedRelation {
                property_id: "p-rel-ext".into(),
                property_name: "RelExt".into(),
                reference_type: relation_type(SOURCE_TWO, "p-rel-ext"),
                target_page_id: OUTSIDE_ROW.into(),
                reason: ExternalisedReason::OutsideImportSet,
            }],
            not_imported: vec![],
        },
    );
    manifest.record_fidelity_report().unwrap();
    manifest
}

fn expected_degradations() -> BTreeMap<String, usize> {
    BTreeMap::from([("toggle".to_owned(), 2)])
}

fn evaluate(
    manifest: &Manifest,
    plan: Option<&ReimportPlan>,
) -> id_import_notion::harness::HarnessOutcome {
    let report = manifest.fidelity_report.as_ref().unwrap();
    evaluate_harness(&HarnessInputs {
        manifest,
        report,
        reimport_plan: plan,
        expected_degradation_classes: &expected_degradations(),
        published_page_id: Some(PUBLISHED),
    })
}

#[test]
fn harness_all_eight_checks_pass_over_completed_corpus() {
    let manifest = completed_manifest();
    let plan = plan_reimport(&manifest.inventory, &manifest.inventory).unwrap();
    let outcome = evaluate(&manifest, Some(&plan));
    for check in &outcome.checks {
        assert_eq!(
            check.status,
            CheckStatus::Pass,
            "check {} ({}) failed: {}",
            check.check,
            check.name,
            check.detail
        );
        assert!(
            !check.oracle.is_empty(),
            "check {} names no oracle",
            check.check
        );
    }
    assert!(outcome.all_pass());
}

#[test]
fn harness_without_reimport_plan_leaves_check_3_unevaluated() {
    let manifest = completed_manifest();
    let outcome = evaluate(&manifest, None);
    assert_eq!(outcome.check(3).unwrap().status, CheckStatus::NotEvaluated);
    assert!(!outcome.all_pass(), "an unevaluated check is not a pass");
}

#[test]
fn harness_check_1_fails_when_a_non_clean_reason_is_dropped() {
    let mut manifest = completed_manifest();
    manifest.fidelity_report.as_mut().unwrap().non_clean[0].reason = None;
    let plan = plan_reimport(&manifest.inventory, &manifest.inventory).unwrap();
    let outcome = evaluate(&manifest, Some(&plan));
    assert_eq!(outcome.check(1).unwrap().status, CheckStatus::Fail);
}

#[test]
fn harness_check_3_fails_when_repeat_import_would_create() {
    let manifest = completed_manifest();
    let mut changed = manifest.inventory.clone();
    changed.objects.insert(
        "dddddddd-0000-0000-0000-000000000000".into(),
        object("dddddddd-0000-0000-0000-000000000000", "page"),
    );
    let plan = plan_reimport(&manifest.inventory, &changed).unwrap();
    let outcome = evaluate(&manifest, Some(&plan));
    assert_eq!(outcome.check(3).unwrap().status, CheckStatus::Fail);
}

#[test]
fn harness_check_8_fails_when_a_row_claims_the_other_sources_schema() {
    let mut manifest = completed_manifest();
    manifest
        .row_records
        .get_mut(ROW_TWO)
        .unwrap()
        .claims
        .push(property_claim(SOURCE_ONE, "p-status-1", "Status", "select"));
    // The report does not cover row claims, so it stays as generated.
    let plan = plan_reimport(&manifest.inventory, &manifest.inventory).unwrap();
    let outcome = evaluate(&manifest, Some(&plan));
    assert_eq!(outcome.check(8).unwrap().status, CheckStatus::Fail);
}
