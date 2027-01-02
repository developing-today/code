//! Contract tests for `WANTS_PROTOCOL.md` Section 4
//! (`## 4. Production Catalog (PRODUCTION_CATALOG_ENTRIES: 97 entries)` and
//! `### 4.3 Client-Side and Feature-Gated Catalog Segments`):
//! - Uniqueness, `ProviderSide::Host`, non-`client.` namespace, and exact
//!   `DefaultCeiling::Excluded` set across all 97 production entries.
//! - `CLIENT_CATALOG_ENTRIES` (`client.file.read`, `client.notify`) namespace,
//!   response-byte limits, `ProviderSide::Client`, and `CATALOG` vs `CATALOG_ENTRIES`
//!   assembly invariants.
//! - Contiguous `PlatformModule` slice at `28..=40` bounded by `speech.synthesize`
//!   (index 27) and `layout.self` (index 41), with only `AudioOut` excluded by default.

use std::collections::BTreeSet;

use id_caps::world_caps::{
    CATALOG, CATALOG_ENTRIES, CLIENT_CATALOG_ENTRIES, CLIENT_PROVIDER_NAMESPACE, DefaultCeiling,
    MAX_CLIENT_FILE_READ_BYTES, MAX_CLIENT_NOTIFY_RESPONSE_BYTES, PRODUCTION_CATALOG_ENTRIES,
    ProviderKind, ProviderSide,
};

#[test]
fn section_4_production_catalog_has_unique_names_host_side_and_exact_excluded_ceiling_set() {
    assert_eq!(PRODUCTION_CATALOG_ENTRIES.len(), 110);

    let mut seen = BTreeSet::new();
    let mut excluded = BTreeSet::new();
    for entry in PRODUCTION_CATALOG_ENTRIES {
        assert!(
            seen.insert(entry.name),
            "duplicate production catalog entry: {}",
            entry.name
        );
        assert_eq!(
            entry.side,
            ProviderSide::Host,
            "production entry {} must be ProviderSide::Host",
            entry.name
        );
        assert!(
            !entry.name.starts_with(CLIENT_PROVIDER_NAMESPACE),
            "production entry {} must not use client namespace",
            entry.name
        );
        assert!(
            entry.version >= 1,
            "production entry {} must have version >= 1",
            entry.name
        );
        if entry.default_ceiling == DefaultCeiling::Excluded {
            excluded.insert(entry.name);
        }
    }

    let expected_excluded: BTreeSet<&str> = [
        "AudioOut",
        "audio.beep",
        "audio.tone",
        "clipboard.read",
        "clipboard.write",
        "display.framebuffer",
        "display.text-stream",
        "display.tile-text",
        "exec.python",
        "fs.sandbox.read",
        "fs.sandbox.write",
        "http.fetch",
        "http.request",
        "input.controller",
        "input.gamepad",
        "input.keyboard",
        "input.keyboard-text",
        "input.keypad",
        "input.pointer",
        "ipc.call",
        "ipc.subscribe",
        "layout.inspect.background",
        "layout.inspect.page",
        "layout.inspect.pages",
        "layout.integrate",
        "loc.position",
        "loc.watch",
        "net.close",
        "net.connect",
        "net.send",
        "netplay.rollback",
        "notify",
        "portal.send",
        "program.bundle",
        "program.cartridge",
        "program.gba",
        "program.rom",
        "program.story",
        "program.world",
        "speech.capture",
        "speech.transcribe",
        "step.frame",
        "step.instruction",
        "step.turn",
        "storage.disk",
        "storage.memory-card",
        "storage.snapshot",
        "storage.sram",
        "audio.pcm",
        "program.com",
        "program.mz-exe",
        "program.snes",
        "program.genesis",
        "program.psx",
        "program.z64",
        "graph.get",
        "graph.query",
        "hints.suggest",
        "activity.recent",
        "search.atlas",
        "boards",
        "chat",
        "feed",
        "issues",
        "media",
        "notes",
        "stream.post",
        "terminal.direct",
        "timer.delay",
        "timer.sound",
        "ws.close",
        "ws.connect",
        "ws.send",
    ]
    .into_iter()
    .collect();

    assert_eq!(excluded, expected_excluded);
    assert_eq!(excluded.len(), 73);
}

#[test]
fn section_4_3_client_catalog_entries_namespace_bounds_and_catalog_assembly() {
    assert_eq!(CLIENT_PROVIDER_NAMESPACE, "client.");
    assert_eq!(MAX_CLIENT_FILE_READ_BYTES, 32_768);
    assert_eq!(MAX_CLIENT_NOTIFY_RESPONSE_BYTES, 1024);

    assert_eq!(CLIENT_CATALOG_ENTRIES.len(), 2);
    let client_names: Vec<&str> = CLIENT_CATALOG_ENTRIES.iter().map(|e| e.name).collect();
    assert_eq!(client_names, vec!["client.file.read", "client.notify"]);

    for entry in CLIENT_CATALOG_ENTRIES {
        assert!(entry.name.starts_with(CLIENT_PROVIDER_NAMESPACE));
        assert_eq!(entry.side, ProviderSide::Client);
        assert_eq!(entry.kind, ProviderKind::Request);
        assert_eq!(entry.default_ceiling, DefaultCeiling::Excluded);
    }

    // Legacy CATALOG matches PRODUCTION_CATALOG_ENTRIES exactly (97 host entries).
    assert_eq!(CATALOG.len(), PRODUCTION_CATALOG_ENTRIES.len());
    for (legacy_name, manifest) in CATALOG.iter().zip(PRODUCTION_CATALOG_ENTRIES.iter()) {
        assert_eq!(*legacy_name, manifest.name);
    }

    // CATALOG_ENTRIES begins with PRODUCTION_CATALOG_ENTRIES followed by CLIENT_CATALOG_ENTRIES.
    let prod_len = PRODUCTION_CATALOG_ENTRIES.len();
    let client_len = CLIENT_CATALOG_ENTRIES.len();
    assert!(CATALOG_ENTRIES.len() >= prod_len + client_len);
    for (a, b) in CATALOG_ENTRIES[..prod_len]
        .iter()
        .zip(PRODUCTION_CATALOG_ENTRIES.iter())
    {
        assert_eq!(a.name, b.name);
        assert_eq!(a.side, b.side);
    }
    for (a, b) in CATALOG_ENTRIES[prod_len..prod_len + client_len]
        .iter()
        .zip(CLIENT_CATALOG_ENTRIES.iter())
    {
        assert_eq!(a.name, b.name);
        assert_eq!(a.side, b.side);
    }
}

#[test]
fn section_4_platform_module_entries_are_contiguous_and_bounded_by_neighbors() {
    assert_eq!(PRODUCTION_CATALOG_ENTRIES[27].name, "speech.synthesize");
    assert_eq!(PRODUCTION_CATALOG_ENTRIES[41].name, "layout.self");

    let mut pm_count = 0usize;
    for (idx, entry) in PRODUCTION_CATALOG_ENTRIES.iter().enumerate() {
        let in_slice = (28..=40).contains(&idx);
        if in_slice {
            assert_eq!(
                entry.kind,
                ProviderKind::PlatformModule,
                "index {idx} ({}) must be PlatformModule",
                entry.name
            );
            let expected_ceiling = if entry.name == "AudioOut" {
                DefaultCeiling::Excluded
            } else {
                DefaultCeiling::Included
            };
            assert_eq!(
                entry.default_ceiling, expected_ceiling,
                "unexpected default_ceiling for PlatformModule {}",
                entry.name
            );
            pm_count += 1;
        } else {
            assert_ne!(
                entry.kind,
                ProviderKind::PlatformModule,
                "non-slice index {idx} ({}) must not be PlatformModule",
                entry.name
            );
        }
    }
    assert_eq!(pm_count, 13);
}
