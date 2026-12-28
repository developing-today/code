#!/usr/bin/env node
// Operator script argument contract (#3352):
//   Usage: node pkgs/id-explorer/test/e2e-teamwork/run-e2e.mjs [--tier 1|2|3|4|5|all] [--json]
//   Declares its whole command line and parses strictly before spawning any subprocess.
//   Any unknown argument, duplicate flag/option, missing flag value, or invalid tier exits non-zero (2) with usage.
//   Spawns genuine `node --test --test-reporter=tap` subprocesses, parses real TAP output,
//   prints a per-tier summary table, and exits 0 ONLY when every executed test file passed
//   (exitCode === 0 && total > 0 && passed === total && failed === 0 && skipped === 0 && cancelled === 0).

import { spawnSync } from "node:child_process";
import path from "node:path";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));

const TIER_FILES = Object.freeze({
  1: [
    "tier1-m1-super-hotel.test.mjs",
    "tier1-m2-audits.test.mjs",
    "tier1-m3-cli-sprites.test.mjs",
    "tier1-m4-controls.test.mjs",
  ],
  2: [
    "tier2-m1-m2-boundaries.test.mjs",
    "tier2-m3-sprites-boundaries.test.mjs",
    "tier2-m4-controls-boundaries.test.mjs",
  ],
  3: [
    "tier3-combinations.test.mjs",
  ],
  4: [
    "tier4-scenarios.test.mjs",
  ],
  5: [
    "tier5-adversarial.test.mjs",
  ],
});

function usage() {
  console.error("Usage: node pkgs/id-explorer/test/e2e-teamwork/run-e2e.mjs [--tier 1|2|3|4|5|all] [--json]");
}

function parseArgs(argv) {
  let tier = "all";
  let json = false;
  let tierSeen = false;
  let jsonSeen = false;

  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    if (arg === "--json") {
      if (jsonSeen) {
        console.error("Duplicate flag: --json");
        usage();
        process.exit(2);
      }
      json = true;
      jsonSeen = true;
    } else if (arg === "--tier") {
      if (tierSeen) {
        console.error("Duplicate option: --tier");
        usage();
        process.exit(2);
      }
      if (i + 1 >= argv.length) {
        console.error("Missing value for --tier");
        usage();
        process.exit(2);
      }
      tier = argv[++i];
      tierSeen = true;
    } else if (arg.startsWith("--tier=")) {
      if (tierSeen) {
        console.error("Duplicate option: --tier");
        usage();
        process.exit(2);
      }
      tier = arg.slice("--tier=".length);
      if (tier === "") {
        console.error("Missing value for --tier");
        usage();
        process.exit(2);
      }
      tierSeen = true;
    } else {
      console.error(`Unknown argument: ${arg}`);
      usage();
      process.exit(2);
    }
  }

  if (!["1", "2", "3", "4", "5", "all"].includes(tier)) {
    console.error(`Invalid --tier value: ${tier} (expected 1, 2, 3, 4, 5, or all)`);
    usage();
    process.exit(2);
  }
  return { tier, json };
}

function parseTapSummary(stdout) {
  const planMatches = [...stdout.matchAll(/^1\.\.\d+\s*$/gm)];
  const summarySection = planMatches.length > 0
    ? stdout.slice(planMatches[planMatches.length - 1].index)
    : stdout;

  const getNum = label => {
    const matches = [...summarySection.matchAll(new RegExp(`^#\\s+${label}\\s+(\\d+)\\s*$`, "gm"))];
    return matches.length > 0 ? Number(matches[matches.length - 1][1]) : 0;
  };

  let directiveSkipped = 0;
  let inYaml = false;
  let yamlIndent = 0;
  for (const line of stdout.split("\n")) {
    if (!inYaml) {
      const yamlStart = line.match(/^(\s*)---\s*$/);
      if (yamlStart) {
        inYaml = true;
        yamlIndent = yamlStart[1].length;
        continue;
      }
      if (/^\s*(?:not\s+)?ok\s+\d+\b/.test(line) && /(?:^|[^\\])#\s*(?:SKIP|TODO)\b/i.test(line)) {
        directiveSkipped++;
      }
    } else {
      const yamlEnd = line.match(/^(\s*)\.\.\.\s*$/);
      if (yamlEnd && yamlEnd[1].length <= yamlIndent) {
        inYaml = false;
      }
    }
  }

  const total = getNum("tests");
  const passed = getNum("pass");
  const failed = getNum("fail");
  const cancelled = getNum("cancelled");
  const footerSkipped = getNum("skipped") + getNum("todo");
  const skipped = Math.max(footerSkipped, directiveSkipped);
  return { total, passed, failed, cancelled, skipped };
}

function extractTapFailures(stdout) {
  const lines = stdout.split("\n");
  const subtestStack = [];
  const rawFailures = [];

  for (let i = 0; i < lines.length; i++) {
    const sub = lines[i].match(/^(\s*)# Subtest: (.+)$/);
    if (sub) {
      const indent = sub[1].length;
      while (subtestStack.length > 0 && subtestStack[subtestStack.length - 1].indent >= indent) {
        subtestStack.pop();
      }
      subtestStack.push({ indent, name: sub[2].trim() });
      continue;
    }

    const m = lines[i].match(/^(\s*)not ok \d+ - (.+)$/);
    if (!m) continue;

    const indent = m[1].length;
    const rawName = m[2].trim();
    const parents = subtestStack.filter(s => s.indent < indent).map(s => s.name);
    const fullName = parents.length > 0 ? `${parents.join(" > ")} > ${rawName}` : rawName;

    let reason = "";
    let failureType = "";
    if (i + 1 < lines.length && /^\s*---\s*$/.test(lines[i + 1])) {
      const yamlIndent = lines[i + 1].match(/^(\s*)/)[1].length;
      for (let j = i + 2; j < lines.length; j++) {
        const endMatch = lines[j].match(/^(\s*)\.\.\.\s*$/);
        if (endMatch && endMatch[1].length <= yamlIndent) {
          i = j;
          break;
        }
        const ftMatch = lines[j].match(/^\s+failureType:\s*['"]?([^'"]+)['"]?\s*$/);
        if (ftMatch) failureType = ftMatch[1].trim();
        if (!reason) {
          const errLine = lines[j].match(/^\s+error:\s*(.*)$/);
          if (errLine) {
            const val = errLine[1].trim();
            if (val === "|-" || val === "|" || val === "") {
              for (let k = j + 1; k < Math.min(lines.length, j + 12); k++) {
                if (/^\s*\.\.\.\s*$/.test(lines[k])) break;
                const inner = lines[k].trim();
                if (inner) { reason = inner; break; }
              }
            } else {
              reason = val.replace(/^['"]|['"]$/g, "");
            }
          }
        }
      }
    }

    rawFailures.push({ indent, test: fullName, reason, failureType });
    while (subtestStack.length > 0 && subtestStack[subtestStack.length - 1].indent >= indent) {
      subtestStack.pop();
    }
  }

  const leafFailures = rawFailures.filter(f => f.failureType !== "subtestsFailed");
  const chosen = leafFailures.length > 0 ? leafFailures : rawFailures;
  return chosen.map(({ test, reason }) => ({ test, reason }));
}

function isFileGreen(f) {
  return (
    f.exitCode === 0 &&
    f.total > 0 &&
    f.passed === f.total &&
    f.failed === 0 &&
    f.skipped === 0 &&
    f.cancelled === 0
  );
}

function isTierGreen(r) {
  return r.files.length > 0 && r.files.every(isFileGreen);
}

function runFile(file) {
  const abs = path.join(here, file);
  const res = spawnSync(process.execPath, ["--test", "--test-reporter=tap", abs], {
    cwd: path.resolve(here, "../.."),
    encoding: "utf8",
    maxBuffer: 16 * 1024 * 1024,
  });
  const stdout = res.stdout || "";
  const counts = parseTapSummary(stdout);
  const failures = extractTapFailures(stdout);
  return {
    file,
    exitCode: res.status ?? 1,
    stderr: (res.stderr || "").trim(),
    ...counts,
    failures,
  };
}

function main() {
  const { tier, json } = parseArgs(process.argv.slice(2));
  const selectedTiers = tier === "all" ? [1, 2, 3, 4, 5] : [Number(tier)];

  const tierReports = [];
  let grandTotal = 0;
  let grandPassed = 0;
  let grandFailed = 0;
  let grandSkipped = 0;
  let grandCancelled = 0;

  for (const t of selectedTiers) {
    const files = TIER_FILES[t];
    const fileResults = files.map(runFile);
    const agg = fileResults.reduce(
      (acc, r) => {
        acc.total += r.total;
        acc.passed += r.passed;
        acc.failed += r.failed;
        acc.skipped += r.skipped;
        acc.cancelled += r.cancelled;
        if (r.exitCode !== 0) acc.exitCode = 1;
        return acc;
      },
      { tier: t, files: fileResults, total: 0, passed: 0, failed: 0, skipped: 0, cancelled: 0, exitCode: 0 },
    );
    tierReports.push(agg);
    grandTotal += agg.total;
    grandPassed += agg.passed;
    grandFailed += agg.failed;
    grandSkipped += agg.skipped;
    grandCancelled += agg.cancelled;
  }

  const allGreen = tierReports.length > 0 && tierReports.every(isTierGreen);

  if (json) {
    console.log(JSON.stringify({ ok: allGreen, tier, totals: { total: grandTotal, passed: grandPassed, failed: grandFailed, skipped: grandSkipped, cancelled: grandCancelled }, tiers: tierReports }, null, 2));
  } else {
    console.log("E2E Teamwork Suite Summary");
    console.log("-----------------------------------------------------------------------");
    console.log("Tier | Files | Passed | Failed | Skipped | Cancelled | Total | Status");
    console.log("-----------------------------------------------------------------------");
    for (const r of tierReports) {
      const status = isTierGreen(r) ? "PASS" : "FAIL";
      console.log(
        `  T${r.tier} | ${String(r.files.length).padStart(5)} | ${String(r.passed).padStart(6)} | ${String(r.failed).padStart(6)} | ${String(r.skipped).padStart(7)} | ${String(r.cancelled).padStart(9)} | ${String(r.total).padStart(5)} | ${status}`,
      );
    }
    console.log("-----------------------------------------------------------------------");
    const totalFiles = tierReports.reduce((s, r) => s + r.files.length, 0);
    console.log(
      ` ALL | ${String(totalFiles).padStart(5)} | ${String(grandPassed).padStart(6)} | ${String(grandFailed).padStart(6)} | ${String(grandSkipped).padStart(7)} | ${String(grandCancelled).padStart(9)} | ${String(grandTotal).padStart(5)} | ${allGreen ? "PASS" : "FAIL"}`,
    );
    console.log("");
    for (const r of tierReports) {
      for (const f of r.files) {
        const fStatus = isFileGreen(f) ? "PASS" : "FAIL";
        console.log(`  [T${r.tier}] ${f.file}: ${f.passed}/${f.total} passed (${f.failed} failed, ${f.skipped} skipped, ${f.cancelled} cancelled) -> ${fStatus}`);
        for (const fail of f.failures) {
          console.log(`       FAIL: ${fail.test}${fail.reason ? ` — ${fail.reason}` : ""}`);
        }
        if (f.stderr && f.exitCode !== 0 && f.total === 0) {
          console.log(`       STDERR: ${f.stderr.split("\n")[0]}`);
        }
      }
    }
  }

  process.exit(allGreen ? 0 : 1);
}

main();
