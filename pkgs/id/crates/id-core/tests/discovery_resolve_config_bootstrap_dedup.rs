#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::discovery::resolve_config;

#[test]
fn resolve_config_deduplicates_cli_bootstrap_preserving_order() {
    let cli = vec![
        "node-a".to_owned(),
        "node-b".to_owned(),
        "node-a".to_owned(),
        "node-c".to_owned(),
        "node-b".to_owned(),
    ];
    let cfg = resolve_config(&cli, None, None, true, true).unwrap();
    assert_eq!(cfg.bootstrap, vec!["node-a", "node-b", "node-c"]);
}
