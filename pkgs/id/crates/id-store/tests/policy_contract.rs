#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_store::policy::History;

#[test]
fn history_policy_default_and_serde_roundtrip() {
    assert_eq!(History::default(), History::Full);

    let variants = [
        History::Full,
        History::Recent(25),
        History::FromJoin,
        History::Causal,
    ];
    for variant in variants {
        let json = serde_json::to_string(&variant).unwrap();
        let decoded: History = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, variant);
    }
}
