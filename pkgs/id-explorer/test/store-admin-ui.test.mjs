import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const storeUiSource = readFileSync(resolve(here, "../store/store.mjs"), "utf8");

function importMarkerBlock(source, beginMarker, endMarker, exportsList) {
  const start = source.indexOf(beginMarker);
  const end = source.indexOf(endMarker, start);
  assert.ok(start >= 0 && end > start, `missing ${beginMarker}..${endMarker} in store/store.mjs`);
  const code = source.slice(start, end) + `\nexport { ${exportsList.join(", ")} };`;
  return import("data:text/javascript;base64," + Buffer.from(code).toString("base64"));
}

const discovery = await importMarkerBlock(
  storeUiSource,
  "// BEGIN_DISCOVERY_HELPERS",
  "// END_DISCOVERY_HELPERS",
  ["isSafeExternalLaunch", "isSafeSameOriginLaunch", "isSuperHosted", "superDeepLink"],
);

const adminHelpers = await importMarkerBlock(
  storeUiSource,
  "// BEGIN_ADMIN_UI_HELPERS",
  "// END_ADMIN_UI_HELPERS",
  [
    "ARCADE_SLOT_COUNT",
    "isSafeAccentColor",
    "normalizeArcadeSlots",
    "moveArcadeSlot",
    "buildCabinetMovePayload",
    "buildCabinetShufflePayload",
    "buildCabinetRerollPayload",
    "formatCabinetPlacementSummary",
    "formatCabinetHistoryEntry",
  ],
);

test("oracle: isSuperHosted and superDeepLink support web-published u-*/g-* apps and cartridges in isolation while rejecting hidden/unsafe/non-app items", () => {
  // Built-in repo apps preserve exact /try/super/?goto=<id> format.
  assert.equal(
    discovery.isSuperHosted({ id: "sky-courier", namespace: "id", kind: "app", launch: "/try/haven/" }),
    true,
  );
  assert.equal(
    discovery.superDeepLink({ id: "sky-courier", namespace: "id", kind: "app", launch: "/try/haven/" }),
    "/try/super/?goto=sky-courier",
  );
  assert.equal(
    discovery.superDeepLink({ id: "warehouse-sim", namespace: "id", kind: "app", launch: "/try/warehouse-sim/" }),
    "/try/super/?goto=warehouse-sim",
  );

  // Web-published apps (u-* and g-*) with safe http(s) launch URLs get Warehouse deep links.
  assert.equal(
    discovery.isSuperHosted({ id: "ext-app", namespace: "u-abc", kind: "app", launch: "https://example.com/game" }),
    true,
  );
  assert.equal(
    discovery.superDeepLink({ id: "ext-app", namespace: "u-abc", kind: "app", launch: "https://example.com/game" }),
    "/try/super/?goto=ext-app",
  );
  assert.equal(
    discovery.superDeepLink({ id: "studio-game", namespace: "g-studio", kind: "app" }),
    "/try/super/?goto=studio-game",
  );

  // Web-published cartridges get Warehouse deep links even without an explicit launch URL.
  assert.equal(
    discovery.isSuperHosted({ id: "chip8-demo", namespace: "u-maker", kind: "cartridge", systemId: "chip8" }),
    true,
  );
  assert.equal(
    discovery.superDeepLink({ id: "chip8-demo", namespace: "u-maker", kind: "cartridge", systemId: "chip8" }),
    "/try/super/?goto=chip8-demo",
  );

  // Persisted cabinetPlacement appends station/slot (and worldPos) hints to the deep link.
  assert.equal(
    discovery.superDeepLink({
      id: "ext-placed",
      namespace: "u-abc",
      kind: "app",
      launch: "https://example.com",
      cabinetPlacement: { slot: { x: 3, y: -2, slotIndex: 7 } },
    }),
    "/try/super/?goto=ext-placed&sx=3&sy=-2&slot=7",
  );
  assert.equal(
    discovery.superDeepLink({
      id: "cart-placed",
      namespace: "g-indie",
      kind: "cartridge",
      cabinetPlacement: { slot: { x: 1, y: 4, slotIndex: 12 }, worldPos: { x: 420, y: 185 } },
    }),
    "/try/super/?goto=cart-placed&sx=1&sy=4&slot=12&wx=420&wy=185",
  );

  // Reject hidden items, super itself, platforms, tools, unsafe URLs, and empty non-hosted entries.
  assert.equal(
    discovery.isSuperHosted({ id: "hidden-app", namespace: "u-abc", kind: "app", hidden: true, launch: "https://example.com" }),
    false,
  );
  assert.equal(
    discovery.superDeepLink({ id: "hidden-app", namespace: "u-abc", kind: "app", hidden: true, launch: "https://example.com" }),
    "",
  );
  assert.equal(
    discovery.superDeepLink({ id: "super", namespace: "id", kind: "app", launch: "/try/super/" }),
    "",
  );
  assert.equal(
    discovery.superDeepLink({ id: "web-wasm", namespace: "id", kind: "platform", launch: "/try/" }),
    "",
  );
  assert.equal(
    discovery.superDeepLink({ id: "bill-split", namespace: "id", kind: "app", category: "tool", playStyle: "tool", launch: "/try/player/?app=bill-split" }),
    "",
  );
  assert.equal(
    discovery.superDeepLink({ id: "xss-app", namespace: "u-abc", kind: "app", launch: "javascript:alert(1)" }),
    "",
  );
  assert.equal(
    discovery.superDeepLink({ id: "cred-app", namespace: "u-abc", kind: "app", launch: "https://user:pass@example.com" }),
    "",
  );
  assert.equal(
    discovery.superDeepLink({ id: "empty-nonhosted", namespace: "u-abc" }),
    "",
  );
});

test("oracle: isolated discovery helpers strictly reject http://, empty/non-empty userinfo @, control/whitespace/backslash injection, and same-origin /try/ path traversal", () => {
  const maliciousLaunches = [
    "http://evil.com/app",
    "https://@evil.com/app",
    "https://user:pass@evil.com/app",
    "https://evil.com/app\nLocation:x",
    "https://evil.com/app\r\nX-Injected:1",
    "https://evil.com/app\tfoo",
    "https://evil.com\\@good.com/app",
    "//evil.com/app",
    "/try/player/../../admin",
    "/try/../admin",
    "/try/player/..\\..\\admin",
    "/try/player/app\nLocation:x",
    "/try/player/%2e%2e%2f%2e%2e%2fadmin",
    "/try/player/%2E%2E%2Fadmin",
    "/try/player/%2e%2e/admin",
    "/try/player/.%2e/admin",
    "/try/player/%2e./admin",
    "/try/player/%2E%2E/admin",
    "/try/player/%2e%2e/store/",
    "/try/player/%2e%2e/system/",
    "/try/player/%2e%2e/player/?app=sokoban",
    "/try/player/%252e%252e/admin",
    "/try/player/%0aLocation:x",
    "https:@evil.com/app",
    "https:evil.com/app",
    "javascript:alert(1)",
  ];

  for (const launch of maliciousLaunches) {
    assert.equal(
      discovery.isSafeExternalLaunch(launch),
      false,
      `isSafeExternalLaunch must reject ${JSON.stringify(launch)}`,
    );
    assert.equal(
      discovery.isSafeSameOriginLaunch(launch),
      false,
      `isSafeSameOriginLaunch must reject ${JSON.stringify(launch)}`,
    );
    const webEntry = { id: "mal-app", namespace: "u-abc", kind: "app", launch };
    assert.equal(
      discovery.isSuperHosted(webEntry),
      false,
      `isSuperHosted must reject ${JSON.stringify(launch)}`,
    );
    assert.equal(
      discovery.superDeepLink(webEntry),
      "",
      `superDeepLink must return empty string for ${JSON.stringify(launch)}`,
    );
  }

  // Legitimate web-published https:// launch is accepted for non-id namespace
  const validExternal = {
    id: "demo-game",
    namespace: "u-abc",
    kind: "app",
    launch: "https://demo.example.com/game/",
  };
  assert.equal(discovery.isSafeExternalLaunch(validExternal.launch), true);
  assert.equal(discovery.isSuperHosted(validExternal), true);
  assert.equal(discovery.superDeepLink(validExternal), "/try/super/?goto=demo-game");

  // Built-in repo namespace still rejects cross-origin external https:// launches
  assert.equal(
    discovery.isSuperHosted({ id: "repo-ext", namespace: "id", kind: "app", launch: "https://demo.example.com/game/" }),
    false,
  );
  assert.equal(
    discovery.superDeepLink({ id: "repo-ext", namespace: "id", kind: "app", launch: "https://demo.example.com/game/" }),
    "",
  );

  // Legitimate same-origin /try/player/?app=... launch remains accepted
  assert.equal(
    discovery.isSuperHosted({ id: "sokoban", namespace: "id", kind: "app", launch: "/try/player/?app=sokoban" }),
    true,
  );
  assert.equal(
    discovery.superDeepLink({ id: "sokoban", namespace: "id", kind: "app", launch: "/try/player/?app=sokoban" }),
    "/try/super/?goto=sokoban",
  );
});

test("oracle: website admin UI helpers normalize 24 Arcade slots, swap slots safely, and build valid wire-contract payloads", () => {
  assert.equal(adminHelpers.ARCADE_SLOT_COUNT, 24);

  // 24-slot normalization
  const normalized = adminHelpers.normalizeArcadeSlots([" rally ", "", null, "lanterns", 123]);
  assert.equal(normalized.length, 24);
  assert.equal(normalized[0], "rally");
  assert.equal(normalized[1], null);
  assert.equal(normalized[2], null);
  assert.equal(normalized[3], "lanterns");
  assert.equal(normalized[4], null);
  assert.equal(normalized[23], null);

  // Move / swap up & down with boundary clamping
  const swappedDown = adminHelpers.moveArcadeSlot(normalized, 0, 1);
  assert.equal(swappedDown[0], null);
  assert.equal(swappedDown[1], "rally");
  const clampedTop = adminHelpers.moveArcadeSlot(normalized, 0, -1);
  assert.deepEqual(clampedTop, normalized);
  const clampedBottom = adminHelpers.moveArcadeSlot(normalized, 23, 1);
  assert.deepEqual(clampedBottom, normalized);

  // cabinet_move payload (world, slot, both, and validation errors)
  assert.deepEqual(
    adminHelpers.buildCabinetMovePayload("rally", { mode: "world", worldX: "125.5", worldY: "-40" }),
    { op: "cabinet_move", id: "rally", reason: "admin-move", worldPos: { x: 125.5, y: -40 } },
  );
  assert.deepEqual(
    adminHelpers.buildCabinetMovePayload("rally", { mode: "slot", slotX: "2", slotY: "1", slotIndex: "5", reason: "reorg" }),
    { op: "cabinet_move", id: "rally", reason: "reorg", slot: { x: 2, y: 1, slotIndex: 5 } },
  );
  assert.deepEqual(
    adminHelpers.buildCabinetMovePayload("rally", { mode: "both", slotX: "0", slotY: "0", slotIndex: "3", worldX: "10", worldY: "20" }),
    {
      op: "cabinet_move",
      id: "rally",
      reason: "admin-move",
      slot: { x: 0, y: 0, slotIndex: 3 },
      worldPos: { x: 10, y: 20 },
    },
  );
  assert.throws(() => adminHelpers.buildCabinetMovePayload("", { mode: "world", worldX: 0, worldY: 0 }));
  assert.throws(() => adminHelpers.buildCabinetMovePayload("rally", { mode: "world", worldX: "abc", worldY: 0 }));
  assert.throws(() => adminHelpers.buildCabinetMovePayload("rally", { mode: "slot", slotX: 1.5, slotY: 0, slotIndex: 0 }));
  assert.throws(() => adminHelpers.buildCabinetMovePayload("rally", { mode: "slot", slotX: 1, slotY: 0, slotIndex: -1 }));

  // cabinet_shuffle payload
  assert.deepEqual(
    adminHelpers.buildCabinetShufflePayload({ mode: "nudge", cycles: 2, seed: "s-1" }),
    { op: "cabinet_shuffle", mode: "nudge", cycles: 2, seed: "s-1" },
  );
  assert.deepEqual(
    adminHelpers.buildCabinetShufflePayload({ mode: "reroll", cycles: 9, seed: "   " }),
    { op: "cabinet_shuffle", mode: "reroll", cycles: 3 },
  );
  assert.deepEqual(
    adminHelpers.buildCabinetShufflePayload({ mode: "invalid", cycles: 0 }),
    { op: "cabinet_shuffle", mode: "nudge", cycles: 1 },
  );

  // cabinet_reroll payload
  assert.deepEqual(
    adminHelpers.buildCabinetRerollPayload({ seed: "mig-1" }),
    { op: "cabinet_reroll", includeSeeds: true, seed: "mig-1" },
  );
  assert.deepEqual(
    adminHelpers.buildCabinetRerollPayload({}),
    { op: "cabinet_reroll", includeSeeds: true },
  );

  // Safe accent color validation & placement/history formatters
  assert.equal(adminHelpers.isSafeAccentColor("#38bdf8"), true);
  assert.equal(adminHelpers.isSafeAccentColor("red; background:url(javascript:alert(1))"), false);

  const summary = adminHelpers.formatCabinetPlacementSummary({
    slot: { x: 2, y: 1, slotIndex: 4 },
    worldPos: { x: 310, y: 145 },
    slotOffset: { dx: 12, dy: -6 },
    familyAccent: "#22c55e",
    kind: "cartridge",
    vmFamily: "chip8",
    origin: "web",
  });
  assert.equal(summary.placed, true);
  assert.equal(summary.slotText, "(2, 1) · #4");
  assert.equal(summary.worldText, "(310, 145)");
  assert.equal(summary.offsetText, "(12, -6)");
  assert.equal(summary.accent, "#22c55e");
  assert.equal(summary.familyText, "cartridge · chip8 · web");

  const hist = adminHelpers.formatCabinetHistoryEntry({
    seq: 3,
    timestamp: "2026-12-28T04:00:00Z",
    actor: "u-admin",
    reason: "admin-move",
    prevSlot: { x: 0, y: 0, slotIndex: 1 },
    nextSlot: { x: 2, y: 1, slotIndex: 4 },
    prevWorldPos: { x: 10, y: 20 },
    nextWorldPos: { x: 310, y: 145 },
    prevSlotOffset: { dx: 0, dy: 0 },
    nextSlotOffset: { dx: 12, dy: -6 },
    telemetry: { mode: "nudge", clusterId: "c-2", seed: "seed-42", epicenters: [{ x: 0, y: 0 }] },
  });
  assert.equal(hist.seqLabel, "#3");
  assert.equal(hist.reason, "admin-move");
  assert.equal(hist.actor, "u-admin");
  assert.equal(hist.slotTransition, "(0, 0) · #1 → (2, 1) · #4");
  assert.equal(hist.worldTransition, "(10, 20) → (310, 145)");
  assert.equal(hist.offsetTransition, "(0, 0) → (12, -6)");
  assert.equal(hist.telemetryText, "mode=nudge · cluster=c-2 · seed=seed-42 · epicenters=1");
});

test("oracle: store/store.mjs wires all Shared Wire Contract admin ops, 24-slot Arcade controls, explicit button types, and zero innerHTML in admin UI", () => {
  // Wire contract POST ops & GET queries
  for (const op of [
    'op: "cabinet_move"',
    'op: "cabinet_sync"',
    'op: "cabinet_shuffle"',
    'op: "cabinet_reroll"',
    'op: "arcade_layout"',
    'op:"feature"',
  ]) {
    assert.ok(storeUiSource.includes(op), `expected store/store.mjs to wire ${op}`);
  }
  assert.ok(storeUiSource.includes('cabinet_history: x.id'), "expected GET ?cabinet_history=<id> query");
  assert.ok(storeUiSource.includes('arcade_layout: "1"'), "expected GET ?arcade_layout=1 query");
  assert.ok(storeUiSource.includes('placements: "1"'), "expected GET ?placements=1 query");
  assert.ok(storeUiSource.includes('/try/warehouse-sim/'), "expected link to /try/warehouse-sim/ simulator");

  // Extract admin UI slice from BEGIN_ADMIN_UI_HELPERS through end of groups()
  const adminStart = storeUiSource.indexOf("// BEGIN_ADMIN_UI_HELPERS");
  const adminEnd = storeUiSource.indexOf("function publish(existing)", adminStart);
  assert.ok(adminStart >= 0 && adminEnd > adminStart, "could not locate admin UI block in store/store.mjs");
  const adminBlock = storeUiSource.slice(adminStart, adminEnd);

  // Zero innerHTML / outerHTML / insertAdjacentHTML injection vectors in admin UI
  assert.equal(/\b(?:innerHTML|outerHTML|insertAdjacentHTML)\b/.test(adminBlock), false, "admin UI must not use innerHTML/outerHTML/insertAdjacentHTML");

  // No raw document.createElement("button") bypassing button() helper (which sets type="button")
  assert.equal(/createElement\(\s*["']button["']\s*\)/.test(adminBlock), false, "admin UI should create buttons via button() helper so type='button' is always set");
});
