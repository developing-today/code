#!/usr/bin/env node
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import {
  bootstrapLiveIdServers,
  buildLiveTestInputArtifacts,
} from '../lib/live_bootstrap.mjs';
import {
  cleanupActiveTestTempDirsSync,
  formatHumanSummary,
  runTests,
} from '../lib/runner.mjs';
import {
  CANONICAL_SUITES,
  CANONICAL_TIERS,
  DEFAULT_FLEET_REPO,
  DEFAULT_TARGET_REPO,
  discoverTargets,
  ensureToolchainPath,
} from '../lib/targets.mjs';
import {
  formatSelfTestSummary,
  runSelfTest,
} from '../self-test/harness.mjs';
import {
  computeFeatureCoverage,
  discoverSuites,
  filterTests,
} from '../suites/registry.mjs';

const HELP_TEXT = `Usage: run-e2e.mjs [options]

Opaque-box, requirement-driven multi-platform E2E test harness.

Selection Options:
  --all                           Run all tiers (1-4) and all discovered suites
  --tier <1|2|3|4>                Filter by tier (repeatable or comma-separated)
  --suite <name>                  Filter by canonical suite (repeatable or comma-separated)
                                  Suites: ${CANONICAL_SUITES.join(', ')}
  --test <id-or-substring>        Filter tests by ID or title substring (repeatable)
  --list                          List discovered tests matching filters and exit 0
  --self-test                     Run the full 4-phase self-test oracle in mktemp -d

Target & Environment Options:
  --target-repo <path>            Target code repo (default: ${DEFAULT_TARGET_REPO})
  --fleet-repo <path>             Target fleet repo (default: ${DEFAULT_FLEET_REPO})
  --base-ref <ref>                Base git ref (default: main)
  --head-ref <ref>                Head git ref (default: HEAD)
  --branch-name <name>            Explicit git branch name for Drive parity lookups
  --drive-mode <mode>             Drive verification mode: live | local-dir | mock-json (default: live)
  --drive-path <path>             Path for local-dir or mock-json Drive modes
  --timeout <ms>                  Per-test timeout in milliseconds (default: 180000 live, 30000 --self-test)

Live Endpoint Override Options (disable auto-boot when any endpoint flag is supplied):
  --http-url <url>                Explicit live id-web HTTP URL (http:// or https://)
  --html-url <url>                Explicit standalone roc-html HTTP URL (http:// or https://)
  --gopher-addr <host:port>       Explicit live Gopher TCP address
  --gemini-addr <host:port>       Explicit live Gemini TLS address
  --gemini-alt-addr <host:port>   Explicit rotated-cert Gemini TLS address
  --gemini-fingerprint <64-hex>   Explicit primary Gemini TLS SHA-256 fingerprint
  --gemini-alt-fingerprint <hex>  Explicit rotated Gemini TLS SHA-256 fingerprint
  --telnet-addr <host:port>       Explicit live Telnet TCP address
  --ssh-addr <host:port>          Explicit live World SSH TCP address
  --ssh-host-key <SHA256:...>     Explicit live SSH host-key fingerprint
  --no-auto-serve                 Do not automatically spawn real id serve processes

Output Options:
  --json <path|->                 Write machine-readable JSON report to <path> or stdout ('-').
                                  When '-', stdout is pure JSON and human summary goes to stderr.
  --help, -h                      Show this help text and exit 0

Exit Codes:
  0  All selected tests passed (total > 0), or --list / --help, or 100% --self-test pass
  1  One or more tests failed/errored (or self-test check/mutation escaped)
  2  Invalid CLI usage or filter matched 0 tests (outside --list)
`;

function splitCsvArg(flag, val) {
  const raw = String(val ?? '');
  if (raw.trim().length === 0) {
    throw new Error(`Invalid ${flag} value "${raw}"; expected non-empty value`);
  }
  const parts = raw.split(',').map((s) => s.trim());
  if (parts.some((p) => p.length === 0)) {
    throw new Error(`Invalid ${flag} value "${raw}"; empty item in comma-separated list`);
  }
  return parts;
}

function parseNonEmptyValue(flag, val) {
  const raw = String(val ?? '');
  if (raw.trim().length === 0) {
    throw new Error(`Invalid ${flag} value "${raw}"; expected non-empty value`);
  }
  return raw;
}

function parsePositiveMs(flag, raw) {
  const s = String(raw ?? '').trim();
  const parsed = Number(s);
  if (!s || !Number.isSafeInteger(parsed) || parsed < 1) {
    throw new Error(`Invalid ${flag} value "${raw}"; expected positive integer ms`);
  }
  return parsed;
}

function parseHttpUrl(flag, raw) {
  const s = parseNonEmptyValue(flag, raw).trim();
  let parsed;
  try {
    parsed = new URL(s);
  } catch {
    throw new Error(`Invalid ${flag} value "${raw}"; expected valid http:// or https:// URL`);
  }
  if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') {
    throw new Error(`Invalid ${flag} protocol "${parsed.protocol}"; expected http: or https:`);
  }
  return s.replace(/\/+$/, '');
}

function parseHostPort(flag, raw) {
  const s = parseNonEmptyValue(flag, raw).trim();
  let host;
  let portStr;
  if (s.startsWith('[')) {
    const closeIdx = s.indexOf(']:');
    if (closeIdx <= 1) {
      throw new Error(`Invalid ${flag} value "${raw}"; expected [ipv6]:port`);
    }
    host = s.slice(1, closeIdx);
    portStr = s.slice(closeIdx + 2);
  } else {
    const lastColon = s.lastIndexOf(':');
    if (lastColon <= 0 || s.indexOf(':') !== lastColon) {
      throw new Error(`Invalid ${flag} value "${raw}"; expected host:port`);
    }
    host = s.slice(0, lastColon);
    portStr = s.slice(lastColon + 1);
  }
  if (!host || /\s/.test(host)) {
    throw new Error(`Invalid ${flag} host in "${raw}"`);
  }
  const port = Number(portStr);
  if (!/^\d+$/.test(portStr) || !Number.isSafeInteger(port) || port < 1 || port > 65535) {
    throw new Error(`Invalid ${flag} port "${portStr}"; expected integer 1..65535`);
  }
  return { host, port };
}

function parseHex64(flag, raw) {
  const s = parseNonEmptyValue(flag, raw).trim().toLowerCase();
  if (!/^[0-9a-f]{64}$/.test(s)) {
    throw new Error(`Invalid ${flag} value "${raw}"; expected 64 lowercase hex characters`);
  }
  return s;
}

function parseSshHostKey(flag, raw) {
  const s = parseNonEmptyValue(flag, raw).trim();
  if (!s.startsWith('SHA256:') || s.length < 12 || /\s/.test(s)) {
    throw new Error(`Invalid ${flag} value "${raw}"; expected SHA256:<fingerprint>`);
  }
  return s;
}

function parseCliArgs(argv) {
  const opts = {
    tiers: [],
    suites: [],
    testFilters: [],
    all: false,
    list: false,
    selfTest: false,
    help: false,
    targetRepo: process.env.E2E_TARGET_REPO || DEFAULT_TARGET_REPO,
    fleetRepo: process.env.E2E_FLEET_REPO || DEFAULT_FLEET_REPO,
    baseRef: 'main',
    headRef: 'HEAD',
    branchName: null,
    driveMode: 'live',
    drivePath: null,
    jsonOut: null,
    timeoutMs: 30000,
    timeoutExplicit: false,
    noAutoServe: false,
    httpUrl: null,
    htmlUrl: null,
    gopherAddr: null,
    geminiAddr: null,
    geminiAltAddr: null,
    geminiFingerprint: null,
    geminiAltFingerprint: null,
    telnetAddr: null,
    sshAddr: null,
    sshHostKey: null,
  };

  const requireValue = (flag, i) => {
    if (i + 1 >= argv.length) {
      throw new Error(`Flag ${flag} requires a value`);
    }
    return argv[i + 1];
  };

  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    if (arg === '--help' || arg === '-h') {
      opts.help = true;
    } else if (arg === '--all') {
      opts.all = true;
    } else if (arg === '--list') {
      opts.list = true;
    } else if (arg === '--self-test') {
      opts.selfTest = true;
    } else if (arg === '--no-auto-serve') {
      opts.noAutoServe = true;
    } else if (arg === '--tier') {
      const v = requireValue(arg, i++);
      for (const item of splitCsvArg('--tier', v)) {
        const n = Number(item);
        if (!CANONICAL_TIERS.includes(n)) {
          throw new Error(`Invalid --tier value "${item}"; expected 1, 2, 3, or 4`);
        }
        opts.tiers.push(n);
      }
    } else if (arg.startsWith('--tier=')) {
      for (const item of splitCsvArg('--tier', arg.slice('--tier='.length))) {
        const n = Number(item);
        if (!CANONICAL_TIERS.includes(n)) {
          throw new Error(`Invalid --tier value "${item}"; expected 1, 2, 3, or 4`);
        }
        opts.tiers.push(n);
      }
    } else if (arg === '--suite') {
      const v = requireValue(arg, i++);
      for (const item of splitCsvArg('--suite', v)) {
        if (!CANONICAL_SUITES.includes(item)) {
          throw new Error(`Invalid --suite "${item}"; canonical suites: ${CANONICAL_SUITES.join(', ')}`);
        }
        opts.suites.push(item);
      }
    } else if (arg.startsWith('--suite=')) {
      for (const item of splitCsvArg('--suite', arg.slice('--suite='.length))) {
        if (!CANONICAL_SUITES.includes(item)) {
          throw new Error(`Invalid --suite "${item}"; canonical suites: ${CANONICAL_SUITES.join(', ')}`);
        }
        opts.suites.push(item);
      }
    } else if (arg === '--test') {
      opts.testFilters.push(parseNonEmptyValue('--test', requireValue(arg, i++)));
    } else if (arg.startsWith('--test=')) {
      opts.testFilters.push(parseNonEmptyValue('--test', arg.slice('--test='.length)));
    } else if (arg === '--target-repo') {
      opts.targetRepo = requireValue(arg, i++);
    } else if (arg.startsWith('--target-repo=')) {
      opts.targetRepo = arg.slice('--target-repo='.length);
    } else if (arg === '--fleet-repo') {
      opts.fleetRepo = requireValue(arg, i++);
    } else if (arg.startsWith('--fleet-repo=')) {
      opts.fleetRepo = arg.slice('--fleet-repo='.length);
    } else if (arg === '--base-ref') {
      opts.baseRef = requireValue(arg, i++);
    } else if (arg.startsWith('--base-ref=')) {
      opts.baseRef = arg.slice('--base-ref='.length);
    } else if (arg === '--head-ref') {
      opts.headRef = requireValue(arg, i++);
    } else if (arg.startsWith('--head-ref=')) {
      opts.headRef = arg.slice('--head-ref='.length);
    } else if (arg === '--branch-name') {
      opts.branchName = parseNonEmptyValue('--branch-name', requireValue(arg, i++));
    } else if (arg.startsWith('--branch-name=')) {
      opts.branchName = parseNonEmptyValue('--branch-name', arg.slice('--branch-name='.length));
    } else if (arg === '--drive-mode') {
      opts.driveMode = requireValue(arg, i++);
    } else if (arg.startsWith('--drive-mode=')) {
      opts.driveMode = arg.slice('--drive-mode='.length);
    } else if (arg === '--drive-path') {
      opts.drivePath = requireValue(arg, i++);
    } else if (arg.startsWith('--drive-path=')) {
      opts.drivePath = arg.slice('--drive-path='.length);
    } else if (arg === '--http-url') {
      opts.httpUrl = parseHttpUrl('--http-url', requireValue(arg, i++));
    } else if (arg.startsWith('--http-url=')) {
      opts.httpUrl = parseHttpUrl('--http-url', arg.slice('--http-url='.length));
    } else if (arg === '--html-url') {
      opts.htmlUrl = parseHttpUrl('--html-url', requireValue(arg, i++));
    } else if (arg.startsWith('--html-url=')) {
      opts.htmlUrl = parseHttpUrl('--html-url', arg.slice('--html-url='.length));
    } else if (arg === '--gopher-addr') {
      opts.gopherAddr = parseHostPort('--gopher-addr', requireValue(arg, i++));
    } else if (arg.startsWith('--gopher-addr=')) {
      opts.gopherAddr = parseHostPort('--gopher-addr', arg.slice('--gopher-addr='.length));
    } else if (arg === '--gemini-addr') {
      opts.geminiAddr = parseHostPort('--gemini-addr', requireValue(arg, i++));
    } else if (arg.startsWith('--gemini-addr=')) {
      opts.geminiAddr = parseHostPort('--gemini-addr', arg.slice('--gemini-addr='.length));
    } else if (arg === '--gemini-alt-addr') {
      opts.geminiAltAddr = parseHostPort('--gemini-alt-addr', requireValue(arg, i++));
    } else if (arg.startsWith('--gemini-alt-addr=')) {
      opts.geminiAltAddr = parseHostPort('--gemini-alt-addr', arg.slice('--gemini-alt-addr='.length));
    } else if (arg === '--gemini-fingerprint') {
      opts.geminiFingerprint = parseHex64('--gemini-fingerprint', requireValue(arg, i++));
    } else if (arg.startsWith('--gemini-fingerprint=')) {
      opts.geminiFingerprint = parseHex64('--gemini-fingerprint', arg.slice('--gemini-fingerprint='.length));
    } else if (arg === '--gemini-alt-fingerprint') {
      opts.geminiAltFingerprint = parseHex64('--gemini-alt-fingerprint', requireValue(arg, i++));
    } else if (arg.startsWith('--gemini-alt-fingerprint=')) {
      opts.geminiAltFingerprint = parseHex64('--gemini-alt-fingerprint', arg.slice('--gemini-alt-fingerprint='.length));
    } else if (arg === '--telnet-addr') {
      opts.telnetAddr = parseHostPort('--telnet-addr', requireValue(arg, i++));
    } else if (arg.startsWith('--telnet-addr=')) {
      opts.telnetAddr = parseHostPort('--telnet-addr', arg.slice('--telnet-addr='.length));
    } else if (arg === '--ssh-addr') {
      opts.sshAddr = parseHostPort('--ssh-addr', requireValue(arg, i++));
    } else if (arg.startsWith('--ssh-addr=')) {
      opts.sshAddr = parseHostPort('--ssh-addr', arg.slice('--ssh-addr='.length));
    } else if (arg === '--ssh-host-key') {
      opts.sshHostKey = parseSshHostKey('--ssh-host-key', requireValue(arg, i++));
    } else if (arg.startsWith('--ssh-host-key=')) {
      opts.sshHostKey = parseSshHostKey('--ssh-host-key', arg.slice('--ssh-host-key='.length));
    } else if (arg === '--timeout' || arg === '--timeout-ms') {
      const raw = requireValue(arg, i++);
      opts.timeoutMs = parsePositiveMs(arg, raw);
      opts.timeoutExplicit = true;
    } else if (arg.startsWith('--timeout=') || arg.startsWith('--timeout-ms=')) {
      const eqIdx = arg.indexOf('=');
      opts.timeoutMs = parsePositiveMs(arg.slice(0, eqIdx), arg.slice(eqIdx + 1));
      opts.timeoutExplicit = true;
    } else if (arg === '--json') {
      const next = argv[i + 1];
      if (!next) {
        opts.jsonOut = '-';
      } else if (next.startsWith('-') && next !== '-') {
        if (next === '-h' || next === '--help' || next.startsWith('--')) {
          opts.jsonOut = '-';
        } else {
          throw new Error(`Invalid --json output path "${next}"; use "-" for stdout or a non-flag file path`);
        }
      } else {
        opts.jsonOut = next;
        i += 1;
      }
    } else if (arg.startsWith('--json=')) {
      const val = arg.slice('--json='.length);
      if (val.trim().length === 0) {
        throw new Error('Invalid --json= value ""; expected file path or "-"');
      }
      if (val.startsWith('-') && val !== '-') {
        throw new Error(`Invalid --json output path "${val}"; use "-" for stdout or a non-flag file path`);
      }
      opts.jsonOut = val;
    } else {
      throw new Error(`Unknown CLI argument: ${arg}`);
    }
  }

  if (!['live', 'local-dir', 'mock-json'].includes(opts.driveMode)) {
    throw new Error(`Invalid --drive-mode "${opts.driveMode}"; expected live, local-dir, or mock-json`);
  }
  if ((opts.driveMode === 'local-dir' || opts.driveMode === 'mock-json') && !opts.drivePath && !opts.selfTest && !opts.list && !opts.help) {
    throw new Error(`--drive-mode ${opts.driveMode} requires --drive-path <path>`);
  }
  if (!opts.help) {
    if (opts.geminiAltAddr && !opts.geminiAddr) {
      throw new Error('--gemini-alt-addr requires --gemini-addr <host:port>');
    }
    if (opts.geminiFingerprint && !opts.geminiAddr) {
      throw new Error('--gemini-fingerprint requires --gemini-addr <host:port>');
    }
    if (opts.geminiAltFingerprint && !opts.geminiAddr) {
      throw new Error('--gemini-alt-fingerprint requires --gemini-addr <host:port>');
    }
    if (opts.sshHostKey && !opts.sshAddr) {
      throw new Error('--ssh-host-key requires --ssh-addr <host:port>');
    }
  }

  return opts;
}

function buildExplicitEndpoints(opts) {
  const endpoints = {};
  if (opts.httpUrl) {
    endpoints.http = opts.httpUrl;
    endpoints.coreHttp = opts.httpUrl;
    endpoints.appsHttp = opts.httpUrl;
    endpoints.viewersHttp = opts.httpUrl;
    endpoints.e2eHttp = opts.httpUrl;
  }
  if (opts.htmlUrl) {
    endpoints.html = opts.htmlUrl;
    endpoints.coreHtml = opts.htmlUrl;
  }
  if (opts.gopherAddr) {
    endpoints.gopher = opts.gopherAddr;
    endpoints.coreGopher = opts.gopherAddr;
    endpoints.viewersGopher = opts.gopherAddr;
    endpoints.e2eGopher = opts.gopherAddr;
  }
  if (opts.geminiAddr) {
    const gem = {
      ...opts.geminiAddr,
      ...(opts.geminiFingerprint ? { fingerprint: opts.geminiFingerprint } : {}),
      ...(opts.geminiAltAddr ? { rotatedHost: opts.geminiAltAddr.host, rotatedPort: opts.geminiAltAddr.port } : {}),
      ...(opts.geminiAltFingerprint ? { rotatedFingerprint: opts.geminiAltFingerprint } : {}),
    };
    endpoints.gemini = gem;
    endpoints.coreGemini = gem;
    endpoints.viewersGemini = gem;
    endpoints.e2eGemini = gem;
  }
  if (opts.telnetAddr) {
    endpoints.telnet = opts.telnetAddr;
    endpoints.coreTelnet = opts.telnetAddr;
    endpoints.viewersTelnet = opts.telnetAddr;
    endpoints.e2eTelnet = opts.telnetAddr;
  }
  if (opts.sshAddr) {
    const ssh = {
      ...opts.sshAddr,
      banner: 'SSH-2.0-russh',
      ...(opts.sshHostKey ? { hostKeyFingerprint: opts.sshHostKey } : {}),
    };
    endpoints.ssh = ssh;
    endpoints.coreSsh = ssh;
    endpoints.viewersSsh = ssh;
    endpoints.e2eSsh = ssh;
  }
  return endpoints;
}

function writeAll(stream, text) {
  return new Promise((resolve, reject) => {
    stream.write(text, 'utf8', (err) => (err ? reject(err) : resolve()));
  });
}

function safeJsonStringify(payload) {
  const ancestors = [];
  return JSON.stringify(payload, function replacer(_k, v) {
    if (typeof v === 'bigint') return v.toString();
    if (v && typeof v === 'object') {
      while (ancestors.length > 0 && ancestors[ancestors.length - 1] !== this) {
        ancestors.pop();
      }
      if (ancestors.includes(v)) return '[Circular]';
      ancestors.push(v);
    }
    return v;
  }, 2);
}

async function emitOutput(jsonPayload, humanText, jsonOut) {
  if (jsonOut === '-') {
    await writeAll(process.stdout, `${safeJsonStringify(jsonPayload)}\n`);
    if (humanText) {
      await writeAll(process.stderr, `${humanText}\n`);
    }
    return;
  }
  if (jsonOut) {
    const resolved = path.resolve(jsonOut);
    fs.mkdirSync(path.dirname(resolved), { recursive: true });
    fs.writeFileSync(resolved, `${safeJsonStringify(jsonPayload)}\n`, 'utf8');
  }
  if (humanText) {
    await writeAll(process.stdout, `${humanText}\n`);
  }
}

async function main() {
  ensureToolchainPath();

  let opts;
  try {
    opts = parseCliArgs(process.argv.slice(2));
  } catch (err) {
    process.stderr.write(`CLI Error: ${err.message}\n\nRun with --help for usage.\n`);
    process.exit(2);
  }

  if (opts.help) {
    await writeAll(process.stdout, HELP_TEXT);
    process.exit(0);
  }

  // Mode 1: --self-test (4-phase oracle in mktemp -d)
  if (opts.selfTest) {
    const report = await runSelfTest({ timeoutMs: opts.timeoutMs });
    const summary = formatSelfTestSummary(report);
    await emitOutput(report, summary, opts.jsonOut);
    process.exit(report.ok ? 0 : 1);
  }

  // Discover all suites
  let discovered;
  try {
    discovered = await discoverSuites();
  } catch (err) {
    process.stderr.write(`Suite Registry Validation Error: ${err.message}\n`);
    process.exit(2);
  }

  const selected = filterTests(discovered.tests, {
    tiers: opts.tiers,
    suites: opts.suites,
    testFilters: opts.testFilters,
  });

  // Mode 2: --list
  if (opts.list) {
    const coverage = computeFeatureCoverage(selected);
    const listPayload = {
      schemaVersion: 1,
      mode: 'list',
      totalSuites: discovered.suites.length,
      totalTests: selected.length,
      featureCoverage: coverage,
      tests: selected.map((t) => ({
        id: t.id,
        tier: t.tier,
        suite: t.suite,
        features: t.features,
        edgeCases: t.edgeCases,
        title: t.title,
        tags: t.tags,
      })),
    };
    const lines = [
      `Discovered ${selected.length} test(s) across ${discovered.suites.length} suite file(s) (feature coverage: ${coverage.coveredCount}/${coverage.totalInventory}):`,
      ...selected.map(
        (t) => `  T${t.tier} [${t.suite}] ${t.id} | features=[${t.features.join(',')}]${t.edgeCases.length ? ` edgeCases=[${t.edgeCases.join(',')}]` : ''} | ${t.title}`,
      ),
    ];
    await emitOutput(listPayload, lines.join('\n'), opts.jsonOut);
    process.exit(0);
  }

  // Require explicit selection (--all or --tier / --suite / --test)
  const hasExplicitSelection = opts.all || opts.tiers.length > 0 || opts.suites.length > 0 || opts.testFilters.length > 0;
  if (!hasExplicitSelection) {
    process.stderr.write('CLI Error: specify --all, --tier, --suite, --test, --list, or --self-test.\n\nRun with --help for usage.\n');
    process.exit(2);
  }

  // Never silently succeed on 0 matched tests!
  if (selected.length === 0) {
    process.stderr.write(
      `Error: filter matched 0 tests (discovered ${discovered.tests.length} total across ${discovered.suites.length} suite file(s)). Refusing to exit 0.\n`,
    );
    process.exit(2);
  }

  // Mode 3: Execute selected E2E tests (auto-boot real multi-protocol `id serve` when appropriate)
  const liveTimeoutMs = opts.timeoutExplicit ? opts.timeoutMs : 180000;
  const explicitEndpoints = buildExplicitEndpoints(opts);
  const hasExplicitEndpoints = Object.keys(explicitEndpoints).length > 0;
  const allPipelineOnly = selected.every((t) => t.suite === 'pipeline');
  const discoveredTargets = discoverTargets(opts.targetRepo, opts.fleetRepo);

  const bootAc = new AbortController();
  let liveEnv = null;
  let liveCleanupHooks = null;
  let explicitInputsDir = null;
  let cleanupPromise = null;
  let signalCount = 0;
  let endpoints = explicitEndpoints;
  let targetsOverrides = {};

  const cleanupAllSync = () => {
    if (!bootAc.signal.aborted) {
      try { bootAc.abort(new Error('cleanupAllSync')); } catch { /* ignore */ }
    }
    const hooks = liveEnv || liveCleanupHooks;
    if (hooks) {
      try { hooks.cleanupSync(); } catch { /* ignore */ }
    }
    if (explicitInputsDir) {
      try { fs.rmSync(explicitInputsDir, { recursive: true, force: true }); } catch { /* ignore */ }
    }
    try { cleanupActiveTestTempDirsSync(); } catch { /* ignore */ }
  };

  const cleanupAll = () => {
    if (cleanupPromise) return cleanupPromise;
    cleanupPromise = (async () => {
      if (!bootAc.signal.aborted) {
        try { bootAc.abort(new Error('cleanupAll')); } catch { /* ignore */ }
      }
      const hooks = liveEnv || liveCleanupHooks;
      if (hooks) {
        try { await hooks.cleanup(); } catch { /* ignore */ }
        liveEnv = null;
        liveCleanupHooks = null;
      }
      if (explicitInputsDir) {
        try {
          await fs.promises.rm(explicitInputsDir, { recursive: true, force: true, maxRetries: 5, retryDelay: 50 });
        } catch { /* ignore */ }
        explicitInputsDir = null;
      }
      try { cleanupActiveTestTempDirsSync(); } catch { /* ignore */ }
    })();
    return cleanupPromise;
  };

  const onSignal = (sig) => {
    const exitCode = sig === 'SIGINT' ? 130 : 143;
    signalCount += 1;
    if (!bootAc.signal.aborted) {
      try { bootAc.abort(new Error(`Received ${sig}`)); } catch { /* ignore */ }
    }
    if (signalCount > 1) {
      cleanupAllSync();
      process.exit(exitCode);
    }
    cleanupAll()
      .catch(() => {
        cleanupAllSync();
      })
      .finally(() => {
        cleanupAllSync();
        process.exit(exitCode);
      });
  };
  process.on('SIGINT', onSignal);
  process.on('SIGTERM', onSignal);
  process.on('exit', cleanupAllSync);

  let report;
  try {
    if (!opts.noAutoServe && !hasExplicitEndpoints && !allPipelineOnly && Boolean(discoveredTargets.idBinary)) {
      liveEnv = await bootstrapLiveIdServers({
        targets: discoveredTargets,
        timeoutMs: Math.max(25000, Math.min(liveTimeoutMs, 60000)),
        signal: bootAc.signal,
        onCleanupReady: (hooks) => {
          liveCleanupHooks = hooks;
        },
      });
      endpoints = liveEnv.endpoints;
      targetsOverrides = liveEnv.targetsOverrides;
    } else if (hasExplicitEndpoints && !allPipelineOnly && Boolean(discoveredTargets.appsDir)) {
      const tmpBase = os.tmpdir().length <= 40 ? os.tmpdir() : '/tmp';
      explicitInputsDir = fs.mkdtempSync(path.join(tmpBase, 'id-e2e-inputs-'));
      const geminiAlt = opts.geminiAltAddr
        ? {
            ...opts.geminiAltAddr,
            ...(opts.geminiAltFingerprint ? { fingerprint: opts.geminiAltFingerprint } : {}),
          }
        : null;
      targetsOverrides = buildLiveTestInputArtifacts({
        targets: discoveredTargets,
        workDir: explicitInputsDir,
        geminiAlt,
      });
    }

    report = await runTests(selected, {
      repoRoot: opts.targetRepo,
      fleetRoot: opts.fleetRepo,
      baseRef: opts.baseRef,
      headRef: opts.headRef,
      branchName: opts.branchName,
      driveMode: opts.driveMode,
      drivePath: opts.drivePath,
      endpoints,
      targets: targetsOverrides,
      timeoutMs: liveTimeoutMs,
    });
  } finally {
    await cleanupAll();
    process.removeListener('SIGINT', onSignal);
    process.removeListener('SIGTERM', onSignal);
    process.removeListener('exit', cleanupAllSync);
  }

  const summary = formatHumanSummary(report);
  await emitOutput(report, summary, opts.jsonOut);

  const allPassed = report.summary.total > 0
    && report.summary.failed === 0
    && report.summary.errored === 0;
  process.exit(allPassed ? 0 : 1);
}

main().catch((err) => {
  process.stderr.write(`Fatal Harness Error: ${err?.stack || err?.message || String(err)}\n`);
  process.exit(2);
});
