import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const explorerRoot = path.resolve(__dirname, "..");
const spriteStudioRoot = path.resolve(explorerRoot, "../id/apps/sprite-studio");

function walkJsFiles(dir, out = []) {
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    if (entry.name === "node_modules" || entry.name === ".git" || entry.name === "dist") continue;
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) {
      if (full === path.join(explorerRoot, "test")) continue;
      walkJsFiles(full, out);
    } else if (/\.(m?js)$/.test(entry.name) && !/\.test\.m?js$/.test(entry.name)) {
      out.push(full);
    }
  }
  return out;
}

// Verify that every non-comment occurrence of setPointerCapture( or releasePointerCapture(
// is enclosed inside a try { ... } block (checking preceding lines for an open try block).
function isInsideTryBlock(lines, lineIdx) {
  const line = lines[lineIdx];
  // Same-line try { ... setPointerCapture(...) ... } catch
  if (/\btry\s*\{[^}]*(set|release)PointerCapture/.test(line)) return true;
  // Multi-line try { ... } catch enclosing this line: scan backwards tracking brace depth.
  let depth = 0;
  for (let i = lineIdx - 1; i >= Math.max(0, lineIdx - 40); i--) {
    const s = lines[i];
    for (let j = s.length - 1; j >= 0; j--) {
      if (s[j] === "}") depth++;
      else if (s[j] === "{") {
        if (depth === 0) {
          const prefix = s.slice(0, j).trimEnd();
          if (/\btry$/.test(prefix)) return true;
          // Keep scanning enclosing outer blocks in case we were inside an `if (...) {` within a `try {`
          continue;
        }
        depth--;
      }
    }
  }
  return false;
}

test("oracle: zero unguarded setPointerCapture or releasePointerCapture calls remain across id-explorer and sprite-studio", () => {
  const files = [
    ...walkJsFiles(explorerRoot),
    ...walkJsFiles(spriteStudioRoot),
  ];
  const violations = [];
  let checkedCalls = 0;
  for (const file of files) {
    const text = fs.readFileSync(file, "utf8");
    const lines = text.split("\n");
    for (let i = 0; i < lines.length; i++) {
      const stripped = lines[i].replace(/\/\/.*$/, "");
      if (/\.(set|release)PointerCapture\??\.\(|\.(set|release)PointerCapture\(/.test(stripped)) {
        checkedCalls++;
        if (!isInsideTryBlock(lines, i)) {
          violations.push(`${path.relative(path.resolve(explorerRoot, "../.."), file)}:${i + 1}: ${lines[i].trim()}`);
        }
      }
    }
  }
  assert.ok(checkedCalls >= 25, `expected to inspect >= 25 capture call sites, found ${checkedCalls}`);
  assert.deepEqual(violations, [], `unguarded pointer capture calls found:\n${violations.join("\n")}`);
});

test("oracle: reach/app.mjs uses guarded water?.close() on pagehide and chartTarget for chart clicks", () => {
  const reachApp = fs.readFileSync(path.join(explorerRoot, "reach/app.mjs"), "utf8");
  assert.match(reachApp, /addEventListener\("pagehide",[^\n]*water\?\.close\(\)/, "pagehide must guard water?.close()");
  assert.doesNotMatch(reachApp, /water\.close\(\)/, "no unguarded water.close() may remain in reach/app.mjs");
  assert.match(reachApp, /import\s*\{[^}]*\bchartTarget\b[^}]*\}\s*from\s*"\.\/sea\.mjs"/, "reach/app.mjs must import chartTarget");
  assert.match(reachApp, /chart\.onclick\s*=\s*e\s*=>\s*steer\(chartTarget\(/, "chart.onclick must route through chartTarget");
});
