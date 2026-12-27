#![cfg(feature = "sandbox")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_worlds::sandbox::{Sandbox, SandboxLimits, WorldInstance};

fn assert_count(world: &mut WorldInstance, count: u64) {
    let text = format!("count={count}");
    assert_eq!(world.view().unwrap(), text.as_bytes());
    let records = world.records().unwrap().expect("counter records");
    let records: serde_json::Value = serde_json::from_slice(&records).unwrap();
    assert_eq!(records, serde_json::json!({ "count": count }));
}

#[test]
fn shipped_text_counter_keeps_view_and_records_in_sync_after_restore() {
    let wasm = include_bytes!("../../../examples/roc-text-counter/text-counter.wasm");
    let runner = Sandbox::compile(wasm, SandboxLimits::default()).unwrap();
    let mut original = runner.instantiate(7).unwrap();

    assert_count(&mut original, 0);
    original.update(1, b"inc").unwrap();
    assert_count(&mut original, 1);
    original.update(2, b"inc ").unwrap();
    assert_count(&mut original, 1);

    let snapshot = original.snapshot().unwrap().expect("counter snapshot");
    let mut restored = runner.instantiate(7).unwrap();
    assert_count(&mut restored, 0);
    restored.restore(&snapshot).unwrap();
    assert_count(&mut restored, 1);

    for instance in [&mut original, &mut restored] {
        instance.update(2, b"inc").unwrap();
        assert_count(instance, 2);
    }
}
