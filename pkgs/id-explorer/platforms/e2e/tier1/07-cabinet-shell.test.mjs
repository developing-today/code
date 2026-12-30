// Tier 1 — Area 7: Cabinet Shell, Registry & Browser Integration (Happy Path).
// Covers Feature Inventory #1, #9, #10, #11, #27 (#31691, #31013, #31678, #31684, #31724, M7).

import assert from "node:assert/strict";
import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import path from "node:path";
import test from "node:test";
import { importRepoModule, oracleName, repoPath } from "../helpers/env.mjs";

function collectShellSources(rootDir, { excludeDirs = new Set(), excludeFiles = new Set() } = {}) {
  const out = [];
  if (!existsSync(rootDir)) return out;
  for (const name of readdirSync(rootDir).sort()) {
    const abs = path.join(rootDir, name);
    const st = statSync(abs);
    if (st.isDirectory()) {
      if (excludeDirs.has(name)) continue;
      out.push(...collectShellSources(abs, { excludeDirs, excludeFiles }));
    } else if (st.isFile()) {
      if (excludeFiles.has(name)) continue;
      if (name.endsWith(".test.mjs") || name.endsWith(".test.js")) continue;
      if (name.endsWith(".mjs") || name.endsWith(".js") || name.endsWith(".html")) {
        out.push(readFileSync(abs, "utf8"));
      }
    }
  }
  return out;
}

test(
  oracleName(
    "ORA-CAB-SHELL",
    "cabinet-registry.mjs exports frozen append-only CABINET_REGISTRY and CABINET_INDEX with chip8 pinned at index 51",
  ),
  async () => {
    const { CABINET_REGISTRY, CABINET_INDEX } = await importRepoModule(
      "pkgs/id-explorer/super/cabinet-registry.mjs",
    );
    assert.equal(Object.isFrozen(CABINET_REGISTRY), true);
    assert.equal(Object.isFrozen(CABINET_INDEX), true);
    assert.ok(CABINET_REGISTRY.length >= 380);
    assert.equal(CABINET_REGISTRY[51], "chip8", "chip8 index MUST remain pinned at 51 (append-only)");
    assert.equal(CABINET_INDEX.chip8, 51);
  },
);

test(
  oracleName(
    "ORA-CAB-SHELL",
    "arcade-games.mjs hasArcadeControls qualifies chip8 and screen/canvas/gui titles while excluding cli mode",
  ),
  async () => {
    const { hasArcadeControls } = await importRepoModule(
      "pkgs/id-explorer/super/arcade-games.mjs",
    );
    const packaged = JSON.parse(
      readFileSync(repoPath("pkgs/id-explorer/src/packaged.json"), "utf8"),
    );
    const chip8 = packaged.find((item) => item.id === "chip8");
    assert.ok(chip8, "chip8 must be present in packaged.json");
    assert.equal(hasArcadeControls(chip8), true);
    assert.equal(hasArcadeControls({ id: "custom-gui", mode: "gui" }), true);
    assert.equal(hasArcadeControls({ id: "custom-cli", mode: "cli", surface: "screen" }), false);
  },
);

test(
  oracleName(
    "ORA-CAB-SHELL",
    "super/cabinet.mjs cabinetURL frames /try/player/ apps with return=super and cabinet=1",
  ),
  async () => {
    const { cabinetURL } = await importRepoModule("pkgs/id-explorer/super/cabinet.mjs");
    const origin = "https://developing.today";
    const url = cabinetURL({ id: "chip8", launch: "/try/player/?app=chip8" }, origin);
    assert.ok(url instanceof URL);
    assert.equal(url.origin, origin);
    assert.equal(url.pathname, "/try/player/");
    assert.equal(url.searchParams.get("app"), "chip8");
    assert.equal(url.searchParams.get("return"), "super");
    assert.equal(url.searchParams.get("cabinet"), "1");
  },
);

test(
  oracleName(
    "ORA-CAB-SHELL",
    "super/cabinet.mjs cabinetURL frames /try/system/<systemId>/ system cabinets with return=super and cabinet=1",
  ),
  async () => {
    const { cabinetURL } = await importRepoModule("pkgs/id-explorer/super/cabinet.mjs");
    const origin = "https://developing.today";
    const url = cabinetURL({ id: "wasm4", launch: "/try/system/wasm4/" }, origin);
    assert.ok(url instanceof URL, "cabinetURL must accept /try/system/wasm4/");
    assert.equal(url.searchParams.get("return"), "super");
    assert.equal(
      url.searchParams.get("cabinet"),
      "1",
      "cabinetURL must set cabinet=1 for /try/system/<id>/ routes (M7 shell integration pending)",
    );
  },
);

test(
  oracleName(
    "ORA-CAB-SHELL",
    "src/packaged.json and src/app-metadata.json maintain exact ID parity and include chip8",
  ),
  () => {
    const packaged = JSON.parse(
      readFileSync(repoPath("pkgs/id-explorer/src/packaged.json"), "utf8"),
    );
    const metadata = JSON.parse(
      readFileSync(repoPath("pkgs/id-explorer/src/app-metadata.json"), "utf8"),
    );
    assert.ok(Array.isArray(packaged) && packaged.length > 0);
    const packagedIds = new Set(packaged.map((item) => item.id));
    const metaIds = new Set(Object.keys(metadata));

    assert.equal(packagedIds.has("chip8"), true);
    assert.equal(metaIds.has("chip8"), true);
    const missingInMeta = [...packagedIds].filter((id) => !metaIds.has(id));
    assert.deepEqual(
      missingInMeta,
      [],
      `IDs in packaged.json missing from app-metadata.json: ${missingInMeta.join(", ")}`,
    );
  },
);

test(
  oracleName(
    "ORA-CAB-SHELL",
    "browser shells (player/, super/, system/, platforms/) wire diagnostics-panel.mjs and third-party credits/notices UI",
  ),
  () => {
    const shellTexts = [
      ...collectShellSources(repoPath("pkgs/id-explorer/player")),
      ...collectShellSources(repoPath("pkgs/id-explorer/super")),
      ...collectShellSources(repoPath("pkgs/id-explorer/system")),
      ...collectShellSources(repoPath("pkgs/id-explorer/platforms"), {
        excludeDirs: new Set(["e2e", "adapters", "fixtures", "notices"]),
        excludeFiles: new Set(["diagnostics-panel.mjs", "system-registry.mjs"]),
      }),
    ];
    assert.ok(shellTexts.length > 0, "expected browser shell source files under pkgs/id-explorer/");

    const combined = shellTexts.join("\n");
    assert.match(
      combined,
      /diagnostics-panel(?:\.mjs)?|renderDiagnosticsDom/,
      "player/, super/, system/, or platform shell modules must import and mount platforms/diagnostics-panel.mjs (M7 integration pending)",
    );
    assert.match(
      combined,
      /THIRD_PARTY_NOTICES|third-party-notices|credits-notices|license-notices|data-notices-panel/i,
      "player/, super/, system/, or platform shell modules must expose third-party credits/notices UI (M7 integration pending)",
    );
  },
);
