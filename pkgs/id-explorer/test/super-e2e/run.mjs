#!/usr/bin/env node
/**
 * Super E2E Runner — strict #3352 operator script argument contract.
 *
 * Whole command line is declared and parsed strictly before any test execution,
 * filesystem write, server boot, or network request:
 *   node pkgs/id-explorer/test/super-e2e/run.mjs [options]
 * Unknown options, unexpected positionals, duplicate flags, empty option values,
 * whitespace CSV entries, and invalid URLs exit 2. Skipped/todo/cancelled or
 * unregistered raw node:test executions fail closed with exit 1.
 */
import { existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { basename, join, resolve } from "node:path";
import { run as runNodeTests } from "node:test";
import { spec as specReporter } from "node:test/reporters";
import { fileURLToPath, pathToFileURL } from "node:url";
import { requireLiveOrMiniflareTarget } from "./harness/clients.mjs";
import {
  DEFAULT_EXPLORER_URL,
  DEFAULT_LIVE_URL,
  SUPER_E2E_ROOT,
  VALID_BROWSERS,
  VALID_MILESTONES,
  VALID_TARGETS,
  VALID_TIERS,
  resolveConfig,
} from "./harness/env.mjs";
import {
  COLLECTOR_SYMBOL,
  COVERAGE_FLOORS,
  EDGE_CASE_INVENTORY,
  FEATURE_INVENTORY,
  MBT_IDS,
  PBT_IDS,
  QUALITY_BAR_IDS,
  auditTestSourceForBans,
  matchesActiveFilter,
} from "./harness/oracles.mjs";

const USAGE = `Usage: node pkgs/id-explorer/test/super-e2e/run.mjs [options]

Options:
  --selftest               Run isolated harness self-tests (zero external servers)
  --list                   List discovered Super E2E test cases and metadata
  --verify-coverage        Compute and verify coverage report against spec matrix
  --require-complete       Fail (exit 1) unless all 93 features, 18 ECs & tier floors pass
  --tier <csv>             Filter tiers: 1,2,3,4,live-smoke,all
  --milestone <csv>        Filter milestones: m1,m2,m3,m4,m5,all
  --filter <substr>        Case-insensitive substring filter on id/feature/title/oracle
  --target <mode>          Target mode: local|miniflare|live
  --base-url <url>         Explicit local/dev target base URL
  --live-url <url>         Live Launchpad URL (default: ${DEFAULT_LIVE_URL})
  --explorer-url <url>     Live Explorer URL (default: ${DEFAULT_EXPLORER_URL})
  --seed <int>             Deterministic PRNG seed
  --browsers <csv>         Playwright browsers: ${VALID_BROWSERS.join(",")}
  --json [path]            Output structured JSON report (stdout or file path)
  -h, --help               Show this help text
`;

export function parseCliArgs(argv) {
  const opts = {
    selftest: false,
    list: false,
    verifyCoverage: false,
    requireComplete: false,
    json: false,
    jsonPath: null,
    tier: undefined,
    milestone: undefined,
    filter: undefined,
    target: undefined,
    baseUrl: undefined,
    liveUrl: undefined,
    explorerUrl: undefined,
    seed: undefined,
    browsers: undefined,
    help: false,
  };

  const seenFlags = new Set();

  function markFlag(canonical) {
    if (seenFlags.has(canonical)) {
      throw new Error(`Duplicate option '${canonical}'`);
    }
    seenFlags.add(canonical);
  }

  function needValue(flag, i, inlineVal, { allowNegativeInt = false } = {}) {
    if (inlineVal !== undefined) {
      if (inlineVal === "") throw new Error(`Flag '${flag}' requires a non-empty value`);
      return { value: inlineVal, nextIndex: i };
    }
    const next = argv[i + 1];
    const okNegative = allowNegativeInt && next !== undefined && /^-\d+$/.test(next);
    if (next === undefined || (next.startsWith("-") && !okNegative)) {
      throw new Error(`Flag '${flag}' requires a value`);
    }
    return { value: next, nextIndex: i + 1 };
  }

  for (let i = 0; i < argv.length; i++) {
    const raw = argv[i];
    if (!raw.startsWith("-")) {
      throw new Error(`Unexpected positional argument '${raw}'`);
    }
    const eqIdx = raw.indexOf("=");
    const flag = eqIdx >= 0 ? raw.slice(0, eqIdx) : raw;
    const inlineVal = eqIdx >= 0 ? raw.slice(eqIdx + 1) : undefined;

    switch (flag) {
      case "-h":
      case "--help":
        markFlag("--help");
        if (inlineVal !== undefined) throw new Error(`Flag '${flag}' takes no value`);
        opts.help = true;
        break;
      case "--selftest":
        markFlag("--selftest");
        if (inlineVal !== undefined) throw new Error(`Flag '${flag}' takes no value`);
        opts.selftest = true;
        break;
      case "--list":
        markFlag("--list");
        if (inlineVal !== undefined) throw new Error(`Flag '${flag}' takes no value`);
        opts.list = true;
        break;
      case "--verify-coverage":
        markFlag("--verify-coverage");
        if (inlineVal !== undefined) throw new Error(`Flag '${flag}' takes no value`);
        opts.verifyCoverage = true;
        break;
      case "--require-complete":
        markFlag("--require-complete");
        if (inlineVal !== undefined) throw new Error(`Flag '${flag}' takes no value`);
        opts.requireComplete = true;
        break;
      case "--tier": {
        markFlag("--tier");
        const res = needValue(flag, i, inlineVal);
        opts.tier = res.value;
        i = res.nextIndex;
        break;
      }
      case "--milestone": {
        markFlag("--milestone");
        const res = needValue(flag, i, inlineVal);
        opts.milestone = res.value;
        i = res.nextIndex;
        break;
      }
      case "--filter": {
        markFlag("--filter");
        const res = needValue(flag, i, inlineVal);
        if (res.value.trim() === "") {
          throw new Error("Flag '--filter' requires a non-whitespace value");
        }
        opts.filter = res.value;
        i = res.nextIndex;
        break;
      }
      case "--target": {
        markFlag("--target");
        const res = needValue(flag, i, inlineVal);
        opts.target = res.value;
        i = res.nextIndex;
        break;
      }
      case "--base-url": {
        markFlag("--base-url");
        const res = needValue(flag, i, inlineVal);
        opts.baseUrl = res.value;
        i = res.nextIndex;
        break;
      }
      case "--live-url": {
        markFlag("--live-url");
        const res = needValue(flag, i, inlineVal);
        opts.liveUrl = res.value;
        i = res.nextIndex;
        break;
      }
      case "--explorer-url": {
        markFlag("--explorer-url");
        const res = needValue(flag, i, inlineVal);
        opts.explorerUrl = res.value;
        i = res.nextIndex;
        break;
      }
      case "--seed": {
        markFlag("--seed");
        const res = needValue(flag, i, inlineVal, { allowNegativeInt: true });
        opts.seed = res.value;
        i = res.nextIndex;
        break;
      }
      case "--browsers": {
        markFlag("--browsers");
        const res = needValue(flag, i, inlineVal);
        opts.browsers = res.value;
        i = res.nextIndex;
        break;
      }
      case "--json":
        markFlag("--json");
        opts.json = true;
        if (inlineVal !== undefined) {
          if (inlineVal.trim() === "") throw new Error("--json= requires a non-whitespace file path");
          opts.jsonPath = inlineVal;
        } else if (argv[i + 1] !== undefined && !argv[i + 1].startsWith("-")) {
          if (argv[i + 1].trim() === "") {
            throw new Error("Flag '--json' requires a non-whitespace file path");
          }
          opts.jsonPath = argv[++i];
        }
        break;
      default:
        throw new Error(`Unknown option '${raw}'`);
    }
  }

  // Validate CLI-supplied option values eagerly; defer process.env validation until after --help.
  resolveConfig({
    env: opts.help ? {} : process.env,
    milestone: opts.milestone,
    tier: opts.tier,
    filter: opts.filter,
    target: opts.target,
    baseUrl: opts.baseUrl,
    liveUrl: opts.liveUrl,
    explorerUrl: opts.explorerUrl,
    seed: opts.seed,
    browsers: opts.browsers,
  });

  return opts;
}

export function discoverTestFiles(rootDir = SUPER_E2E_ROOT) {
  const buckets = ["tier1", "tier2", "tier3", "tier4", "live-smoke"];
  const files = [];
  for (const dir of buckets) {
    const absDir = join(rootDir, dir);
    if (!existsSync(absDir)) continue;
    const entries = readdirSync(absDir, { withFileTypes: true })
      .filter((d) => d.isFile() && d.name.endsWith(".test.mjs"))
      .map((d) => d.name)
      .sort();
    for (const name of entries) {
      files.push(join(absDir, name));
    }
  }
  return files;
}

export async function collectRegisteredCases(files) {
  const banViolations = [];
  for (const file of files) {
    const src = readFileSync(file, "utf8");
    banViolations.push(...auditTestSourceForBans(src, file));
  }
  if (banViolations.length > 0) {
    const summary = banViolations
      .map((v) => `${v.file}:${v.line} [${v.rule}] ${v.snippet}`)
      .join("\n");
    const err = new Error(`Anti-cheat ban violation:\n${summary}`);
    err.banViolations = banViolations;
    throw err;
  }

  const collector = { cases: [], currentFile: null };
  globalThis[COLLECTOR_SYMBOL] = collector;
  try {
    for (const file of files) {
      collector.currentFile = file;
      const url = pathToFileURL(file).href + `?discover=${Date.now()}_${Math.random()}`;
      await import(url);
    }
  } finally {
    delete globalThis[COLLECTOR_SYMBOL];
  }

  const seenIds = new Set();
  for (const c of collector.cases) {
    if (seenIds.has(c.id)) {
      throw new Error(`Duplicate Super E2E test case ID '${c.id}' (in ${c.file})`);
    }
    seenIds.add(c.id);
  }
  return collector.cases;
}

export function buildCoverageReport(cases) {
  const byTier = { 1: 0, 2: 0, 3: 0, 4: 0, "live-smoke": 0 };
  const byMilestone = { m1: 0, m2: 0, m3: 0, m4: 0, m5: 0 };
  const coveredFeatures = new Set();
  const coveredEdgeCases = new Set();
  const coveredPbt = new Set();
  const coveredMbt = new Set();
  const coveredQb = new Set();
  const byOracle = {};

  for (const c of cases) {
    byTier[c.tier] = (byTier[c.tier] || 0) + 1;
    byMilestone[c.milestone] = (byMilestone[c.milestone] || 0) + 1;
    if (FEATURE_INVENTORY.includes(c.feature)) coveredFeatures.add(c.feature);
    if (EDGE_CASE_INVENTORY.includes(c.feature)) coveredEdgeCases.add(c.feature);
    if (QUALITY_BAR_IDS.includes(c.feature)) coveredQb.add(c.feature);
    if (PBT_IDS.includes(c.feature)) coveredPbt.add(c.feature);
    if (MBT_IDS.includes(c.feature)) coveredMbt.add(c.feature);
    if (c.pbtId && PBT_IDS.includes(c.pbtId)) coveredPbt.add(c.pbtId);
    if (c.mbtId && MBT_IDS.includes(c.mbtId)) coveredMbt.add(c.mbtId);
    for (const ec of c.edgeCases || []) {
      coveredEdgeCases.add(ec);
    }
    for (const ora of c.oracles || []) {
      byOracle[ora] = (byOracle[ora] || 0) + 1;
    }
  }

  const missingFeatures = FEATURE_INVENTORY.filter((f) => !coveredFeatures.has(f));
  const missingEdgeCases = EDGE_CASE_INVENTORY.filter((ec) => !coveredEdgeCases.has(ec));

  const floorsMet =
    missingFeatures.length === 0 &&
    missingEdgeCases.length === 0 &&
    byTier[1] >= COVERAGE_FLOORS.tier1 &&
    byTier[2] >= COVERAGE_FLOORS.tier2 &&
    byTier[3] >= COVERAGE_FLOORS.tier3 &&
    byTier[4] >= COVERAGE_FLOORS.tier4 &&
    cases.length >= COVERAGE_FLOORS.total;

  return {
    status:
      cases.length === 0
        ? "harness_ready_awaiting_wave2"
        : floorsMet
          ? "complete"
          : "partial",
    total: cases.length,
    floors: COVERAGE_FLOORS,
    floorsMet,
    byTier,
    byMilestone,
    coveredFeaturesCount: coveredFeatures.size,
    totalFeaturesCount: FEATURE_INVENTORY.length,
    missingFeatures,
    coveredEdgeCasesCount: coveredEdgeCases.size,
    totalEdgeCasesCount: EDGE_CASE_INVENTORY.length,
    missingEdgeCases,
    coveredPbtCount: coveredPbt.size,
    coveredMbtCount: coveredMbt.size,
    coveredQbCount: coveredQb.size,
    byOracle,
  };
}

function emitOutput(payload, opts) {
  const serialized = JSON.stringify(payload, null, 2);
  if (opts.jsonPath) {
    writeFileSync(resolve(opts.jsonPath), serialized + "\n", "utf8");
  }
  if (opts.json && !opts.jsonPath) {
    process.stdout.write(serialized + "\n");
  }
}

async function executeTestFiles(files, envUpdates, opts, expectedCount = null) {
  const prevEnv = {};
  for (const [k, v] of Object.entries(envUpdates)) {
    prevEnv[k] = process.env[k];
    if (v === undefined) delete process.env[k];
    else process.env[k] = String(v);
  }

  let passed = 0;
  let failed = 0;
  let skipped = 0;
  let todo = 0;
  let cancelled = 0;
  const failures = [];
  const countedSkipKeys = new Set();
  const countedTodoKeys = new Set();

  const evKey = (ev) => `${ev.file || ""}:${ev.line || 0}:${ev.column || 0}:${ev.name || ""}`;

  try {
    const stream = runNodeTests({
      files,
      isolation: "process",
      concurrency: false,
    });

    stream.on("test:pass", (ev) => {
      if (ev.details?.type === "suite") return;
      if (ev.skip !== undefined && ev.skip !== false) {
        const k = evKey(ev);
        if (!countedSkipKeys.has(k)) {
          countedSkipKeys.add(k);
          skipped += 1;
        }
        failures.push({
          name: ev.name,
          file: ev.file ? basename(ev.file) : undefined,
          error: `Skipped test forbidden (${ev.skip === true ? "skip" : ev.skip})`,
        });
      } else if (ev.todo !== undefined && ev.todo !== false) {
        const k = evKey(ev);
        if (!countedTodoKeys.has(k)) {
          countedTodoKeys.add(k);
          todo += 1;
        }
        failures.push({
          name: ev.name,
          file: ev.file ? basename(ev.file) : undefined,
          error: `TODO test forbidden (${ev.todo === true ? "todo" : ev.todo})`,
        });
      } else {
        passed += 1;
      }
    });
    stream.on("test:fail", (ev) => {
      if (ev.details?.type === "suite") return;
      if (ev.skip !== undefined && ev.skip !== false) {
        const k = evKey(ev);
        if (!countedSkipKeys.has(k)) {
          countedSkipKeys.add(k);
          skipped += 1;
        }
      } else if (ev.todo !== undefined && ev.todo !== false) {
        const k = evKey(ev);
        if (!countedTodoKeys.has(k)) {
          countedTodoKeys.add(k);
          todo += 1;
        }
        failures.push({
          name: ev.name,
          file: ev.file ? basename(ev.file) : undefined,
          error: `TODO test forbidden: ${ev.details?.error?.message || ev.todo}`,
        });
        return;
      }
      failed += 1;
      failures.push({
        name: ev.name,
        file: ev.file ? basename(ev.file) : undefined,
        error: ev.details?.error?.message || String(ev.details?.error || "failed"),
      });
    });
    stream.on("test:skip", (ev) => {
      const k = evKey(ev);
      if (!countedSkipKeys.has(k)) {
        countedSkipKeys.add(k);
        skipped += 1;
      }
    });
    stream.on("test:cancel", () => {
      cancelled += 1;
    });
    stream.on("test:summary", (ev) => {
      const c = ev.counts;
      if (!c) return;
      if (typeof c.skipped === "number") skipped = Math.max(skipped, c.skipped);
      if (typeof c.todo === "number") todo = Math.max(todo, c.todo);
      if (typeof c.cancelled === "number") cancelled = Math.max(cancelled, c.cancelled);
      if (typeof c.failed === "number") failed = Math.max(failed, c.failed);
    });

    if (!opts.json || opts.jsonPath) {
      stream.compose(specReporter).pipe(process.stdout);
    } else {
      // Drain TestsStream in --json stdout mode so 'end' fires cleanly without hanging.
      stream.resume();
    }

    await new Promise((resolveDone, rejectDone) => {
      stream.on("end", resolveDone);
      stream.on("error", rejectDone);
    });
  } finally {
    for (const [k, prev] of Object.entries(prevEnv)) {
      if (prev === undefined) delete process.env[k];
      else process.env[k] = prev;
    }
  }

  const totalExecuted = passed + failed + skipped + todo + cancelled;
  if (expectedCount !== null && totalExecuted !== expectedCount) {
    failures.push({
      name: "<runner-count-mismatch>",
      error: `Expected exactly ${expectedCount} registered defineSuperCase test(s), executed ${totalExecuted}`,
    });
  }
  const ok =
    failed === 0 &&
    skipped === 0 &&
    todo === 0 &&
    cancelled === 0 &&
    passed > 0 &&
    (expectedCount === null || totalExecuted === expectedCount);
  return { ok, passed, failed, skipped, todo, cancelled, failures };
}

async function main() {
  let opts;
  try {
    opts = parseCliArgs(process.argv.slice(2));
  } catch (err) {
    process.stderr.write(`Error: ${err.message}\n\n${USAGE}`);
    process.exitCode = 2;
    return;
  }

  if (opts.help) {
    process.stdout.write(USAGE);
    return;
  }

  if (opts.selftest) {
    const selftestFile = resolve(SUPER_E2E_ROOT, "harness/selftest.test.mjs");
    const summary = await executeTestFiles([selftestFile], {}, opts);
    if (opts.json) {
      emitOutput({ mode: "selftest", ...summary }, opts);
    }
    if (!summary.ok) process.exitCode = 1;
    return;
  }

  const isDiscoveryOnly = opts.list || opts.verifyCoverage;
  let cfg = null;
  if (!isDiscoveryOnly) {
    cfg = resolveConfig({
      milestone: opts.milestone,
      tier: opts.tier,
      filter: opts.filter,
      target: opts.target,
      baseUrl: opts.baseUrl,
      liveUrl: opts.liveUrl,
      explorerUrl: opts.explorerUrl,
      seed: opts.seed,
      browsers: opts.browsers,
    });
    try {
      requireLiveOrMiniflareTarget(cfg);
    } catch (err) {
      process.stderr.write(`Fail-closed: ${err.message}\n`);
      process.exitCode = 2;
      return;
    }
  }

  const discoveredFiles = discoverTestFiles(SUPER_E2E_ROOT);

  // Static anti-skip / anti-mock audit on every discovered test file BEFORE dynamic import().
  let allCases;
  try {
    allCases = await collectRegisteredCases(discoveredFiles);
  } catch (err) {
    if (Array.isArray(err.banViolations) && err.banViolations.length > 0) {
      for (const v of err.banViolations) {
        process.stderr.write(`Anti-cheat ban violation: ${v.file}:${v.line} [${v.rule}] ${v.snippet}\n`);
      }
      process.exitCode = 1;
      return;
    }
    throw err;
  }
  const coverage = buildCoverageReport(allCases);

  if (isDiscoveryOnly) {
    const payload = {
      mode: opts.verifyCoverage ? "verify-coverage" : "list",
      files: discoveredFiles,
      coverage,
      ...(opts.list ? { cases: allCases } : {}),
    };
    if (opts.json) {
      emitOutput(payload, opts);
    } else {
      process.stdout.write(
        `Super E2E discovery: ${allCases.length} cases across ${discoveredFiles.length} file(s) [status=${coverage.status}]\n` +
          `  Features: ${coverage.coveredFeaturesCount}/${coverage.totalFeaturesCount} | ` +
          `ECs: ${coverage.coveredEdgeCasesCount}/${coverage.totalEdgeCasesCount} | ` +
          `Tiers: T1=${coverage.byTier[1]} T2=${coverage.byTier[2]} T3=${coverage.byTier[3]} T4=${coverage.byTier[4]} live=${coverage.byTier["live-smoke"]}\n`,
      );
      if (opts.list) {
        for (const c of allCases) {
          process.stdout.write(`  - ${c.id} [${c.milestone}|T${c.tier}|${c.feature}] (${c.oracles.join(",")})\n`);
        }
      }
    }
    if (opts.requireComplete && !coverage.floorsMet) {
      process.stderr.write(
        `Coverage floors NOT met: missingFeatures=${coverage.missingFeatures.length}, ` +
          `missingECs=${coverage.missingEdgeCases.length}, total=${coverage.total}/${COVERAGE_FLOORS.total}\n`,
      );
      process.exitCode = 1;
    }
    return;
  }

  const envUpdates = {
    SUPER_E2E_MILESTONE: opts.milestone ?? process.env.SUPER_E2E_MILESTONE ?? "all",
    SUPER_E2E_TIER: opts.tier ?? process.env.SUPER_E2E_TIER ?? "all",
    SUPER_E2E_FILTER: cfg.filter || undefined,
    SUPER_E2E_TARGET: cfg.target,
    SUPER_E2E_BOOT: cfg.bootMiniflare ? "miniflare" : process.env.SUPER_E2E_BOOT,
    SUPER_E2E_BASE_URL: cfg.baseUrl,
    SUPER_E2E_LIVE_URL: cfg.liveUrl,
    SUPER_E2E_EXPLORER_URL: cfg.explorerUrl,
    SUPER_E2E_SEED: String(cfg.seed),
    SUPER_E2E_BROWSERS: cfg.browsers.join(","),
  };

  const matchedCases = allCases.filter((c) => matchesActiveFilter(c, envUpdates));
  if (matchedCases.length === 0) {
    process.stderr.write(
      `Fail-closed: 0 test cases matched (discovered=${allCases.length}, milestone=${envUpdates.SUPER_E2E_MILESTONE}, tier=${envUpdates.SUPER_E2E_TIER}, filter=${envUpdates.SUPER_E2E_FILTER || "<none>"}).\n`,
    );
    process.exitCode = 2;
    return;
  }

  const matchedFileSet = new Set(matchedCases.map((c) => c.file).filter(Boolean));
  const matchedFiles = discoveredFiles.filter((f) => matchedFileSet.has(f));

  const summary = await executeTestFiles(matchedFiles, envUpdates, opts, matchedCases.length);
  if (opts.json) {
    emitOutput({ mode: "run", matchedCases: matchedCases.length, matchedFiles, ...summary }, opts);
  }
  if (!summary.ok) {
    if (!opts.json || opts.jsonPath) {
      for (const f of summary.failures) {
        process.stderr.write(`Fail-closed: ${f.name}: ${f.error}\n`);
      }
    }
    process.exitCode = 1;
  }
}

const isEntrypoint =
  process.argv[1] && resolve(process.argv[1]) === resolve(fileURLToPath(import.meta.url));
if (isEntrypoint) {
  await main();
}
