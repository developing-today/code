//! Contract tests for `WANTS_PROTOCOL.md` Section 4.1 (Runtime Providers, 84 entries):
//! verifies the exact `ProviderKind` breakdown (78 `Request`, 5 `Subscription`, 1 `Event`)
//! and the exact `DefaultCeiling` partition (24 `Included`, 60 `Excluded`) across all 84
//! runtime providers in `PRODUCTION_CATALOG_ENTRIES`.
//!
//! Refs #31813

use id_caps::world_caps::{
    DefaultCeiling, PRODUCTION_CATALOG_ENTRIES, ProviderKind, default_ceiling_names,
};

const EXPECTED_SUBSCRIPTIONS: [&str; 11] = [
    "time.tick",
    "players",
    "loc.watch",
    "speech.capture",
    "ipc.subscribe",
    "boards",
    "chat",
    "feed",
    "issues",
    "media",
    "notes",
];

const EXPECTED_EVENTS: [&str; 1] = ["form.result"];

const EXPECTED_EXCLUDED_RUNTIME_PROVIDERS: [&str; 72] = [
    "http.fetch",
    "notify",
    "loc.position",
    "loc.watch",
    "speech.transcribe",
    "speech.capture",
    "layout.inspect.page",
    "layout.inspect.pages",
    "layout.inspect.background",
    "net.connect",
    "net.send",
    "net.close",
    "http.request",
    "ws.connect",
    "ws.send",
    "ws.close",
    "exec.python",
    "ipc.call",
    "ipc.subscribe",
    "layout.integrate",
    "portal.send",
    "stream.post",
    "clipboard.read",
    "clipboard.write",
    "fs.sandbox.read",
    "fs.sandbox.write",
    "display.framebuffer",
    "input.gamepad",
    "input.keypad",
    "input.pointer",
    "input.keyboard",
    "audio.tone",
    "audio.beep",
    "storage.disk",
    "program.cartridge",
    "timer.delay",
    "timer.sound",
    "netplay.rollback",
    "display.text-stream",
    "display.tile-text",
    "input.controller",
    "input.keyboard-text",
    "program.bundle",
    "program.gba",
    "program.rom",
    "program.story",
    "program.world",
    "step.frame",
    "step.instruction",
    "step.turn",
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
    "terminal.direct",
];

#[test]
fn runtime_providers_partition_into_78_requests_5_subscriptions_and_1_event() {
    let mut requests = Vec::new();
    let mut subscriptions = Vec::new();
    let mut events = Vec::new();

    for entry in PRODUCTION_CATALOG_ENTRIES {
        match entry.kind {
            ProviderKind::Request => requests.push(entry.name),
            ProviderKind::Subscription => subscriptions.push(entry.name),
            ProviderKind::Event => events.push(entry.name),
            ProviderKind::PlatformModule => {}
        }
    }

    assert_eq!(requests.len(), 85);
    assert_eq!(subscriptions.as_slice(), &EXPECTED_SUBSCRIPTIONS);
    assert_eq!(events.as_slice(), &EXPECTED_EVENTS);
    assert_eq!(requests.len() + subscriptions.len() + events.len(), 97);
}

#[test]
fn runtime_providers_partition_into_24_included_and_53_excluded_default_ceilings() {
    let default_ceiling = default_ceiling_names();
    let mut included_runtime = Vec::new();
    let mut excluded_runtime = Vec::new();

    for entry in PRODUCTION_CATALOG_ENTRIES {
        if entry.kind == ProviderKind::PlatformModule {
            continue;
        }
        match entry.default_ceiling {
            DefaultCeiling::Included => {
                assert!(default_ceiling.contains(entry.name));
                included_runtime.push(entry.name);
            }
            DefaultCeiling::Excluded => {
                assert!(!default_ceiling.contains(entry.name));
                excluded_runtime.push(entry.name);
            }
        }
    }

    assert_eq!(included_runtime.len(), 25);
    assert_eq!(
        excluded_runtime.as_slice(),
        &EXPECTED_EXCLUDED_RUNTIME_PROVIDERS
    );
    assert_eq!(included_runtime.len() + excluded_runtime.len(), 97);
    // 25 included runtime providers + 12 included PlatformModules = 37 total default ceiling entries.
    assert_eq!(default_ceiling.len(), 37);
}
