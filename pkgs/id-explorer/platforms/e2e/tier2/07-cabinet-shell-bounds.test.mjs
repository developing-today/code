// Tier 2 — Area 7: Cabinet Shell & Registry Negative & Boundary Tests.
// Covers URL origin/scheme security, registry immutability, packaged parity, and command allowlist.

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { importRepoModule, oracleName, repoPath } from "../helpers/env.mjs";

test(
  oracleName(
    "ORA-CAB-SHELL",
    "cabinetURL rejects cross-origin, javascript:, data:, credentialed URLs, and non-/try/ paths",
  ),
  async () => {
    const { cabinetURL } = await importRepoModule("pkgs/id-explorer/super/cabinet.mjs");
    const origin = "https://developing.today";

    const forbiddenLaunches = [
      "https://evil.example/try/player/?app=chip8",
      "http://developing.today/try/player/?app=chip8",
      "javascript:alert(1)",
      "data:text/html,<script>alert(1)</script>",
      "https://user:pass@developing.today/try/player/?app=chip8",
      "https://user@developing.today/try/player/?app=chip8",
      "/admin/secret",
      "/etc/passwd",
      "//evil.example/try/player/",
      "",
    ];

    for (const launch of forbiddenLaunches) {
      const res = cabinetURL({ id: "chip8", launch }, origin);
      assert.equal(res, null, `cabinetURL MUST reject unsafe launch '${launch}'`);
    }

    // IRC must never receive cabinet=1 immersive framing.
    const ircUrl = cabinetURL({ id: "irc", launch: "/try/player/?app=irc" }, origin);
    assert.ok(ircUrl instanceof URL);
    assert.equal(ircUrl.searchParams.get("cabinet"), null);
  },
);

test(
  oracleName(
    "ORA-CAB-SHELL",
    "cabinet-registry.mjs is immutable (throws on mutation) and contains zero duplicate cabinet IDs",
  ),
  async () => {
    const { CABINET_REGISTRY, CABINET_INDEX } = await importRepoModule(
      "pkgs/id-explorer/super/cabinet-registry.mjs",
    );
    assert.throws(() => {
      CABINET_REGISTRY.push("injected-cabinet");
    }, TypeError);
    assert.throws(() => {
      CABINET_INDEX["injected-cabinet"] = 9999;
    }, TypeError);

    const unique = new Set(CABINET_REGISTRY);
    assert.equal(
      unique.size,
      CABINET_REGISTRY.length,
      "CABINET_REGISTRY must contain zero duplicate IDs",
    );
    assert.equal(Object.keys(CABINET_INDEX).length, CABINET_REGISTRY.length);
  },
);

test(
  oracleName(
    "ORA-CAB-SHELL",
    "every packaged.json app ID is indexed in CABINET_INDEX with a consistent non-negative integer slot",
  ),
  async () => {
    const { CABINET_REGISTRY, CABINET_INDEX } = await importRepoModule(
      "pkgs/id-explorer/super/cabinet-registry.mjs",
    );
    const packaged = JSON.parse(
      readFileSync(repoPath("pkgs/id-explorer/src/packaged.json"), "utf8"),
    );

    const missing = [];
    for (const item of packaged) {
      const idx = CABINET_INDEX[item.id];
      if (!Number.isInteger(idx) || idx < 0 || CABINET_REGISTRY[idx] !== item.id) {
        missing.push(item.id);
      }
    }
    assert.deepEqual(
      missing,
      [],
      `packaged.json IDs missing or misaligned in CABINET_REGISTRY: ${missing.join(", ")}`,
    );
  },
);

test(
  oracleName(
    "ORA-CHIP8-31013",
    "player/commands.mjs rejects non-allowlisted chip8 commands and non-hex keys cleanly",
  ),
  async () => {
    const { commands } = await importRepoModule("pkgs/id-explorer/player/commands.mjs");
    for (const badCmd of [
      "eval alert(1)",
      "shell rm -rf /",
      "keyup g",
      "keyup 10",
      "demo 9",
      "x",
      "z",
    ]) {
      const mapped = commands("chip8", badCmd, {});
      assert.deepEqual(
        mapped,
        [],
        `chip8 command allowlist must reject '${badCmd}' (got ${JSON.stringify(mapped)})`,
      );
    }
  },
);

test(
  oracleName(
    "ORA-CAB-SHELL",
    "arcade-games.mjs excludes cli-mode entries and unadapted bare terminal entries without catalog backing",
  ),
  async () => {
    const { hasArcadeControls } = await importRepoModule(
      "pkgs/id-explorer/super/arcade-games.mjs",
    );
    assert.equal(hasArcadeControls({ id: "unknown-bare-cli", mode: "cli" }), false);
    assert.equal(hasArcadeControls({ id: "unknown-bare-text", surface: "text" }), false);
    assert.equal(hasArcadeControls({ id: "unknown-empty" }), false);
    assert.equal(hasArcadeControls(null), false);
    assert.equal(hasArcadeControls(undefined), false);
  },
);
