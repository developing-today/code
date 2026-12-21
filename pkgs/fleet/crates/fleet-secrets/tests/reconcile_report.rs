//! REC-08 run history, report and mirrored run-summary tests (issue
//! #18373, plan step 11, spec §21.2).
//!
//! Oracles, per the plan: an independent ledger fold written in this
//! file (per-run counts by event kind, its own unresolved set) and a
//! golden summary line; the fake destinations' note budget, stored
//! names and exact readback; event-generation exclusion for summary
//! items; and redaction canaries over everything a summary can
//! carry.
//!
//! Red state before this slice: `reconcile::report` was the inert
//! step-1 placeholder (only an `OWNING_STEP` constant), so
//! `summary_counts_match_ledger_and_never_recurse`,
//! `one_mirrored_summary_per_run_on_retry` and
//! `note_budget_spills_to_verified_sidecar` could not compile against
//! it. That was the recorded failing state.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use fleet_secrets::reconcile::contract::{
    EventKind, EventMeta, EventOutcome, EventRecord, LogicalId,
};
use fleet_secrets::reconcile::journal::SecrecyScan;
use fleet_secrets::reconcile::report::{
    FakeSummaryStore, LayoutError, MirrorFailure, MirrorOutcome, StoreFailure, SummaryStore,
    diff_runs, fold_runs, is_summary_item, item_history, layout, mirror_run_summary,
    mirror_summary, report, sidecar_name, summaries_due, summary_name,
};

const JOURNAL: &str = "journal-alpha";
const DATE: &str = "2026-12-02";
const CANARY: &str = "canary-secret-value-91c4";

struct Ledger {
    events: Vec<EventRecord>,
    seq: usize,
}

impl Ledger {
    fn new() -> Ledger {
        Ledger {
            events: Vec::new(),
            seq: 0,
        }
    }

    fn push(&mut self, run: &str, kind: EventKind, item: Option<&str>) {
        self.seq += 1;
        self.events.push(EventRecord {
            event_id: format!("ev-{:04}", self.seq),
            run_id: run.to_string(),
            kind,
            item: item.map(LogicalId::new),
            // An evidence reference whose ID is a secret canary:
            // summaries must never carry it.
            meta: EventMeta {
                outcome: if kind == EventKind::PlanApproved {
                    EventOutcome::Planned
                } else {
                    EventOutcome::Observed
                },
                evidence_refs: item.map(|_| vec![CANARY.to_string()]).unwrap_or_default(),
                ..EventMeta::default()
            },
        });
    }

    fn write(&mut self, run: &str, item: &str, verified: bool) {
        self.push(run, EventKind::ItemObserved, Some(item));
        self.push(run, EventKind::PlanApproved, Some(item));
        self.push(run, EventKind::HistoryIntent, Some(item));
        self.push(run, EventKind::HistoryCreated, Some(item));
        self.push(run, EventKind::HistoryVerified, Some(item));
        self.push(run, EventKind::WriteIntent, Some(item));
        self.push(run, EventKind::WriteAccepted, Some(item));
        if verified {
            self.push(run, EventKind::ReadbackVerified, Some(item));
            self.push(run, EventKind::ItemCheckpointed, Some(item));
            self.push(run, EventKind::OutboxDelivered, Some(item));
        }
    }
}

/// Two runs. Run 1 leaves item-001 accepted but unverified (an
/// unknown outcome) and cannot read item-002 or item-003. Run 2
/// resolves item-001 and commits item-002 and item-003.
fn two_runs() -> Ledger {
    let mut l = Ledger::new();
    l.push("run-1", EventKind::RunCreated, None);
    l.write("run-1", "item-001", false);
    l.push("run-1", EventKind::ItemObserved, Some("item-002"));
    l.push("run-1", EventKind::ItemObserved, Some("item-003"));
    l.push("run-2", EventKind::RunCreated, None);
    l.write("run-2", "item-001", true);
    l.write("run-2", "item-002", true);
    l.write("run-2", "item-003", true);
    l.push("run-2", EventKind::RunCompleted, None);
    l
}

/// The independent oracle: count kinds per run and track unresolved
/// write intents, skipping summary items by their name prefix.
fn oracle(events: &[EventRecord]) -> BTreeMap<String, (BTreeMap<String, u64>, BTreeSet<String>)> {
    let mut out: BTreeMap<String, (BTreeMap<String, u64>, BTreeSet<String>)> = BTreeMap::new();
    for e in events {
        let item = e.item.as_ref().map(|i| i.as_str().to_string());
        if item
            .as_deref()
            .is_some_and(|i| i.starts_with("fleet.sync.run."))
        {
            continue;
        }
        let entry = out.entry(e.run_id.clone()).or_default();
        *entry
            .0
            .entry(format!("{}:{}", e.kind.as_str(), e.meta.outcome.as_str()))
            .or_insert(0) += 1;
        match (e.kind, item) {
            (EventKind::WriteIntent, Some(i)) => {
                entry.1.insert(i);
            }
            (EventKind::ReadbackVerified, Some(i)) => {
                entry.1.remove(&i);
            }
            _ => {}
        }
    }
    out
}

fn count(kinds: &BTreeMap<String, u64>, kind: EventKind) -> u64 {
    // PlanApproved is the one kind distinguished by outcome.
    let outcome = if kind == EventKind::PlanApproved {
        EventOutcome::Planned
    } else {
        EventOutcome::Observed
    };
    kinds
        .get(&format!("{}:{}", kind.as_str(), outcome.as_str()))
        .copied()
        .unwrap_or(0)
}

#[test]
fn summary_counts_match_ledger_and_never_recurse() {
    let ledger = two_runs();
    let runs = fold_runs(&ledger.events);
    let expected = oracle(&ledger.events);
    assert_eq!(
        runs.keys().collect::<Vec<_>>(),
        expected.keys().collect::<Vec<_>>()
    );
    for (run_id, (kinds, unresolved)) in &expected {
        let r = &runs[run_id];
        let c = r.counts;
        assert_eq!(c.events, kinds.values().sum::<u64>(), "{run_id}");
        assert_eq!(c.observed, count(kinds, EventKind::ItemObserved));
        assert_eq!(c.plans_approved, count(kinds, EventKind::PlanApproved));
        assert_eq!(c.history_intents, count(kinds, EventKind::HistoryIntent));
        assert_eq!(c.history_created, count(kinds, EventKind::HistoryCreated));
        assert_eq!(c.history_verified, count(kinds, EventKind::HistoryVerified));
        assert_eq!(c.write_intents, count(kinds, EventKind::WriteIntent));
        assert_eq!(c.writes_accepted, count(kinds, EventKind::WriteAccepted));
        assert_eq!(
            c.readbacks_verified,
            count(kinds, EventKind::ReadbackVerified)
        );
        assert_eq!(
            c.items_checkpointed,
            count(kinds, EventKind::ItemCheckpointed)
        );
        assert_eq!(c.outbox_delivered, count(kinds, EventKind::OutboxDelivered));
        assert_eq!(&r.unresolved, unresolved, "{run_id}");
        assert_eq!(r.completed, count(kinds, EventKind::RunCompleted) == 1);
        assert_eq!(r.event_ids.len() as u64, c.events);
    }

    // Golden human lines.
    assert_eq!(
        runs["run-1"].human_line(),
        "run-1: 1 write intents, 1 accepted, 0 verified, 0 checkpointed, 1 unresolved, 1 history verified; run incomplete"
    );
    assert_eq!(
        runs["run-2"].human_line(),
        "run-2: 3 write intents, 3 accepted, 3 verified, 3 checkpointed, 0 unresolved, 3 history verified; run completed"
    );

    // diff --run run-1 --run run-2: run 2 resolved the unknown outcome.
    let d = diff_runs(&runs["run-1"], &runs["run-2"]);
    let item1: BTreeSet<String> = ["item-001".to_string()].into();
    assert_eq!(d.resolved_by_b, item1);
    assert!(d.checkpointed_only_in_a.is_empty());
    assert_eq!(d.checkpointed_only_in_b.len(), 3);
    assert!(d.newly_unresolved_in_b.is_empty());

    // history item-001 spans both runs, in ledger order.
    let h = item_history(&ledger.events, "item-001");
    assert_eq!(h.len(), 7 + 10);
    assert_eq!(h.first().unwrap().run_id, "run-1");
    assert_eq!(h.last().unwrap().kind, EventKind::OutboxDelivered);

    // report totals are the sum of the folds.
    let total = report(&runs);
    assert_eq!(total.write_intents, 4);
    assert_eq!(total.items_checkpointed, 3);
    assert_eq!(
        total.events,
        runs.values().map(|r| r.counts.events).sum::<u64>()
    );

    // Mirroring a summary journals activity about the summary item.
    // That activity, in a fresh run of its own or inside run 2, must
    // never change any count or make another summary due.
    let summarized: BTreeSet<String> = ["run-1".to_string(), "run-2".to_string()].into();
    assert!(summaries_due(&ledger.events, &summarized).is_empty());
    let mut with_mirror = two_runs();
    let s1 = summary_name(DATE, "run-1").unwrap();
    let s2 = summary_name(DATE, "run-2").unwrap();
    assert!(is_summary_item(&s1));
    let side = sidecar_name(&s2, 1, 2);
    assert!(is_summary_item(&side));
    for name in [&s1, &s2, &side] {
        with_mirror.write("run-sync-summaries", name, true);
        with_mirror.push("run-2", EventKind::ItemObserved, Some(name));
    }
    let after = fold_runs(&with_mirror.events);
    assert_eq!(after, runs, "summary activity changed a fold");
    assert!(summaries_due(&with_mirror.events, &summarized).is_empty());
    assert_eq!(
        runs["run-2"].render(JOURNAL, &ledger.events),
        after["run-2"].render(JOURNAL, &with_mirror.events)
    );

    // Bad names are refused, not coerced.
    assert_eq!(summary_name("2026-12-2", "run-1"), None);
    assert_eq!(summary_name(DATE, "run 1"), None);
    assert_eq!(summary_name(DATE, ""), None);
    assert_eq!(s1, "fleet.sync.run.2026-12-02.run-1");
}

#[test]
fn one_mirrored_summary_per_run_on_retry() {
    let ledger = two_runs();
    let op = FakeSummaryStore::new(64 * 1024);
    let bws = FakeSummaryStore::new(64 * 1024);
    let stores: [(&str, &dyn SummaryStore); 2] = [("op", &op), ("bws", &bws)];

    // The op write lands but its reply is lost: the mirror is
    // partial, with no false dual receipt.
    op.lose_next_replies(1);
    let (doc, first) = mirror_run_summary(&ledger.events, JOURNAL, DATE, "run-2", &stores).unwrap();
    assert!(!first.is_verified());
    assert_eq!(
        first.stores["op"],
        MirrorOutcome::Failed(MirrorFailure::Write(StoreFailure::Timeout))
    );
    assert_eq!(first.stores["bws"], MirrorOutcome::Verified);
    let only_bws: BTreeSet<String> = ["bws".to_string()].into();
    assert_eq!(first.verified_stores(), only_bws);

    // Retry: both verify, and each store holds exactly one logical
    // summary for the run.
    let (doc2, second) =
        mirror_run_summary(&ledger.events, JOURNAL, DATE, "run-2", &stores).unwrap();
    assert_eq!(doc, doc2, "a summary is deterministic");
    assert!(second.is_verified());
    let name = summary_name(DATE, "run-2").unwrap();
    let one: BTreeSet<String> = [name.clone()].into();
    assert_eq!(op.names(), one);
    assert_eq!(bws.names(), one);
    assert_eq!(op.get(&name).as_deref(), Some(doc.note.as_str()));
    assert_eq!(bws.get(&name), op.get(&name));
    assert_eq!(op.upsert_count(), 2);
    assert_eq!(bws.upsert_count(), 2);

    // A second run adds a second summary, still one per run.
    mirror_run_summary(&ledger.events, JOURNAL, DATE, "run-1", &stores).unwrap();
    assert_eq!(op.names().len(), 2);
    assert_eq!(bws.names(), op.names());

    // One store down: partial, and only the healthy store counts.
    op.set_down(true);
    let (_, down) = mirror_run_summary(&ledger.events, JOURNAL, DATE, "run-2", &stores).unwrap();
    assert!(!down.is_verified());
    assert_eq!(
        down.stores["op"],
        MirrorOutcome::Failed(MirrorFailure::Write(StoreFailure::Unavailable))
    );
    assert_eq!(down.verified_stores(), only_bws);

    // No stores at all is never verified.
    assert!(!mirror_summary(&doc, &[]).is_verified());

    // An unknown run has no summary to mirror.
    assert_eq!(
        mirror_run_summary(&ledger.events, JOURNAL, DATE, "run-9", &stores).unwrap_err(),
        LayoutError::InvalidName
    );
}

#[test]
fn note_budget_spills_to_verified_sidecar() {
    let ledger = two_runs();
    let runs = fold_runs(&ledger.events);
    let text = runs["run-2"].render(JOURNAL, &ledger.events);
    let name = summary_name(DATE, "run-2").unwrap();
    let budget = 800;
    assert!(text.len() > budget, "fixture must spill");

    let doc = layout(&name, &text, budget).unwrap();
    assert!(doc.note.len() <= budget);
    assert!(doc.sidecars.len() >= 2);
    assert_eq!(doc.full_text(), text, "spilling never truncates");
    let n = doc.sidecars.len();
    for (k, s) in doc.sidecars.iter().enumerate() {
        assert!(!s.body.is_empty() && s.body.len() <= budget);
        assert_eq!(s.name, sidecar_name(&name, k + 1, n));
        assert!(!s.name.ends_with(".1") && !s.name.ends_with(".2"));
        let line = format!("sidecar: {} {} {}", s.name, s.body.len(), s.sha256);
        assert!(
            doc.note.lines().any(|l| l == line),
            "note indexes {}",
            s.name
        );
    }
    assert!(doc.note.starts_with("summary: run-2: "));

    // Mirroring into budgeted stores writes and verifies every part.
    let op = FakeSummaryStore::new(budget);
    let bws = FakeSummaryStore::new(budget * 4);
    let stores: [(&str, &dyn SummaryStore); 2] = [("op", &op), ("bws", &bws)];
    let (mirrored, r) =
        mirror_run_summary(&ledger.events, JOURNAL, DATE, "run-2", &stores).unwrap();
    assert_eq!(mirrored, doc, "laid out for the smallest budget");
    assert!(r.is_verified());
    assert_eq!(op.names().len(), n + 1);
    assert_eq!(bws.names(), op.names());
    for s in &doc.sidecars {
        assert_eq!(op.get(&s.name).as_deref(), Some(s.body.as_str()));
    }

    // A sidecar that reads back altered fails verification.
    let tampered = FakeSummaryStore::new(budget);
    tampered.tamper_reads_of(&doc.sidecars[0].name);
    let t = mirror_summary(&doc, &[("op", &tampered)]);
    assert_eq!(
        t.stores["op"],
        MirrorOutcome::Failed(MirrorFailure::Mismatch)
    );
    assert!(!t.is_verified());

    // A store whose budget the document exceeds is refused before
    // any write, never truncated.
    let small = FakeSummaryStore::new(budget / 2);
    let s = mirror_summary(&doc, &[("op", &small)]);
    assert_eq!(
        s.stores["op"],
        MirrorOutcome::Failed(MirrorFailure::Write(StoreFailure::TooLarge))
    );
    assert!(small.names().is_empty());

    // A budget too small for even the index fails closed.
    assert_eq!(layout(&name, &text, 64), Err(LayoutError::BudgetTooSmall));
    assert_eq!(layout(&name, &text, 0), Err(LayoutError::BudgetTooSmall));
    assert_eq!(
        layout("item-001", &text, budget),
        Err(LayoutError::InvalidName)
    );

    // A summary that fits stays a single note.
    let fits = layout(&name, &text, text.len()).unwrap();
    assert!(fits.sidecars.is_empty());
    assert_eq!(fits.note, text);
}

#[test]
fn summaries_and_reports_carry_no_secret_canary() {
    let ledger = two_runs();
    let scan = SecrecyScan::with_canaries([CANARY]);
    // The fixture really carries the canary in its artifact refs.
    assert!(ledger.events.iter().any(|e| {
        e.meta
            .evidence_refs
            .iter()
            .any(|r| scan.contains_secret(r.as_bytes()))
    }));

    let runs = fold_runs(&ledger.events);
    for r in runs.values() {
        let text = r.render(JOURNAL, &ledger.events);
        assert!(!scan.contains_secret(text.as_bytes()), "{}", r.run_id);
        assert!(!scan.contains_secret(r.human_line().as_bytes()));
        assert!(!scan.contains_secret(format!("{r:?}").as_bytes()));
        let doc = layout(&summary_name(DATE, &r.run_id).unwrap(), &text, 800).unwrap();
        assert!(!scan.contains_secret(doc.note.as_bytes()));
        for s in &doc.sidecars {
            assert!(!scan.contains_secret(s.body.as_bytes()));
        }
    }
    let h = item_history(&ledger.events, "item-001");
    assert!(!scan.contains_secret(format!("{h:?}").as_bytes()));

    // Store failures are a classification only.
    let op = FakeSummaryStore::new(1024);
    op.set_down(true);
    let r = mirror_summary(
        &layout(&summary_name(DATE, "run-1").unwrap(), "x", 1024).unwrap(),
        &[("op", &op)],
    );
    assert!(!scan.contains_secret(format!("{r:?}").as_bytes()));
}
