import assert from "node:assert/strict";
import test from "node:test";
import { execFileSync } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, readdirSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("..", import.meta.url));
const script = readFileSync(join(root, "build-starter.sh"), "utf8");
const PAGES = ["player", "store", "super"];

// Run the script's own copy lines for these pages. Bundled and generated
// modules are recorded by name, since building them needs esbuild and Roc.
function stage(source = script) {
  const dir = mkdtempSync(join(tmpdir(), "staged-imports-"));
  const copies = source.split("\n").map(line => line.trim()).filter(line =>
    /^(?:mkdir -p "\$dest\/(?:player|store|super)|cp -r community\/|cp (?:player|store|super|src)\/|cp "\$web\/web\/"\{renderer|cp "\$dest\/runtime\.mjs"|cp \.\.\/id\/examples\/roc-web-wasm\/web\/runtime\.mjs)/.test(line));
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

test("oracle: every static import of the player, store and Super is staged by build-starter.sh", () => {
  const staged = stage();
  try { assert.deepEqual(missing(staged), []); }
  finally { rmSync(staged.dir, { recursive: true, force: true }); }
});

test("the staging check notices a module the script forgets to copy", () => {
  const staged = stage(script.replace("hold,default-controls,", "hold,"));
  try { assert.deepEqual(missing(staged), ["player/player.mjs -> player/default-controls.mjs"]); }
  finally { rmSync(staged.dir, { recursive: true, force: true }); }
});
