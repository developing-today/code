#![allow(clippy::unwrap_used, clippy::expect_used)]

use fleet_cert::naming::{GenerationPartition, parse_partitions, partition_label, slugify};

#[test]
fn naming_generation_partition_and_slugify() {
    let init = GenerationPartition::initial();
    let mid = init.machine_id();
    assert_eq!(GenerationPartition::parse_machine_id(&mid).unwrap(), init);
    assert!(!init.cn_tail().is_empty());

    let gp = GenerationPartition::new(2, "a").unwrap();
    assert_eq!(
        GenerationPartition::parse_machine_id(&gp.machine_id()).unwrap(),
        gp
    );
    assert!(GenerationPartition::parse_machine_id("bad-id").is_err());

    assert_eq!(partition_label(0), "a");
    assert_eq!(partition_label(1), "b");

    let parts = parse_partitions("a,b", 1).unwrap();
    assert_eq!(parts.len(), 2);

    assert_eq!(slugify("Fleet Core CA").unwrap(), "fleet-core-ca");
    assert!(slugify("   ").is_err());
}
