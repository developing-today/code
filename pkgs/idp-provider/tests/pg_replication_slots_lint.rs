use idp_provider::pg_replication_slots_lint::{
    SlotObservation, SlotPolicy, SlotRule, WalStatus, audit_slots, parse_pg_size_bytes,
    parse_slots_dump,
};

const MIB: u64 = 1024 * 1024;
const GIB: u64 = 1024 * MIB;

fn slot(name: &str, active: bool, status: WalStatus, retained: u64) -> SlotObservation {
    SlotObservation {
        slot_name: name.to_string(),
        active,
        wal_status: status,
        retained_wal_bytes: retained,
    }
}

fn rules(findings: &[idp_provider::pg_replication_slots_lint::SlotFinding]) -> Vec<SlotRule> {
    findings.iter().map(|f| f.rule).collect()
}

#[test]
fn healthy_reserved_slot_is_quiet() {
    let policy = SlotPolicy {
        max_slot_wal_keep_size_bytes: Some(GIB),
        alert_threshold_bytes: GIB,
    };
    let slots = vec![slot("sub1", true, WalStatus::Reserved, 64 * MIB)];
    assert!(audit_slots(&slots, &policy).is_empty());
}

#[test]
fn each_bad_status_alerts() {
    let policy = SlotPolicy {
        max_slot_wal_keep_size_bytes: Some(64 * GIB),
        alert_threshold_bytes: GIB,
    };
    for (status, rule) in [
        (WalStatus::Extended, SlotRule::WalStatusExtended),
        (WalStatus::Unreserved, SlotRule::WalStatusUnreserved),
        (WalStatus::Lost, SlotRule::WalStatusLost),
    ] {
        let slots = vec![slot("s", true, status, MIB)];
        assert_eq!(
            rules(&audit_slots(&slots, &policy)),
            vec![rule],
            "{status:?}"
        );
    }
}

#[test]
fn retained_past_finite_keep_size_alerts() {
    let policy = SlotPolicy {
        max_slot_wal_keep_size_bytes: Some(GIB),
        alert_threshold_bytes: GIB,
    };
    let slots = vec![slot("s", true, WalStatus::Reserved, 2 * GIB)];
    assert_eq!(
        rules(&audit_slots(&slots, &policy)),
        vec![SlotRule::RetainedExceedsKeepSize]
    );
    // Exactly at the bound is still within it.
    let slots = vec![slot("s", true, WalStatus::Reserved, GIB)];
    assert!(audit_slots(&slots, &policy).is_empty());
}

#[test]
fn unlimited_keep_size_alerts_past_threshold_only() {
    let policy = SlotPolicy {
        max_slot_wal_keep_size_bytes: None,
        alert_threshold_bytes: GIB,
    };
    let big = vec![slot("s", true, WalStatus::Reserved, 3 * GIB)];
    assert_eq!(
        rules(&audit_slots(&big, &policy)),
        vec![SlotRule::UnlimitedKeepSize]
    );
    let small = vec![slot("s", true, WalStatus::Reserved, MIB)];
    assert!(audit_slots(&small, &policy).is_empty());
}

#[test]
fn inactive_slot_retaining_wal_alerts() {
    let policy = SlotPolicy {
        max_slot_wal_keep_size_bytes: Some(64 * GIB),
        alert_threshold_bytes: GIB,
    };
    let slots = vec![slot("dead", false, WalStatus::Reserved, MIB)];
    assert_eq!(
        rules(&audit_slots(&slots, &policy)),
        vec![SlotRule::InactiveSlotRetainingWal]
    );
    // An inactive slot retaining nothing pins nothing.
    let slots = vec![slot("dead", false, WalStatus::Reserved, 0)];
    assert!(audit_slots(&slots, &policy).is_empty());
}

#[test]
fn lost_inactive_slot_stacks_findings_in_order() {
    let policy = SlotPolicy {
        max_slot_wal_keep_size_bytes: Some(64 * GIB),
        alert_threshold_bytes: GIB,
    };
    let slots = vec![slot("gone", false, WalStatus::Lost, MIB)];
    assert_eq!(
        rules(&audit_slots(&slots, &policy)),
        vec![SlotRule::WalStatusLost, SlotRule::InactiveSlotRetainingWal]
    );
}

#[test]
fn pg_size_literals_parse() {
    assert_eq!(parse_pg_size_bytes("-1"), Ok(None));
    assert_eq!(parse_pg_size_bytes("1024"), Ok(Some(1024)));
    assert_eq!(parse_pg_size_bytes("512kB"), Ok(Some(512 * 1024)));
    assert_eq!(parse_pg_size_bytes("16MB"), Ok(Some(16 * MIB)));
    assert_eq!(parse_pg_size_bytes(" 1GB "), Ok(Some(GIB)));
    assert!(parse_pg_size_bytes("10XB").is_err());
    assert!(parse_pg_size_bytes("abc").is_err());
    assert!(parse_pg_size_bytes("18446744073709551615GB").is_err());
}

#[test]
fn dump_parsing_round_trips_and_rejects_garbage() {
    let dump = "# slots\nsub1 | t | reserved | 67108864\nold | f | lost | 0\n";
    let slots = parse_slots_dump(dump).expect("dump parses");
    assert_eq!(slots.len(), 2);
    assert_eq!(slots[0].wal_status, WalStatus::Reserved);
    assert_eq!(slots[0].retained_wal_bytes, 67108864);
    assert!(!slots[1].active);
    assert_eq!(slots[1].wal_status, WalStatus::Lost);
    assert!(parse_slots_dump("x | t | bogus | 1").is_err());
    assert!(parse_slots_dump("x | t | reserved").is_err());
    assert!(parse_slots_dump("x | maybe | reserved | 1").is_err());
}
