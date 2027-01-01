import assert from "node:assert/strict";
import test from "node:test";
import { execFileSync } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, readdirSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("..", import.meta.url));
const script = readFileSync(join(root, "build-starter.sh"), "utf8");
const PAGES = ["player", "store", "super", "platforms", "system"];

// Run the script's own copy lines for these pages. Bundled and generated
// modules are recorded by name, since building them needs esbuild and Roc.
function stage(source = script) {
  const dir = mkdtempSync(join(tmpdir(), "staged-imports-"));
  const copies = source.split("\n").map(line => line.trim()).filter(line =>
    /^(?:mkdir -p .*"\$dest\/(?:platforms|system)|mkdir -p "\$dest\/(?:player|store|super|system)|cp -r (?:community|platforms\/fixtures)\/|cp (?:player|store|super|platforms|system|src)\/|cp platforms\/(?:adapters|notices)\/|cp "\$web\/web\/"\{renderer|cp "\$dest\/runtime\.mjs"|cp \.\.\/id\/examples\/roc-web-wasm\/web\/runtime\.mjs)/.test(line));
  execFileSync("bash", ["-euo", "pipefail", "-c",
    'dest="$1"; web=../id/examples/roc-web-wasm; mkdir -p "$dest"/{community,realms}\n' + copies.join("\n"),
    "stage", dir], { cwd: root });
  const generated = new Set([...source.matchAll(/--outfile="\$dest\/([^"]+)"/g)].map(match => match[1]));
  return { dir, generated };
}

// Static imports only: one missing file stops the whole page before its
// first line runs. Dynamic imports fail at their own call site.
function missing({ dir, generated }) {
  const out = [];
  for (const page of PAGES) {
    const walk = folder => readdirSync(folder, { withFileTypes: true }).flatMap(entry =>
      entry.isDirectory() ? walk(join(folder, entry.name)) : [join(folder, entry.name)]);
    for (const file of walk(join(dir, page)).filter(name => name.endsWith(".mjs"))) {
      const text = readFileSync(file, "utf8");
      for (const [, spec] of text.matchAll(/^\s*(?:import|export)\b(?!\s*\()[^;'"()]*?(?:\bfrom\s*)?["'](\.{1,2}\/[^"'?]+)(?:\?[^"']*)?["']/gm)) {
        const target = relative(dir, resolve(dirname(file), spec));
        if (!PAGES.includes(target.split("/")[0]) && !target.startsWith("community/")) continue;
        if (!generated.has(target) && !existsSync(join(dir, target))) out.push(relative(dir, file) + " -> " + target);
      }
    }
  }
  return [...new Set(out)].sort();
}

test("oracle: every static import of the player, store, Super and platforms is staged by build-starter.sh", () => {
  const staged = stage();
  try {
    assert.deepEqual(missing(staged), []);
    for (const entry of ["sandbox", "worker"])
      assert.ok(staged.generated.has("player/isolation/" + entry + ".mjs"), "missing isolation bundle " + entry);
  }
  finally { rmSync(staged.dir, { recursive: true, force: true }); }
});

test("the staging check notices a platform module the script forgets to copy", () => {
  const staged = stage(script.replace("diagnostics-panel,", ""));
  try { assert.deepEqual(missing(staged), ["player/player.mjs -> platforms/diagnostics-panel.mjs", "system/system.mjs -> platforms/diagnostics-panel.mjs"]); }
  finally { rmSync(staged.dir, { recursive: true, force: true }); }
});

test("oracle: removing the shared interpreter breaks both guest WASM adapters", () => {
  const staged = stage(script.replace("wasm-interpreter,", ""));
  try {
    assert.deepEqual(missing(staged), [
      "platforms/adapters/microw8.mjs -> platforms/wasm-interpreter.mjs",
      "platforms/adapters/wasm4.mjs -> platforms/wasm-interpreter.mjs",
    ]);
  } finally {
    rmSync(staged.dir, { recursive: true, force: true });
  }
});

test("oracle: test/midway-browser.sh stages all static imports of player/player.mjs plus community/audio.css and community/people.mjs", () => {
  const midwayScript = readFileSync(join(root, "test/midway-browser.sh"), "utf8");
  const dir = mkdtempSync(join(tmpdir(), "staged-midway-"));
  try {
    const copies = midwayScript.split("\n").map(line => line.trim()).filter(line =>
      /^(?:mkdir -p "\$dest\/|cp -r community\/|cp (?:community|tables|starter|player|platforms)\/|cp "\$web\/web\/")/.test(line));
    execFileSync("bash", ["-euo", "pipefail", "-c",
      'dest="$1"; web=../id/examples/roc-web-wasm; mkdir -p "$dest"\n' + copies.join("\n"),
      "stage-midway", dir], { cwd: root });

    const out = [];
    const walk = folder => readdirSync(folder, { withFileTypes: true }).flatMap(entry =>
      entry.isDirectory() ? walk(join(folder, entry.name)) : [join(folder, entry.name)]);
    for (const file of walk(join(dir, "player")).filter(name => name.endsWith(".mjs"))) {
      const text = readFileSync(file, "utf8");
      for (const [, spec] of text.matchAll(/^\s*(?:import|export)\b(?!\s*\()[^;'"()]*?(?:\bfrom\s*)?["'](\.{1,2}\/[^"'?]+)(?:\?[^"']*)?["']/gm)) {
        const target = relative(dir, resolve(dirname(file), spec));
        if (!target.startsWith("player/") && !target.startsWith("platforms/") && !target.startsWith("community/")) continue;
        if (!existsSync(join(dir, target))) out.push(relative(dir, file) + " -> " + target);
      }
    }
    assert.deepEqual([...new Set(out)].sort(), [], "midway-browser.sh must stage every static import reachable from player/");
    assert.equal(existsSync(join(dir, "community/audio.css")), true, "midway-browser.sh must stage community/audio.css for midway-release.mjs");
    assert.equal(existsSync(join(dir, "community/audio.mjs")), true, "midway-browser.sh must stage community/audio.mjs");
    assert.equal(existsSync(join(dir, "community/people.mjs")), true, "midway-browser.sh must stage community/people.mjs");
    assert.equal(existsSync(join(dir, "player/club/competition.mjs")), true, "midway-browser.sh must stage player/club/competition.mjs");
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("oracle: build-starter.sh and live/stage.sh stage all static imports of reach/ and live/races/ (including player/virtual-stick.mjs)", () => {
  const liveStage = readFileSync(join(root, "live/stage.sh"), "utf8");
  const irohStage = readFileSync(join(root, "stage-iroh.mjs"), "utf8");
  assert.ok(irohStage.includes("iroh-web.mjs") && irohStage.includes("iroh-relays.mjs"));
  const generated = new Set([
    ...[...script.matchAll(/--outfile="\$dest\/([^"]+)"/g)].map(m => m[1]),
    "player/club/iroh-web.mjs",
    "player/club/iroh-worker.mjs",
    "player/club/iroh-relays.mjs",
  ]);
  const dir = mkdtempSync(join(tmpdir(), "staged-reach-live-"));
  try {
    const copies = [
      ...script.split("\n").map(line => line.trim()).filter(line =>
        /^(?:mkdir -p "\$dest\/(?:player|reach)|cp -r community\/|cp (?:player|reach|src)\/)/.test(line)),
      ...liveStage.split("\n").map(line => line.trim()).filter(line =>
        /^(?:mkdir "\$dest\/live|cp live\/races\/)/.test(line)),
    ];
    execFileSync("bash", ["-euo", "pipefail", "-c",
      'dest="$1"; mkdir -p "$dest"/{community,player,reach}\n' + copies.join("\n"),
      "stage-reach-live", dir], { cwd: root });

    const out = [];
    for (const page of ["reach", "live/races"]) {
      for (const entry of readdirSync(join(dir, page)).filter(n => n.endsWith(".mjs"))) {
        const file = join(dir, page, entry);
        const text = readFileSync(file, "utf8");
        for (const [, spec] of text.matchAll(/^\s*(?:import|export)\b(?!\s*\()[^;'"()]*?(?:\bfrom\s*)?["'](\.{1,2}\/[^"'?]+)(?:\?[^"']*)?["']/gm)) {
          const target = relative(dir, resolve(dirname(file), spec));
          if (!target.startsWith("player/") && !target.startsWith("reach/") && !target.startsWith("live/races/")) continue;
          if (!generated.has(target) && !existsSync(join(dir, target))) out.push(relative(dir, file) + " -> " + target);
        }
      }
    }
    assert.deepEqual([...new Set(out)].sort(), [], "reach/ and live/races/ static imports must all be staged");
    assert.equal(existsSync(join(dir, "player/virtual-stick.mjs")), true);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

