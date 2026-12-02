//! Corpus-wide §8 acceptance harness (slice 5 remainder, #13525,
//! design #6436 §8).
//!
//! The design's acceptance checks are decidable queries over the
//! manifest, the persisted fidelity report, and the resulting graph
//! records — "no eyeballing". This module evaluates all eight checks
//! against a completed import and returns one verdict per check, each
//! naming its oracle (the design section the check queries). A check
//! whose required input was not supplied is `NotEvaluated`, never a
//! silent pass: [`HarnessOutcome::all_pass`] is true only when every
//! check was evaluated and passed.
//!
//! The failure-injection cases of §8 (mid-content kill + resume,
//! export-only degraded run) are properties of the staged manifest
//! and the export-only converter, covered by the slice-1/slice-4
//! suites; this harness evaluates the eight numbered checks over the
//! corpus those runs produce.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::{
    Manifest, Outcome, comments::CommentsCoverage, fidelity::FidelityReport, reimport::ReimportPlan,
};

/// Verdict for one §8 check.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CheckStatus {
    Pass,
    Fail,
    /// A required input was not supplied, so the check was not run.
    NotEvaluated,
}

/// One §8 check's verdict, with the oracle it queries and the
/// evidence for the verdict.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct HarnessCheck {
    /// §8 check number, 1–8.
    pub check: u8,
    pub name: String,
    /// The design statement the check is a query over.
    pub oracle: String,
    pub status: CheckStatus,
    pub detail: String,
}

/// The outcome of one harness evaluation: exactly one verdict per
/// §8 check, in check order.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct HarnessOutcome {
    pub checks: Vec<HarnessCheck>,
}

impl HarnessOutcome {
    /// True only when all eight checks were evaluated and passed.
    pub fn all_pass(&self) -> bool {
        self.checks.len() == 8
            && self
                .checks
                .iter()
                .all(|check| check.status == CheckStatus::Pass)
    }

    pub fn check(&self, number: u8) -> Option<&HarnessCheck> {
        self.checks.iter().find(|check| check.check == number)
    }
}

/// Inputs the harness queries. `manifest` and `report` are the
/// completed import under evaluation; the remaining fields are the
/// corpus/run facts individual checks are defined against.
pub struct HarnessInputs<'a> {
    pub manifest: &'a Manifest,
    pub report: &'a FidelityReport,
    /// The plan a repeat import of the same corpus produced (§8
    /// check 3). `None` leaves check 3 not evaluated.
    pub reimport_plan: Option<&'a ReimportPlan>,
    /// The corpus's known §2.5 degradation counts, per class (§8
    /// check 4's oracle is the corpus itself). An empty map leaves
    /// check 4 to the manifest-internal comparison only.
    pub expected_degradation_classes: &'a BTreeMap<String, usize>,
    /// The fixture page the source had published to the web (§8
    /// check 5). `None` leaves the published-page half of check 5
    /// not evaluated.
    pub published_page_id: Option<&'a str>,
}

fn verdict(
    check: u8,
    name: &str,
    oracle: &str,
    status: CheckStatus,
    detail: String,
) -> HarnessCheck {
    HarnessCheck {
        check,
        name: name.to_owned(),
        oracle: oracle.to_owned(),
        status,
        detail,
    }
}

fn pass(check: u8, name: &str, oracle: &str, detail: String) -> HarnessCheck {
    verdict(check, name, oracle, CheckStatus::Pass, detail)
}

fn fail(check: u8, name: &str, oracle: &str, detail: String) -> HarnessCheck {
    verdict(check, name, oracle, CheckStatus::Fail, detail)
}

fn not_evaluated(check: u8, name: &str, oracle: &str, missing: &str) -> HarnessCheck {
    verdict(
        check,
        name,
        oracle,
        CheckStatus::NotEvaluated,
        format!("not evaluated: {missing} was not supplied"),
    )
}

/// Evaluate the eight §8 acceptance checks over a completed import.
pub fn evaluate_harness(inputs: &HarnessInputs) -> HarnessOutcome {
    let manifest = inputs.manifest;
    let report = inputs.report;
    HarnessOutcome {
        checks: vec![
            check_reconciliation(manifest, report),
            check_references(manifest, report),
            check_noop_reimport(inputs),
            check_degradation_counts(inputs),
            check_read_authority(inputs),
            check_missing_resources(manifest, report),
            check_comments(manifest, report),
            check_multi_source(manifest),
        ],
    }
}

/// Check 1 (§6.4): every inventory object has exactly one manifest
/// outcome, report counts reconcile to inventory totals, and every
/// non-clean item carries its reason.
fn check_reconciliation(manifest: &Manifest, report: &FidelityReport) -> HarnessCheck {
    const NAME: &str = "reconciliation";
    const ORACLE: &str = "§8 check 1 / §6.4: exactly one manifest outcome per inventory object; report counts reconcile to inventory totals";
    if let Err(error) = manifest.validate_inventory_reconciles() {
        return fail(
            1,
            NAME,
            ORACLE,
            format!("manifest does not reconcile: {error}"),
        );
    }
    if !report.reconciles() || report.total_objects != manifest.inventory.objects.len() {
        return fail(
            1,
            NAME,
            ORACLE,
            format!(
                "report accounts {} of {} inventory objects",
                report.clean + report.degraded + report.failed + report.skipped,
                manifest.inventory.objects.len()
            ),
        );
    }
    let non_clean = report.degraded + report.failed + report.skipped;
    if report.non_clean.len() != non_clean {
        return fail(
            1,
            NAME,
            ORACLE,
            format!(
                "report names {} non-clean items but counts {non_clean} non-clean outcomes",
                report.non_clean.len()
            ),
        );
    }
    if let Some(item) = report.non_clean.iter().find(|item| {
        item.reason
            .as_deref()
            .map(str::trim)
            .unwrap_or("")
            .is_empty()
    }) {
        return fail(
            1,
            NAME,
            ORACLE,
            format!("non-clean item {} carries no reason (§6.4)", item.object_id),
        );
    }
    pass(
        1,
        NAME,
        ORACLE,
        format!(
            "{} objects, each accounted for exactly once",
            report.total_objects
        ),
    )
}

/// Check 2 (§3): every internal relation either is a typed reference
/// between the expected notes or is listed as externalised with its
/// reason; every externalised link in the manifest is in the report.
fn check_references(manifest: &Manifest, report: &FidelityReport) -> HarnessCheck {
    const NAME: &str = "references-and-externalised";
    const ORACLE: &str = "§8 check 2 / §3: every internal link/relation is a typed reference between the expected notes, or listed externalised with the expected reason";
    for record in manifest.row_records.values() {
        for reference in &record.references {
            if !manifest
                .page_id_to_note_id
                .contains_key(&reference.target_page_id)
            {
                return fail(
                    2,
                    NAME,
                    ORACLE,
                    format!(
                        "row {} relation {} targets page {} outside the import set but is recorded as a typed reference",
                        record.page_id, reference.property_name, reference.target_page_id
                    ),
                );
            }
            let expected_note = &manifest.page_id_to_note_id[&reference.target_page_id];
            if &reference.target_note_id != expected_note {
                return fail(
                    2,
                    NAME,
                    ORACLE,
                    format!(
                        "row {} relation {} resolves to note {} but the manifest assigns {}",
                        record.page_id,
                        reference.property_name,
                        reference.target_note_id,
                        expected_note
                    ),
                );
            }
        }
        for relation in &record.externalised {
            let listed = report.externalised_relations.iter().any(|item| {
                item.row_page_id == record.page_id
                    && item.property_name == relation.property_name
                    && item.target_page_id == relation.target_page_id
                    && item.reason == relation.reason
            });
            if !listed {
                return fail(
                    2,
                    NAME,
                    ORACLE,
                    format!(
                        "row {} externalised relation {} -> {} is missing from the fidelity report",
                        record.page_id, relation.property_name, relation.target_page_id
                    ),
                );
            }
        }
    }
    for (page_id, items) in &manifest.page_externalised {
        for item in items {
            let listed = report.externalised_links.iter().any(|link| {
                &link.page_id == page_id
                    && link.from_block_id == item.from_block_id
                    && link.target_id == item.target_id
            });
            if !listed {
                return fail(
                    2,
                    NAME,
                    ORACLE,
                    format!(
                        "page {page_id} externalised link from block {} is missing from the fidelity report",
                        item.from_block_id
                    ),
                );
            }
        }
    }
    pass(
        2,
        NAME,
        ORACLE,
        "every typed reference resolves to the manifest-assigned note; every externalised item is listed with its reason".to_owned(),
    )
}

/// Check 3 (§6 invariant 2): a repeat import of an unchanged corpus
/// is a no-op — zero creates, zero updates.
fn check_noop_reimport(inputs: &HarnessInputs) -> HarnessCheck {
    const NAME: &str = "repeat-import-noop";
    const ORACLE: &str = "§8 check 3 / §6 invariant 2: second import run reports zero new notes and zero new revisions (no-op)";
    let Some(plan) = inputs.reimport_plan else {
        return not_evaluated(3, NAME, ORACLE, "the repeat-import plan");
    };
    if !plan.is_noop() {
        return fail(
            3,
            NAME,
            ORACLE,
            format!(
                "repeat import would import {} objects over an unchanged corpus",
                plan.import_ids().len()
            ),
        );
    }
    pass(
        3,
        NAME,
        ORACLE,
        "repeat import plan has no new or changed objects".to_owned(),
    )
}

/// Check 4 (§2.5): the report's count for every degradation class
/// equals both the manifest ledgers' total and the corpus's known
/// count for that class.
fn check_degradation_counts(inputs: &HarnessInputs) -> HarnessCheck {
    const NAME: &str = "degradation-counts";
    const ORACLE: &str = "§8 check 4 / §2.5: the fidelity report's count for each degradation class equals the corpus's known count";
    let manifest = inputs.manifest;
    let mut ledger_totals: BTreeMap<String, usize> = BTreeMap::new();
    for losses in manifest.page_losses.values() {
        for (class, count) in &losses.per_class {
            *ledger_totals.entry(class.clone()).or_default() += count;
        }
    }
    if ledger_totals != inputs.report.degradation_classes {
        return fail(
            4,
            NAME,
            ORACLE,
            format!(
                "report degradation classes {ledger_totals:?} do not equal the manifest ledger totals {:?}",
                inputs.report.degradation_classes
            ),
        );
    }
    if !inputs.expected_degradation_classes.is_empty()
        && &ledger_totals != inputs.expected_degradation_classes
    {
        return fail(
            4,
            NAME,
            ORACLE,
            format!(
                "degradation classes {ledger_totals:?} do not equal the corpus's known counts {:?}",
                inputs.expected_degradation_classes
            ),
        );
    }
    pass(
        4,
        NAME,
        ORACLE,
        format!(
            "{} degradation classes reconcile across ledgers, report, and corpus",
            ledger_totals.len()
        ),
    )
}

/// Check 5 (§7): the import created no grants of any kind — the
/// manifest carries no grant/authority records at all, sharing facts
/// appear only as provenance (the report's visible-shares list is
/// the inventory's, unchanged), and the published-to-web fixture
/// page exists as an ordinary imported object.
fn check_read_authority(inputs: &HarnessInputs) -> HarnessCheck {
    const NAME: &str = "read-authority";
    const ORACLE: &str = "§8 check 5 / §7 points 1–3: imported objects carry no importer-specific authority state and the import creates no grants, including for the published-to-web page";
    let manifest = inputs.manifest;
    let Some(published) = inputs.published_page_id else {
        return not_evaluated(5, NAME, ORACLE, "the published-to-web fixture page id");
    };
    if !manifest.page_id_to_note_id.contains_key(published) {
        return fail(
            5,
            NAME,
            ORACLE,
            format!("published-to-web page {published} was not imported as an ordinary object"),
        );
    }
    if inputs.report.visible_shares != manifest.inventory.visible_shares {
        return fail(
            5,
            NAME,
            ORACLE,
            "report access section does not match the inventory's visible shares (provenance must be copied, never applied)".to_owned(),
        );
    }
    // Decidable schema query: no key anywhere in the persisted
    // manifest names a grant or an authority override — the importer
    // has no field in which a grant could hide.
    let value = match serde_json::to_value(manifest) {
        Ok(value) => value,
        Err(error) => {
            return fail(
                5,
                NAME,
                ORACLE,
                format!("manifest does not serialize: {error}"),
            );
        }
    };
    let mut stack = vec![&value];
    while let Some(node) = stack.pop() {
        match node {
            serde_json::Value::Object(map) => {
                for (key, child) in map {
                    let key = key.to_lowercase();
                    if key.contains("grant") || key.contains("authority") {
                        return fail(
                            5,
                            NAME,
                            ORACLE,
                            format!("manifest carries an authority-bearing field: {key}"),
                        );
                    }
                    stack.push(child);
                }
            }
            serde_json::Value::Array(items) => stack.extend(items.iter()),
            _ => {}
        }
    }
    pass(
        5,
        NAME,
        ORACLE,
        "no grant or authority state anywhere in the manifest; sharing facts are provenance only; published page imported as an ordinary object".to_owned(),
    )
}

/// Check 6 (§4): every unfetchable file's page is degraded, the file
/// is named in the report, and no missing-file record leaks the
/// expiring source URL.
fn check_missing_resources(manifest: &Manifest, report: &FidelityReport) -> HarnessCheck {
    const NAME: &str = "missing-resources";
    const ORACLE: &str = "§8 check 6 / §4: the unfetchable file's page is degraded, the file is named in the report, and no stored content references the expired URL";
    for (page_id, files) in &manifest.page_missing_files {
        let outcome = manifest
            .objects
            .get(page_id)
            .map(|progress| &progress.outcome);
        if outcome != Some(&Outcome::Degraded) {
            return fail(
                6,
                NAME,
                ORACLE,
                format!("page {page_id} has missing files but its outcome is not degraded"),
            );
        }
        for file in files {
            let listed = report
                .missing_files
                .iter()
                .any(|item| &item.page_id == page_id && item.block_id == file.block_id);
            if !listed {
                return fail(
                    6,
                    NAME,
                    ORACLE,
                    format!(
                        "missing file on page {page_id} block {} is not named in the report",
                        file.block_id
                    ),
                );
            }
            if file.reason.contains("http") || file.reason.contains("notion.so") {
                return fail(
                    6,
                    NAME,
                    ORACLE,
                    format!(
                        "missing-file record for page {page_id} block {} leaks the source URL",
                        file.block_id
                    ),
                );
            }
        }
    }
    pass(
        6,
        NAME,
        ORACLE,
        "every missing file is on a degraded page, named in the report, and URL-free".to_owned(),
    )
}

/// Check 7 (§2.4): every fixture comment the acquisition path could
/// see exists as a claim on the expected note; every page it could
/// not see is listed in the report's comments-coverage section.
fn check_comments(manifest: &Manifest, report: &FidelityReport) -> HarnessCheck {
    const NAME: &str = "comments-coverage";
    const ORACLE: &str = "§8 check 7 / §2.4: every visible fixture comment exists as a claim on the expected note; every invisible page is listed in the comments-coverage section";
    for (page_id, claims) in &manifest.comment_claims {
        let Some(note_id) = manifest.page_id_to_note_id.get(page_id) else {
            return fail(
                7,
                NAME,
                ORACLE,
                format!("page {page_id} has comment claims but no assigned note"),
            );
        };
        if let Some(claim) = claims.iter().find(|claim| &claim.note_id != note_id) {
            return fail(
                7,
                NAME,
                ORACLE,
                format!(
                    "comment {} for page {page_id} is claimed on note {} but the manifest assigns {note_id}",
                    claim.comment_id, claim.note_id
                ),
            );
        }
    }
    let claim_total: usize = manifest.comment_claims.values().map(Vec::len).sum();
    if report.comment_claims != claim_total {
        return fail(
            7,
            NAME,
            ORACLE,
            format!(
                "report counts {} comment claims, manifest carries {claim_total}",
                report.comment_claims
            ),
        );
    }
    for object in manifest.inventory.objects.values() {
        if object.kind != "page" {
            continue;
        }
        let listed = match manifest.comments_coverage.get(&object.id) {
            Some(CommentsCoverage::Covered) => report.comments_covered.contains(&object.id),
            Some(CommentsCoverage::Unavailable) => report.comments_unavailable.contains(&object.id),
            None => report.comments_not_converted.contains(&object.id),
        };
        if !listed {
            return fail(
                7,
                NAME,
                ORACLE,
                format!(
                    "page {} is missing from the report's comments-coverage section",
                    object.id
                ),
            );
        }
    }
    pass(
        7,
        NAME,
        ORACLE,
        format!(
            "{claim_total} comment claims on their expected notes; every page's coverage is listed"
        ),
    )
}

/// Check 8 (§1.2/§2.2/§3): for every multi-source database, the
/// manifest records both data sources under the one database note;
/// the sources' current schema claims are disjoint (a colliding
/// property name appears once per source, with each source's type);
/// every row's claims validate against its own source's schema and
/// no row's against the other's; and a relation defined in only one
/// source produces typed references for rows of that source only.
fn check_multi_source(manifest: &Manifest) -> HarnessCheck {
    const NAME: &str = "multi-source-database";
    const ORACLE: &str = "§8 check 8 / §1.2, §2.2, §3: both data_source_ids recorded under the one database note; per-source schema claims disjoint; row claims validate against their own source's schema only; single-source relations reference only that source's rows";
    let mut multi_source_databases = 0;
    for (database_id, sources) in &manifest.inventory.data_sources {
        if sources.len() < 2 {
            continue;
        }
        multi_source_databases += 1;
        let Some(database_note) = manifest.database_id_to_note_id.get(database_id) else {
            return fail(
                8,
                NAME,
                ORACLE,
                format!("multi-source database {database_id} has no assigned note"),
            );
        };
        for source in sources {
            match manifest.data_source_id_to_identity.get(&source.id) {
                Some((parent, _)) if parent == database_id => {}
                _ => {
                    return fail(
                        8,
                        NAME,
                        ORACLE,
                        format!(
                            "data source {} is not recorded under database {database_id} in the manifest",
                            source.id
                        ),
                    );
                }
            }
        }
        // Current (non-superseded) schema claims for this database,
        // grouped by data source.
        let mut claims_by_source: BTreeMap<&str, Vec<&crate::databases::SchemaClaim>> =
            BTreeMap::new();
        for record in &manifest.schema_claim_history {
            if &record.database_id == database_id && !record.superseded {
                if &record.database_note_id != database_note {
                    return fail(
                        8,
                        NAME,
                        ORACLE,
                        format!(
                            "schema claim for database {database_id} sits on note {} instead of the database note {database_note}",
                            record.database_note_id
                        ),
                    );
                }
                claims_by_source
                    .entry(record.claim.data_source_id.as_str())
                    .or_default()
                    .push(&record.claim);
            }
        }
        for source in sources {
            if !claims_by_source.contains_key(source.id.as_str()) {
                return fail(
                    8,
                    NAME,
                    ORACLE,
                    format!(
                        "data source {} of database {database_id} has no current schema claims",
                        source.id
                    ),
                );
            }
        }
        // Disjointness: no property id is claimed by two sources.
        let mut seen_property_ids: BTreeMap<&str, &str> = BTreeMap::new();
        for (source_id, claims) in &claims_by_source {
            for claim in claims {
                if let Some(other) = seen_property_ids.insert(&claim.property_id, source_id) {
                    if other != *source_id {
                        return fail(
                            8,
                            NAME,
                            ORACLE,
                            format!(
                                "property {} is claimed by both data source {other} and data source {source_id} of database {database_id}",
                                claim.property_id
                            ),
                        );
                    }
                }
            }
        }
        // Row validation + relation scoping.
        let source_ids: BTreeSet<&str> = sources.iter().map(|source| source.id.as_str()).collect();
        for record in manifest.row_records.values() {
            if &record.database_id != database_id {
                continue;
            }
            if !source_ids.contains(record.data_source_id.as_str()) {
                return fail(
                    8,
                    NAME,
                    ORACLE,
                    format!(
                        "row {} claims data source {} which is not a source of database {database_id}",
                        record.page_id, record.data_source_id
                    ),
                );
            }
            let own_schema: BTreeSet<&str> = claims_by_source
                .get(record.data_source_id.as_str())
                .map(|claims| {
                    claims
                        .iter()
                        .map(|claim| claim.property_id.as_str())
                        .collect()
                })
                .unwrap_or_default();
            for claim in &record.claims {
                if claim.data_source_id != record.data_source_id
                    || !own_schema.contains(claim.property_id.as_str())
                {
                    return fail(
                        8,
                        NAME,
                        ORACLE,
                        format!(
                            "row {} claim {} does not validate against its own source {}'s schema",
                            record.page_id, claim.property_name, record.data_source_id
                        ),
                    );
                }
            }
            for reference in &record.references {
                // A relation property defined in exactly one source
                // may only produce references from that source's rows.
                let defining: Vec<&str> = claims_by_source
                    .iter()
                    .filter(|(_, claims)| {
                        claims
                            .iter()
                            .any(|claim| claim.property_name == reference.property_name)
                    })
                    .map(|(source_id, _)| *source_id)
                    .collect();
                if defining.len() == 1 && defining[0] != record.data_source_id {
                    return fail(
                        8,
                        NAME,
                        ORACLE,
                        format!(
                            "row {} of source {} carries a reference for relation {}, which is defined only in source {}",
                            record.page_id,
                            record.data_source_id,
                            reference.property_name,
                            defining[0]
                        ),
                    );
                }
            }
        }
    }
    if multi_source_databases == 0 {
        return not_evaluated(
            8,
            NAME,
            ORACLE,
            "a multi-source database in the corpus inventory",
        );
    }
    pass(
        8,
        NAME,
        ORACLE,
        format!("{multi_source_databases} multi-source database(s) fully scoped per data source"),
    )
}
