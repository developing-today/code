#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs
)]

use id_web::registry::{
    DetailRefusal, ListsAnswer, RegistryCounters, RegistryService, registry_routes,
};

fn fixed_clock() -> u64 {
    1_700_000_000
}

#[test]
fn registry_service_starts_with_zeroed_counters_and_builds_routes() {
    let svc = RegistryService::with_clock(Vec::new(), fixed_clock);
    assert_eq!(svc.counters(), RegistryCounters::default());

    svc.replace_lists(Vec::new());
    assert_eq!(svc.counters(), RegistryCounters::default());

    let _router = registry_routes();
}

#[test]
fn registry_answer_and_refusal_json_round_trip() {
    let lists = ListsAnswer {
        now: fixed_clock(),
        lists: Vec::new(),
        refused: Vec::new(),
    };
    let encoded = serde_json::to_string(&lists).expect("serialize ListsAnswer");
    let decoded: ListsAnswer = serde_json::from_str(&encoded).expect("deserialize ListsAnswer");
    assert_eq!(decoded, lists);

    let refusal = DetailRefusal {
        error: "ambiguous".to_owned(),
        matches: vec!["world-a".to_owned(), "world-b".to_owned()],
    };
    let ref_json = serde_json::to_string(&refusal).expect("serialize DetailRefusal");
    let ref_dec: DetailRefusal =
        serde_json::from_str(&ref_json).expect("deserialize DetailRefusal");
    assert_eq!(ref_dec, refusal);
}
