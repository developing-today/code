// Tier 1 — Area 8: Machine vs ID/Roc App Platform Taxonomy (Issue #32083).
// Covers Row #28 (all 5 Issue #32083 acceptance criteria) in pure opaque-box Node ESM:
//   AC1: Distinct 3-category taxonomy (id-roc-platform / cartridge-machine / fixture-subset)
//        and #21467 conformance promotion gate; preserved layout, IDs, routes, and saves.
//   AC2: 18 fantasy-console/*.toml declarations + check_declarations.py positive/negative gate.
//   AC3: SystemRegistry, all 20 adapters anti-spoofing, Contract #2 cartridge-manifest,
//        Explorer profiles/listings/src/store/store.mjs/platform.mjs/system.mjs/cabinet.mjs.
//   AC4: Architecture, book, and SDK docs + existing #21467 conformance kit artifacts.
//   AC5: Preserved id.vm-save/v1 keys, /try/system/<id>/ routes, directory layout, and HTML landmarks.

import assert from "node:assert/strict";
import { copyFileSync, existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import { importRepoModule, oracleName, repoPath, runCli } from "../helpers/env.mjs";
import { ALL_20_SYSTEMS } from "../helpers/systems.mjs";

const EXPECTED_18_TOML_STEMS = Object.freeze([
  "chip8",
  "gb",
  "gba",
  "gbc",
  "glulx",
  "liko12",
  "lowres-nx",
  "makecode-arcade",
  "microw8",
  "nes",
  "pico8",
  "pyxel",
  "tic80",
  "uxn",
  "vircon32",
  "wasm4",
  "zmachine",
  "zzt",
]);

const EXPECTED_8_PROFILE_PLATFORMS = Object.freeze([
  "roc-gemini",
  "roc-gopher",
  "roc-html",
  "roc-ssh",
  "roc-stdio",
  "roc-telnet",
  "roc-world",
  "roc-world-pure",
]);

const EXPECTED_9_STORE_PLATFORMS = Object.freeze([
  ...EXPECTED_8_PROFILE_PLATFORMS,
  "web-wasm",
].sort());

const EXPECTED_2_CARTRIDGE_PREVIEWS = Object.freeze(["chip-8", "wasm-4"]);

const EXPECTED_5_FIXTURE_SUBSETS = Object.freeze([
  "flock-roc",
  "roc-egui",
  "roc-iced",
  "rust-world",
  "zig-sdk",
]);

const VALID_CONFORMANCE_21467 = Object.freeze({
  gate: "id-platform-conformance",
  issue: 21467,
  catalog: "id-core-v1",
  eligibleCount: 100,
  runnableCount: 51,
  exclusions: Object.freeze([{ reason: "desktop-native-only", count: 49 }]),
  evidenceRef: "issue #21467 platform_conformance_kit report",
});

/**
 * Execute python3 with strict isolation (-I) and bytecode suppression (-B + env)
 * so Tier 1 runs never write __pycache__/*.pyc into the repository/worktree.
 */
function runPythonIsolated(args, opts = {}) {
  return runCli("python3", ["-I", "-B", ...args], {
    ...opts,
    env: { ...process.env, ...(opts.env || {}), PYTHONDONTWRITEBYTECODE: "1" },
  });
}

function parseFantasyConsoleTomls() {
  const script = [
    "import json, pathlib, sys, tomllib",
    "d = pathlib.Path(sys.argv[1])",
    "out = {}",
    "for p in sorted(d.glob('*.toml')):",
    "    out[p.stem] = tomllib.loads(p.read_text('utf-8'))",
    "print(json.dumps(out))",
  ].join("\n");
  const res = runPythonIsolated(["-c", script, repoPath("pkgs/id/platforms/fantasy-console")]);
  assert.equal(res.status, 0, `Failed parsing fantasy-console/*.toml: ${res.stderr}`);
  return JSON.parse(res.stdout);
}

const JS_REGEX_PRECEDING_KEYWORDS = new Set([
  "return",
  "case",
  "throw",
  "delete",
  "void",
  "typeof",
  "yield",
  "await",
  "in",
  "instanceof",
  "new",
  "of",
  "do",
  "else",
  "export",
  "default",
]);

const JS_PAREN_REGEX_KEYWORDS = new Set(["if", "while", "for", "with"]);

/**
 * Minimal JavaScript lexical scanner that accurately distinguishes comments,
 * single/double-quoted strings, template literals (including nested `${...}`),
 * and regex literals vs division operators.
 */
function scanJsTokens(src) {
  const tokens = [];
  const len = src.length;
  let i = 0;
  let canStartRegex = true;
  let prevWasDot = false;
  let lastWord = "";
  const parenStack = [];
  const braceStack = [];

  const isWs = (ch) =>
    ch === " " ||
    ch === "\t" ||
    ch === "\r" ||
    ch === "\n" ||
    ch === "\f" ||
    ch === "\v" ||
    ch === "\u2028" ||
    ch === "\u2029" ||
    ch === "\ufeff" ||
    ch === "\u00a0";
  const isLineTerm = (ch) => ch === "\n" || ch === "\r" || ch === "\u2028" || ch === "\u2029";
  const isIdStart = (ch) => /[A-Za-z_$]/.test(ch);
  const isIdPart = (ch) => /[A-Za-z0-9_$]/.test(ch);

  const scanTemplateChunk = (startIdx) => {
    const openedWithBacktick = src[startIdx] === "`";
    let j = startIdx + 1;
    while (j < len) {
      const c = src[j];
      if (c === "\\") {
        j += 2;
        continue;
      }
      if (c === "`") {
        j += 1;
        tokens.push({
          type: openedWithBacktick ? "template_full" : "template_tail",
          text: src.slice(startIdx, j),
          start: startIdx,
          end: j,
        });
        i = j;
        canStartRegex = false;
        prevWasDot = false;
        lastWord = "";
        return;
      }
      if (c === "$" && j + 1 < len && src[j + 1] === "{") {
        j += 2;
        tokens.push({
          type: openedWithBacktick ? "template_head" : "template_mid",
          text: src.slice(startIdx, j),
          start: startIdx,
          end: j,
        });
        braceStack.push("template");
        i = j;
        canStartRegex = true;
        prevWasDot = false;
        lastWord = "";
        return;
      }
      j += 1;
    }
    tokens.push({
      type: openedWithBacktick ? "template_full" : "template_tail",
      text: src.slice(startIdx, len),
      start: startIdx,
      end: len,
    });
    i = len;
  };

  while (i < len) {
    const ch = src[i];
    const next = i + 1 < len ? src[i + 1] : "";

    if (isWs(ch)) {
      let j = i + 1;
      while (j < len && isWs(src[j])) j += 1;
      tokens.push({ type: "ws", text: src.slice(i, j), start: i, end: j });
      i = j;
      continue;
    }

    // Line comment: // ...
    if (ch === "/" && next === "/") {
      let j = i + 2;
      while (j < len && !isLineTerm(src[j])) j += 1;
      tokens.push({ type: "comment", kind: "line", text: src.slice(i, j), start: i, end: j });
      i = j;
      continue;
    }

    // Block comment: /* ... */
    if (ch === "/" && next === "*") {
      let j = i + 2;
      while (j < len) {
        if (src[j] === "*" && j + 1 < len && src[j + 1] === "/") {
          j += 2;
          break;
        }
        j += 1;
      }
      tokens.push({ type: "comment", kind: "block", text: src.slice(i, j), start: i, end: j });
      i = j;
      continue;
    }

    // Regex literal when `/` appears in expression-start position
    if (ch === "/" && canStartRegex) {
      let j = i + 1;
      let inClass = false;
      let closed = false;
      while (j < len) {
        const c = src[j];
        if (c === "\\") {
          j += 2;
          continue;
        }
        if (c === "[") {
          inClass = true;
        } else if (c === "]" && inClass) {
          inClass = false;
        } else if (c === "/" && !inClass) {
          j += 1;
          while (j < len && /[a-zA-Z]/.test(src[j])) j += 1;
          closed = true;
          break;
        } else if (isLineTerm(c)) {
          break;
        }
        j += 1;
      }
      if (closed) {
        tokens.push({ type: "regex", text: src.slice(i, j), start: i, end: j });
        i = j;
        canStartRegex = false;
        prevWasDot = false;
        lastWord = "";
        continue;
      }
    }

    // Single- or double-quoted string literal
    if (ch === "'" || ch === '"') {
      const quote = ch;
      let j = i + 1;
      while (j < len) {
        const c = src[j];
        if (c === "\\") {
          j += 2;
          continue;
        }
        if (c === quote) {
          j += 1;
          break;
        }
        j += 1;
      }
      tokens.push({ type: "string", text: src.slice(i, j), start: i, end: j });
      i = j;
      canStartRegex = false;
      prevWasDot = false;
      lastWord = "";
      continue;
    }

    // Template literal
    if (ch === "`") {
      scanTemplateChunk(i);
      continue;
    }

    // Closing brace: either resumes enclosing template literal or closes a block
    if (ch === "}") {
      const top = braceStack.pop();
      if (top === "template") {
        scanTemplateChunk(i);
      } else {
        tokens.push({ type: "punct", text: "}", start: i, end: i + 1 });
        i += 1;
        canStartRegex = true;
        prevWasDot = false;
        lastWord = "";
      }
      continue;
    }

    if (ch === "{") {
      braceStack.push("block");
      tokens.push({ type: "punct", text: "{", start: i, end: i + 1 });
      i += 1;
      canStartRegex = true;
      prevWasDot = false;
      lastWord = "";
      continue;
    }

    if (ch === "(") {
      parenStack.push(!prevWasDot && JS_PAREN_REGEX_KEYWORDS.has(lastWord));
      tokens.push({ type: "punct", text: "(", start: i, end: i + 1 });
      i += 1;
      canStartRegex = true;
      prevWasDot = false;
      lastWord = "";
      continue;
    }

    if (ch === ")") {
      tokens.push({ type: "punct", text: ")", start: i, end: i + 1 });
      i += 1;
      canStartRegex = Boolean(parenStack.pop());
      prevWasDot = false;
      lastWord = "";
      continue;
    }

    if (isIdStart(ch)) {
      let j = i + 1;
      while (j < len && isIdPart(src[j])) j += 1;
      const word = src.slice(i, j);
      tokens.push({ type: "ident", text: word, start: i, end: j });
      i = j;
      canStartRegex = !prevWasDot && JS_REGEX_PRECEDING_KEYWORDS.has(word);
      prevWasDot = false;
      lastWord = word;
      continue;
    }

    if (/[0-9]/.test(ch) || (ch === "." && /[0-9]/.test(next))) {
      let j = i + 1;
      while (j < len && /[0-9A-Za-z_.]/.test(src[j])) {
        if ((src[j] === "e" || src[j] === "E") && (src[j + 1] === "+" || src[j + 1] === "-")) {
          j += 2;
          continue;
        }
        j += 1;
      }
      tokens.push({ type: "number", text: src.slice(i, j), start: i, end: j });
      i = j;
      canStartRegex = false;
      prevWasDot = false;
      lastWord = "";
      continue;
    }

    if ((ch === "+" && next === "+") || (ch === "-" && next === "-")) {
      tokens.push({ type: "punct", text: ch + next, start: i, end: i + 2 });
      i += 2;
      canStartRegex = false;
      prevWasDot = false;
      lastWord = "";
      continue;
    }

    if (ch === ".") {
      if (src.slice(i, i + 3) === "...") {
        tokens.push({ type: "punct", text: "...", start: i, end: i + 3 });
        i += 3;
        canStartRegex = true;
        prevWasDot = false;
      } else {
        tokens.push({ type: "punct", text: ".", start: i, end: i + 1 });
        i += 1;
        canStartRegex = false;
        prevWasDot = true;
      }
      lastWord = "";
      continue;
    }

    tokens.push({ type: "punct", text: ch, start: i, end: i + 1 });
    i += 1;
    canStartRegex = ch !== "]";
    prevWasDot = false;
    lastWord = "";
  }

  return tokens;
}

/**
 * Strip `//` and `/* ... *\/` comments from JavaScript source while preserving
 * strings, template literals (with `${...}`), and regex literals.
 */
function stripJsComments(src) {
  const parts = [];
  for (const tok of scanJsTokens(src)) {
    if (tok.type === "comment") {
      if (tok.kind === "block") {
        parts.push(/[\r\n\u2028\u2029]/.test(tok.text) ? "\n" : " ");
      }
    } else {
      parts.push(tok.text);
    }
  }
  return parts.join("");
}

/**
 * Extract the balanced delimiter block (`{...}`, `(...)`, `[...]`) opened at the
 * final character of `headerRe` in active JS code (never matching inside strings,
 * templates, or regex literals).
 */
function extractBalancedBlock(code, headerRe, openChar, closeChar) {
  const tokens = scanJsTokens(code);
  const flags = headerRe.flags.includes("g") ? headerRe.flags : `${headerRe.flags}g`;
  const re = new RegExp(headerRe.source, flags);
  for (const match of code.matchAll(re)) {
    const headTok = tokens.find((t) => match.index >= t.start && match.index < t.end);
    if (
      !headTok ||
      headTok.type === "string" ||
      headTok.type === "regex" ||
      headTok.type.startsWith("template_")
    ) {
      continue;
    }
    const openOffset = match.index + match[0].length - 1;
    const startIdx = tokens.findIndex(
      (t) => t.start === openOffset && t.type === "punct" && t.text === openChar,
    );
    if (startIdx === -1) continue;
    let depth = 0;
    for (let k = startIdx; k < tokens.length; k += 1) {
      const t = tokens[k];
      if (t.type === "punct") {
        if (t.text === openChar) depth += 1;
        else if (t.text === closeChar) {
          depth -= 1;
          if (depth === 0) {
            return code.slice(openOffset, t.end);
          }
        }
      }
    }
  }
  return null;
}

// ============================================================================
// Test 1: 18 TOML Declarations + check_declarations.py + Negative #21467 Gate
// ============================================================================

test(
  oracleName(
    "ORA-TAX-32083",
    "18 fantasy-console TOML declarations pass check_declarations.py as cartridge-machine and enforce strict #21467 promotion gate",
  ),
  () => {
    const checkerPath = repoPath("pkgs/id/platforms/fantasy-console/check_declarations.py");

    // 1. Authoritative CLI execution.
    const cli = runPythonIsolated([checkerPath]);
    assert.equal(
      cli.status,
      0,
      `check_declarations.py failed (exit ${cli.status}):\nstdout: ${cli.stdout}\nstderr: ${cli.stderr}`,
    );
    assert.match(cli.stdout, /^CHECK_OK\b/);
    assert.ok(
      cli.stdout.includes("18 cartridge machine declarations"),
      `Expected '18 cartridge machine declarations' in stdout, got: ${cli.stdout}`,
    );
    for (const stem of EXPECTED_18_TOML_STEMS) {
      assert.ok(
        cli.stdout.includes(stem),
        `check_declarations.py stdout missing declaration stem '${stem}': ${cli.stdout}`,
      );
    }

    // 2. #3352 strict CLI argument contract refusal.
    const stray = runPythonIsolated([checkerPath, "--unexpected"]);
    assert.equal(stray.status, 2, `Expected exit 2 on stray arg, got ${stray.status}`);
    assert.match(stray.stderr, /usage:/i);

    // 3. Parse all 19 *.toml files = minimal-profile.toml + exact 18 cartridge-machine TOMLs.
    const parsed = parseFantasyConsoleTomls();
    const stems = Object.keys(parsed).sort();
    assert.equal(stems.length, 19, `Expected 19 *.toml files, found ${stems.length}: ${stems.join(", ")}`);
    assert.ok(Object.hasOwn(parsed, "minimal-profile"), "Missing minimal-profile.toml");
    assert.equal(parsed["minimal-profile"].format_version, 1);
    assert.equal(parsed["minimal-profile"].kind, "profile");

    const machineStems = stems.filter((s) => s !== "minimal-profile");
    assert.deepEqual(machineStems, [...EXPECTED_18_TOML_STEMS]);

    const allowedMachineTiers = new Set([
      "cartridge-runtime",
      "clean-room-subset",
      "homebrew-subset",
    ]);

    for (const stem of machineStems) {
      const decl = parsed[stem];
      assert.equal(decl.format_version, 1, `${stem}.toml: format_version must be 1`);
      assert.equal(decl.kind, "cartridge-machine", `${stem}.toml: kind must be 'cartridge-machine'`);
      assert.equal(decl.roc_app_platform, false, `${stem}.toml: roc_app_platform must be false`);
      assert.equal(
        decl.provenance,
        "host-attested-catalogue",
        `${stem}.toml: provenance must be 'host-attested-catalogue'`,
      );
      assert.equal(
        Object.hasOwn(decl, "conformance"),
        false,
        `${stem}.toml: cartridge-machine must not carry [conformance]`,
      );
      const compat = decl.compatibility;
      assert.ok(compat && typeof compat === "object", `${stem}.toml: missing [compatibility]`);
      assert.ok(
        typeof compat.upstream_name === "string" && compat.upstream_name.trim().length > 0,
        `${stem}.toml: compatibility.upstream_name must be non-empty`,
      );
      assert.ok(
        allowedMachineTiers.has(compat.tier),
        `${stem}.toml: unexpected compatibility.tier '${compat.tier}'`,
      );
      assert.ok(
        typeof compat.guest_format === "string" && compat.guest_format.trim().length > 0,
        `${stem}.toml: compatibility.guest_format must be non-empty`,
      );
      assert.ok(
        typeof compat.scope === "string" && compat.scope.trim().length > 0,
        `${stem}.toml: compatibility.scope must be non-empty`,
      );
    }

    for (const nonFixed of ["pyxel", "liko12", "lowres-nx"]) {
      assert.equal(
        parsed[nonFixed]?.components?.cartridge?.fixed_bytecode_vm,
        false,
        `${nonFixed}.toml must honestly declare components.cartridge.fixed_bytecode_vm = false`,
      );
    }

    // 4. Negative & positive #21467 promotion gate checks via ephemeral mkdtempSync copy.
    const tmpDir = mkdtempSync(path.join(os.tmpdir(), "e2e-32083-decls-"));
    try {
      const declRoot = repoPath("pkgs/id/platforms/fantasy-console");
      for (const file of ["wasm4.toml", "chip8.toml", "minimal-profile.toml"]) {
        copyFileSync(path.join(declRoot, file), path.join(tmpDir, file));
      }
      const baseWasm4 = readFileSync(path.join(declRoot, "wasm4.toml"), "utf8");
      const candidatePath = path.join(tmpDir, "candidate.toml");
      const baseCandidate = baseWasm4.replace('name = "wasm-4"', 'name = "promoted-candidate"');

      const invokeRunChecks = () => {
        const py = [
          "import importlib.util, json, pathlib, sys",
          "sys.dont_write_bytecode = True",
          "spec = importlib.util.spec_from_file_location('check_declarations', sys.argv[1])",
          "mod = importlib.util.module_from_spec(spec)",
          "spec.loader.exec_module(mod)",
          "names, errs = mod.run_checks(declarations_dir=pathlib.Path(sys.argv[2]), id_root=pathlib.Path(sys.argv[3]))",
          "print(json.dumps({'names': names, 'errs': errs}))",
        ].join("\n");
        const res = runPythonIsolated(["-c", py, checkerPath, tmpDir, repoPath("pkgs/id")]);
        assert.equal(res.status, 0, `run_checks harness failed: ${res.stderr}`);
        return JSON.parse(res.stdout);
      };

      // Case A: Legacy kind = "platform" rejected.
      writeFileSync(
        candidatePath,
        baseCandidate.replace(/^kind = "cartridge-machine"$/m, 'kind = "platform"'),
        "utf8",
      );
      const legacyRes = invokeRunChecks();
      assert.ok(
        legacyRes.errs.some((e) => /legacy kind 'platform' is rejected/i.test(e)),
        `Expected legacy kind='platform' rejection, got: ${JSON.stringify(legacyRes.errs)}`,
      );

      // Case B: roc-app-platform missing [conformance] rejected.
      const promotedHeader = baseCandidate
        .replace(/^kind = "cartridge-machine"$/m, 'kind = "roc-app-platform"')
        .replace(/^roc_app_platform = false$/m, "roc_app_platform = true")
        .replace(/^tier = "cartridge-runtime"$/m, 'tier = "id-roc-catalog"');
      writeFileSync(candidatePath, promotedHeader, "utf8");
      const missingConfRes = invokeRunChecks();
      assert.ok(
        missingConfRes.errs.some((e) => /requires a \[conformance\] table/i.test(e)),
        `Expected missing [conformance] rejection, got: ${JSON.stringify(missingConfRes.errs)}`,
      );

      // Case C: 50/100 tie (not strict majority) rejected.
      const tieConformance = [
        "",
        "[conformance]",
        'gate = "id-platform-conformance"',
        "issue = 21467",
        'catalog = "id-core-v1"',
        "eligible_count = 100",
        "runnable_count = 50",
        'evidence_ref = "issue #21467 platform_conformance_kit"',
        "",
        "[[conformance.exclusions]]",
        'reason = "desktop-native-only"',
        "count = 50",
        "",
      ].join("\n");
      writeFileSync(candidatePath, promotedHeader + tieConformance, "utf8");
      const tieRes = invokeRunChecks();
      assert.ok(
        tieRes.errs.some((e) => /strict catalog majority/i.test(e)),
        `Expected 50/100 tie rejection, got: ${JSON.stringify(tieRes.errs)}`,
      );

      // Case D: Placeholder evidence_ref ("TODO #21467") rejected.
      const placeholderConformance = [
        "",
        "[conformance]",
        'gate = "id-platform-conformance"',
        "issue = 21467",
        'catalog = "id-core-v1"',
        "eligible_count = 100",
        "runnable_count = 51",
        'evidence_ref = "TODO #21467"',
        "",
        "[[conformance.exclusions]]",
        'reason = "desktop-native-only"',
        "count = 49",
        "",
      ].join("\n");
      writeFileSync(candidatePath, promotedHeader + placeholderConformance, "utf8");
      const placeholderRes = invokeRunChecks();
      assert.ok(
        placeholderRes.errs.some((e) => /evidence_ref/i.test(e)),
        `Expected placeholder evidence_ref rejection, got: ${JSON.stringify(placeholderRes.errs)}`,
      );

      // Case E: Valid #21467 promotion (51/100, exclusions=49, tier=id-roc-catalog) accepted.
      const validConformance = placeholderConformance.replace(
        'evidence_ref = "TODO #21467"',
        'evidence_ref = "issue #21467 platform_conformance_kit"',
      );
      writeFileSync(candidatePath, promotedHeader + validConformance, "utf8");
      const validRes = invokeRunChecks();
      assert.deepEqual(
        validRes.errs,
        [],
        `Expected valid #21467 promotion to pass, got errors: ${JSON.stringify(validRes.errs)}`,
      );
    } finally {
      rmSync(tmpDir, { recursive: true, force: true });
    }
  },
);

// ============================================================================
// Test 2: All 20 defaultRegistry Systems + TOML Parity + Legacy Defaults
// ============================================================================

test(
  oracleName(
    "ORA-TAX-32083",
    "defaultRegistry classifies all 20 Epic #31813 systems as cartridge-machine aligned with TOMLs and preserves legacy defaults",
  ),
  async () => {
    const {
      ALLOWED_COMPATIBILITY_TIERS,
      ALLOWED_RUNTIME_KINDS,
      BUILTIN_SYSTEMS,
      RUNTIME_CLASSIFICATION_SCHEMA,
      defaultRegistry,
      validateSystemDescriptor,
    } = await importRepoModule("pkgs/id-explorer/platforms/system-registry.mjs");

    assert.equal(RUNTIME_CLASSIFICATION_SCHEMA, "id.runtime-classification/v1");
    assert.deepEqual([...ALLOWED_RUNTIME_KINDS], [
      "cartridge-machine",
      "fixture-subset",
      "id-roc-platform",
    ]);
    assert.deepEqual([...ALLOWED_COMPATIBILITY_TIERS], [
      "cartridge-runtime",
      "clean-room-subset",
      "homebrew-subset",
      "fixture-preview",
      "id-roc-catalog",
    ]);

    const systems = defaultRegistry.list();
    assert.deepEqual(
      systems.map((s) => s.systemId),
      [...ALL_20_SYSTEMS],
    );
    assert.equal(defaultRegistry.listByRuntimeKind("cartridge-machine").length, 20);
    assert.equal(defaultRegistry.listByRuntimeKind("id-roc-platform").length, 0);
    assert.equal(defaultRegistry.listByRuntimeKind("fixture-subset").length, 0);

    const parsedTomls = parseFantasyConsoleTomls();

    for (const sys of systems) {
      assert.equal(sys.runtimeKind, "cartridge-machine", `${sys.systemId}: runtimeKind`);
      assert.equal(sys.rocAppPlatform, false, `${sys.systemId}: rocAppPlatform`);
      assert.equal(
        sys.rocPlatformConformance,
        undefined,
        `${sys.systemId}: cartridge-machine must not carry rocPlatformConformance`,
      );
      assert.ok(sys.compatibility && typeof sys.compatibility === "object", `${sys.systemId}: compatibility`);
      assert.equal(Object.isFrozen(sys.compatibility), true, `${sys.systemId}: compatibility must be frozen`);
      assert.notEqual(
        sys.compatibility.tier,
        "id-roc-catalog",
        `${sys.systemId}: cartridge-machine must not use id-roc-catalog tier`,
      );
      assert.ok(
        ALLOWED_COMPATIBILITY_TIERS.includes(sys.compatibility.tier),
        `${sys.systemId}: invalid compatibility.tier '${sys.compatibility.tier}'`,
      );
      assert.ok(sys.compatibility.upstreamName.trim().length > 0);
      assert.ok(sys.compatibility.guestFormat.trim().length > 0);
      assert.ok(sys.compatibility.scope.trim().length > 0);
      assert.equal(sys.cabinetRoute, `/try/system/${sys.systemId}/`);
      assert.equal(existsSync(repoPath(sys.declarationPath)), true, `Missing ${sys.declarationPath}`);
      assert.equal(existsSync(repoPath(sys.adapterModule)), true, `Missing ${sys.adapterModule}`);

      // Cross-check exact TOML parity (superchip/xochip share chip8.toml).
      const tomlStem = path.basename(sys.declarationPath, ".toml");
      const toml = parsedTomls[tomlStem];
      assert.ok(toml, `${sys.systemId}: missing parsed TOML '${tomlStem}'`);
      assert.equal(
        toml.compatibility.tier,
        sys.compatibility.tier,
        `${sys.systemId}: registry compatibility.tier must match ${tomlStem}.toml`,
      );
      if (sys.systemId !== "superchip" && sys.systemId !== "xochip") {
        assert.equal(
          toml.compatibility.upstream_name,
          sys.compatibility.upstreamName,
          `${sys.systemId}: registry upstreamName must match ${tomlStem}.toml`,
        );
      }
    }

    // Backward-compatible legacy default: omitting runtimeKind and rocAppPlatform defaults safely.
    const legacyClone = structuredClone(BUILTIN_SYSTEMS[0]);
    delete legacyClone.runtimeKind;
    delete legacyClone.rocAppPlatform;
    const legacyRes = validateSystemDescriptor(legacyClone);
    assert.equal(legacyRes.ok, true, `Legacy descriptor without classification failed: ${legacyRes.reason}`);
    assert.equal(legacyRes.value.runtimeKind, "cartridge-machine");
    assert.equal(legacyRes.value.rocAppPlatform, false);
  },
);

// ============================================================================
// Test 3: #21467 Promotion Gate + All 20 Built-In Adapters Anti-Spoofing
// ============================================================================

test(
  oracleName(
    "ORA-TAX-32083",
    "SystemRegistry and all 20 built-in adapters enforce #21467 promotion gate and block forged id-roc-platform overrides",
  ),
  async () => {
    const {
      BUILTIN_SYSTEMS,
      createSystemRegistry,
      defaultRegistry,
      validateSystemDescriptor,
    } = await importRepoModule("pkgs/id-explorer/platforms/system-registry.mjs");
    const { assertAdapterContract } = await importRepoModule(
      "pkgs/id-explorer/platforms/adapter-contract.mjs",
    );

    const syntheticBase = {
      ...structuredClone(BUILTIN_SYSTEMS[0]),
      systemId: "roc-synthetic",
      profileId: "roc-synthetic-v1",
      runtimeId: "roc-synthetic",
      cabinetRoute: "/try/system/roc-synthetic/",
    };

    const invalidCases = [
      {
        label: "contradictory cartridge-machine + rocAppPlatform:true",
        desc: { ...structuredClone(syntheticBase), runtimeKind: "cartridge-machine", rocAppPlatform: true },
      },
      {
        label: "contradictory id-roc-platform + rocAppPlatform:false",
        desc: {
          ...structuredClone(syntheticBase),
          runtimeKind: "id-roc-platform",
          rocAppPlatform: false,
          compatibility: { ...syntheticBase.compatibility, tier: "id-roc-catalog" },
          rocPlatformConformance: structuredClone(VALID_CONFORMANCE_21467),
        },
      },
      {
        label: "non-platform carrying rocPlatformConformance",
        desc: {
          ...structuredClone(syntheticBase),
          runtimeKind: "cartridge-machine",
          rocAppPlatform: false,
          rocPlatformConformance: structuredClone(VALID_CONFORMANCE_21467),
        },
      },
      {
        label: "id-roc-platform missing rocPlatformConformance",
        desc: {
          ...structuredClone(syntheticBase),
          runtimeKind: "id-roc-platform",
          rocAppPlatform: true,
          compatibility: { ...syntheticBase.compatibility, tier: "id-roc-catalog" },
        },
      },
      {
        label: "50/100 tie (not strict majority)",
        desc: {
          ...structuredClone(syntheticBase),
          runtimeKind: "id-roc-platform",
          rocAppPlatform: true,
          compatibility: { ...syntheticBase.compatibility, tier: "id-roc-catalog" },
          rocPlatformConformance: {
            ...structuredClone(VALID_CONFORMANCE_21467),
            runnableCount: 50,
            exclusions: [{ reason: "desktop-native-only", count: 50 }],
          },
        },
      },
      {
        label: "wrong conformance gate name",
        desc: {
          ...structuredClone(syntheticBase),
          runtimeKind: "id-roc-platform",
          rocAppPlatform: true,
          compatibility: { ...syntheticBase.compatibility, tier: "id-roc-catalog" },
          rocPlatformConformance: {
            ...structuredClone(VALID_CONFORMANCE_21467),
            gate: "custom-gate",
          },
        },
      },
      {
        label: "wrong conformance issue number",
        desc: {
          ...structuredClone(syntheticBase),
          runtimeKind: "id-roc-platform",
          rocAppPlatform: true,
          compatibility: { ...syntheticBase.compatibility, tier: "id-roc-catalog" },
          rocPlatformConformance: {
            ...structuredClone(VALID_CONFORMANCE_21467),
            issue: 32083,
          },
        },
      },
      {
        label: "mismatched exclusion count sum",
        desc: {
          ...structuredClone(syntheticBase),
          runtimeKind: "id-roc-platform",
          rocAppPlatform: true,
          compatibility: { ...syntheticBase.compatibility, tier: "id-roc-catalog" },
          rocPlatformConformance: {
            ...structuredClone(VALID_CONFORMANCE_21467),
            exclusions: [{ reason: "desktop-native-only", count: 48 }],
          },
        },
      },
      {
        label: "placeholder evidenceRef 'TODO #21467'",
        desc: {
          ...structuredClone(syntheticBase),
          runtimeKind: "id-roc-platform",
          rocAppPlatform: true,
          compatibility: { ...syntheticBase.compatibility, tier: "id-roc-catalog" },
          rocPlatformConformance: {
            ...structuredClone(VALID_CONFORMANCE_21467),
            evidenceRef: "TODO #21467",
          },
        },
      },
      {
        label: "placeholder evidenceRef 'none'",
        desc: {
          ...structuredClone(syntheticBase),
          runtimeKind: "id-roc-platform",
          rocAppPlatform: true,
          compatibility: { ...syntheticBase.compatibility, tier: "id-roc-catalog" },
          rocPlatformConformance: {
            ...structuredClone(VALID_CONFORMANCE_21467),
            evidenceRef: "none",
          },
        },
      },
      {
        label: "id-roc-platform with non-catalog tier",
        desc: {
          ...structuredClone(syntheticBase),
          runtimeKind: "id-roc-platform",
          rocAppPlatform: true,
          compatibility: { ...syntheticBase.compatibility, tier: "cartridge-runtime" },
          rocPlatformConformance: structuredClone(VALID_CONFORMANCE_21467),
        },
      },
      {
        label: "cartridge-machine claiming id-roc-catalog tier",
        desc: {
          ...structuredClone(syntheticBase),
          runtimeKind: "cartridge-machine",
          rocAppPlatform: false,
          compatibility: { ...syntheticBase.compatibility, tier: "id-roc-catalog" },
        },
      },
      {
        label: "fixture-subset claiming id-roc-catalog tier",
        desc: {
          ...structuredClone(syntheticBase),
          runtimeKind: "fixture-subset",
          rocAppPlatform: false,
          compatibility: { ...syntheticBase.compatibility, tier: "id-roc-catalog" },
        },
      },
    ];

    for (const tc of invalidCases) {
      const res = validateSystemDescriptor(tc.desc);
      assert.equal(res.ok, false, `Expected rejection for ${tc.label}`);
    }

    // createSystemRegistry throws on forged descriptor without conformance.
    const forgedNoConf = {
      ...structuredClone(syntheticBase),
      runtimeKind: "id-roc-platform",
      rocAppPlatform: true,
      compatibility: { ...syntheticBase.compatibility, tier: "id-roc-catalog" },
    };
    assert.throws(() => createSystemRegistry([forgedNoConf]), /Invalid system descriptor/i);

    // Valid synthetic id-roc-platform with #21467 conformance succeeds.
    const validSyntheticPlatform = {
      ...structuredClone(syntheticBase),
      runtimeKind: "id-roc-platform",
      rocAppPlatform: true,
      compatibility: { ...syntheticBase.compatibility, tier: "id-roc-catalog" },
      rocPlatformConformance: structuredClone(VALID_CONFORMANCE_21467),
    };
    const validReg = createSystemRegistry([validSyntheticPlatform]);
    assert.equal(validReg.listByRuntimeKind("id-roc-platform").length, 1);
    assert.equal(validReg.get("roc-synthetic").rocAppPlatform, true);

    // All 20 built-in adapters pass Contract #3 as cartridge-machine and refuse promotion overrides.
    for (const sys of defaultRegistry.list()) {
      const mod = await importRepoModule(sys.adapterModule);
      assert.equal(typeof mod.createAdapter, "function", `${sys.systemId}: missing createAdapter`);

      const adapter = mod.createAdapter(sys);
      const desc = assertAdapterContract(adapter);
      assert.equal(desc.runtimeKind, "cartridge-machine", `${sys.systemId}: adapter runtimeKind`);
      assert.equal(desc.rocAppPlatform, false, `${sys.systemId}: adapter rocAppPlatform`);
      assert.equal(desc.profileId, sys.profileId, `${sys.systemId}: adapter profileId`);
      assert.ok(desc.compatibility, `${sys.systemId}: adapter compatibility`);

      // Even WITH valid #21467 conformance metadata, built-in cartridge machines refuse promotion.
      const forged = {
        ...structuredClone(sys),
        runtimeKind: "id-roc-platform",
        rocAppPlatform: true,
        compatibility: { ...sys.compatibility, tier: "id-roc-catalog" },
        rocPlatformConformance: structuredClone(VALID_CONFORMANCE_21467),
      };
      assert.throws(
        () => mod.createAdapter(forged),
        /cannot be promoted to id-roc-platform/i,
        `${sys.systemId}: createAdapter(forged) must reject promotion`,
      );
      assert.throws(
        () => mod.createAdapter({ descriptor: forged }),
        /cannot be promoted to id-roc-platform/i,
        `${sys.systemId}: createAdapter({ descriptor: forged }) must reject promotion`,
      );
    }
  },
);

// ============================================================================
// Test 4: Contract #2 cartridge-manifest Backward Compatibility & #32083 Fields
// ============================================================================

test(
  oracleName(
    "ORA-TAX-32083",
    "cartridge-manifest Contract #2 preserves 17 legacy required keys, validates optional #32083 fields, and rejects id-roc-platform claims",
  ),
  async () => {
    const {
      CARTRIDGE_MANIFEST_SCHEMA,
      OPTIONAL_KEYS,
      validateCartridgeManifest,
    } = await importRepoModule("pkgs/id-explorer/platforms/cartridge-manifest.mjs");
    const { BUILTIN_SYSTEMS, defaultRegistry, validateSystemDescriptor } = await importRepoModule(
      "pkgs/id-explorer/platforms/system-registry.mjs",
    );

    const schema = JSON.parse(
      readFileSync(repoPath("pkgs/id-explorer/platforms/cartridge-manifest.schema.json"), "utf8"),
    );
    assert.equal(CARTRIDGE_MANIFEST_SCHEMA, "id.cartridge-manifest/v1");
    assert.equal(schema.additionalProperties, false);
    assert.equal(schema.required.length, 17);
    assert.deepEqual([...OPTIONAL_KEYS], ["runtimeKind", "rocAppPlatform", "compatibilityScope"]);
    assert.deepEqual(schema.properties.runtimeKind.enum, ["cartridge-machine", "fixture-subset"]);
    assert.equal(schema.properties.rocAppPlatform.const, false);
    assert.equal(schema.properties.compatibilityScope.pattern, "\\S");

    const wasm4Sys = defaultRegistry.get("wasm4");
    const fixtures = JSON.parse(
      readFileSync(repoPath("pkgs/id-explorer/platforms/fixtures/wasm4/manifest.json"), "utf8"),
    );
    assert.ok(Array.isArray(fixtures) && fixtures.length >= 1);
    const legacyEntry = structuredClone(fixtures[0]);
    assert.equal(Object.keys(legacyEntry).length, 17);

    // 1. Existing 17-key manifest validates cleanly without optional keys.
    const legacyRes = validateCartridgeManifest(legacyEntry, wasm4Sys);
    assert.equal(legacyRes.ok, true, `Legacy 17-key manifest failed: ${legacyRes.reason}`);
    assert.equal(Object.hasOwn(legacyRes.value, "runtimeKind"), false);

    // 2. Entry with valid optional #32083 fields validates cleanly.
    const annotatedEntry = {
      ...legacyEntry,
      runtimeKind: "cartridge-machine",
      rocAppPlatform: false,
      compatibilityScope: "WASM-4 cart ABI only; not an ID/Roc app platform.",
    };
    const annotatedRes = validateCartridgeManifest(annotatedEntry, wasm4Sys);
    assert.equal(annotatedRes.ok, true, `Annotated manifest failed: ${annotatedRes.reason}`);
    assert.equal(annotatedRes.value.runtimeKind, "cartridge-machine");
    assert.equal(annotatedRes.value.rocAppPlatform, false);

    // 3. Rejects invalid optional classification fields.
    assert.equal(
      validateCartridgeManifest({ ...legacyEntry, runtimeKind: "id-roc-platform" }, wasm4Sys).ok,
      false,
      "Manifest must reject runtimeKind='id-roc-platform'",
    );
    assert.equal(
      validateCartridgeManifest({ ...legacyEntry, rocAppPlatform: true }, wasm4Sys).ok,
      false,
      "Manifest must reject rocAppPlatform=true",
    );
    assert.equal(
      validateCartridgeManifest({ ...legacyEntry, runtimeKind: "fixture-subset" }, wasm4Sys).ok,
      false,
      "Manifest must reject mismatched runtimeKind='fixture-subset' against cartridge-machine wasm4",
    );
    assert.equal(
      validateCartridgeManifest({ ...legacyEntry, compatibilityScope: "   \t\n " }, wasm4Sys).ok,
      false,
      "Manifest must reject whitespace-only compatibilityScope",
    );

    // 4. Rejects targeting a synthetic id-roc-platform descriptor even with a legacy 17-key manifest.
    const syntheticPlatformRes = validateSystemDescriptor({
      ...structuredClone(BUILTIN_SYSTEMS[0]),
      systemId: "wasm4",
      runtimeKind: "id-roc-platform",
      rocAppPlatform: true,
      compatibility: { ...BUILTIN_SYSTEMS[0].compatibility, tier: "id-roc-catalog" },
      rocPlatformConformance: structuredClone(VALID_CONFORMANCE_21467),
    });
    assert.equal(syntheticPlatformRes.ok, true);
    assert.equal(
      validateCartridgeManifest(legacyEntry, syntheticPlatformRes.value).ok,
      false,
      "Cartridge manifest must refuse targeting an id-roc-platform descriptor",
    );
  },
);

// ============================================================================
// Test 5: Explorer profiles.mjs & listings.mjs Clean 3-Way Partition
// ============================================================================

test(
  oracleName(
    "ORA-TAX-32083",
    "Explorer profiles.mjs and listings.mjs cleanly partition 8 ID/Roc platforms, 2 cartridge machines, and 5 fixture subsets",
  ),
  async () => {
    const { profiles } = await importRepoModule("pkgs/id-explorer/platforms/profiles.mjs");
    const { platforms: listings } = await importRepoModule("pkgs/id-explorer/platforms/listings.mjs");

    assert.equal(profiles.length, 15, `Expected 15 profiles, got ${profiles.length}`);
    assert.equal(listings.length, 15, `Expected 15 listings, got ${listings.length}`);
    assert.deepEqual(
      profiles.map((p) => p.id).sort(),
      listings.map((l) => l.id).sort(),
      "profiles.mjs and listings.mjs must have 1:1 ID parity",
    );

    const listingById = new Map(listings.map((l) => [l.id, l]));

    const genuinePlatforms = profiles.filter((p) => p.kind === "platform");
    const cartridgeMachines = profiles.filter((p) => p.kind === "cartridge-machine");
    const fixtureSubsets = profiles.filter((p) => p.kind === "fixture-subset");

    assert.equal(
      genuinePlatforms.length + cartridgeMachines.length + fixtureSubsets.length,
      15,
      "Every profile entry must fall into one of the 3 taxonomy buckets",
    );
    assert.deepEqual(
      genuinePlatforms.map((p) => p.id).sort(),
      [...EXPECTED_8_PROFILE_PLATFORMS],
    );
    assert.deepEqual(
      cartridgeMachines.map((p) => p.id).sort(),
      [...EXPECTED_2_CARTRIDGE_PREVIEWS],
    );
    assert.deepEqual(
      fixtureSubsets.map((p) => p.id).sort(),
      [...EXPECTED_5_FIXTURE_SUBSETS],
    );

    for (const p of genuinePlatforms) {
      const l = listingById.get(p.id);
      assert.equal(p.runtimeKind, "id-roc-platform");
      assert.equal(p.rocAppPlatform, true);
      assert.equal(p.compatibilityTier, "id-roc-catalog");
      assert.equal(l.kind, "platform");
      assert.equal(l.runtimeKind, "id-roc-platform");
      assert.equal(l.rocAppPlatform, true);
      assert.equal(l.compatibilityTier, "id-roc-catalog");
      assert.equal(l.primaryGenre, "platform");
      assert.equal(l.genres.includes("platform"), true);
      assert.equal(l.machineTarget, undefined);
    }

    const expectedRoutes = { "chip-8": "/try/system/chip8/", "wasm-4": "/try/system/wasm4/" };
    const expectedTargets = { "chip-8": "CHIP-8", "wasm-4": "WASM-4" };
    for (const p of cartridgeMachines) {
      const l = listingById.get(p.id);
      assert.equal(p.runtimeKind, "cartridge-machine");
      assert.equal(p.rocAppPlatform, false);
      assert.equal(p.consoleRoute, expectedRoutes[p.id]);
      assert.equal(l.kind, "cartridge-machine");
      assert.equal(l.runtimeKind, "cartridge-machine");
      assert.equal(l.rocAppPlatform, false);
      assert.equal(l.consoleRoute, expectedRoutes[p.id]);
      assert.notEqual(l.primaryGenre, "platform");
      assert.equal(l.genres.includes("platform"), false);
      assert.deepEqual(l.platforms, ["Web"]);
      assert.equal(l.machineTarget, expectedTargets[p.id]);

      // Zero generic "Browser platform" or "Platform preview(s)" wording on cartridge machine entries.
      const serialized = JSON.stringify({ profile: p, listing: l });
      assert.equal(/Browser platform/i.test(serialized), false, `${p.id} must not claim 'Browser platform'`);
      assert.equal(/Platform previews?\b/i.test(serialized), false, `${p.id} must not claim 'Platform preview(s)'`);
    }

    const expectedPreviewRoles = {
      "rust-world": "guest-sdk",
      "zig-sdk": "guest-sdk",
      "roc-egui": "desktop-preview",
      "roc-iced": "desktop-preview",
      "flock-roc": undefined,
    };
    for (const p of fixtureSubsets) {
      const l = listingById.get(p.id);
      assert.equal(p.runtimeKind, "fixture-subset");
      assert.equal(p.rocAppPlatform, false);
      assert.equal(p.compatibilityTier, "fixture-preview");
      assert.equal(p.previewRole, expectedPreviewRoles[p.id]);
      assert.equal(l.kind, "fixture-subset");
      assert.equal(l.runtimeKind, "fixture-subset");
      assert.equal(l.rocAppPlatform, false);
      assert.equal(l.compatibilityTier, "fixture-preview");
      assert.equal(l.previewRole, expectedPreviewRoles[p.id]);
      assert.notEqual(l.primaryGenre, "platform");
      assert.equal(l.genres.includes("platform"), false);
      assert.deepEqual(l.platforms, ["Web"]);
      assert.ok(typeof l.machineTarget === "string" && l.machineTarget.length > 0);

      // Zero generic "Browser platform" or "Platform preview(s)" wording on fixture-subset entries.
      const serialized = JSON.stringify({ profile: p, listing: l });
      assert.equal(/Browser platform/i.test(serialized), false, `${p.id} must not claim 'Browser platform'`);
      assert.equal(/Platform previews?\b/i.test(serialized), false, `${p.id} must not claim 'Platform preview(s)'`);
    }
  },
);

// ============================================================================
// Test 6: Launchpad src/store.mjs, store/store.mjs & platform.mjs Labels,
//         system/system.mjs Badges & super/cabinet.mjs Helpers
// ============================================================================

test(
  oracleName(
    "ORA-TAX-32083",
    "Launchpad discoverCatalog, Store/Platform UI labels, system.mjs badges, and super/cabinet.mjs enforce #32083 honesty",
  ),
  async () => {
    const { discoverCatalog } = await importRepoModule("pkgs/id-explorer/src/store.mjs");
    const { formatRuntimeClassification } = await importRepoModule("pkgs/id-explorer/system/system.mjs");
    const { cabinetURL, genreScreenMotif, resolvePrimaryGenre } = await importRepoModule(
      "pkgs/id-explorer/super/cabinet.mjs",
    );
    const { defaultRegistry } = await importRepoModule(
      "pkgs/id-explorer/platforms/system-registry.mjs",
    );

    // 1. Canonical catalog discovery (src/store.mjs).
    const catalog = discoverCatalog({ includeFixtures: false });
    assert.ok(Array.isArray(catalog.apps) && catalog.apps.length > 0);

    const storePlatforms = catalog.apps.filter(
      (a) => a.kind === "platform" || a.rocAppPlatform === true,
    );
    const storeMachines = catalog.apps.filter((a) => a.kind === "cartridge-machine");
    const storeFixtures = catalog.apps.filter((a) => a.kind === "fixture-subset");

    assert.deepEqual(
      storePlatforms.map((a) => a.id).sort(),
      [...EXPECTED_9_STORE_PLATFORMS],
    );
    for (const p of storePlatforms) {
      assert.equal(p.kind, "platform");
      assert.equal(p.runtimeKind, "id-roc-platform");
      assert.equal(p.rocAppPlatform, true);
      assert.equal(p.primaryGenre, "platform");
    }

    assert.deepEqual(
      storeMachines.map((a) => a.id).sort(),
      [...EXPECTED_2_CARTRIDGE_PREVIEWS],
    );
    for (const m of storeMachines) {
      assert.equal(m.runtimeKind, "cartridge-machine");
      assert.equal(m.rocAppPlatform, false);
      assert.equal(m.leaderboardSupport?.eligible, false);
      assert.equal(m.leaderboardSupport?.reason, "cartridge_machine");
      assert.equal(m.hosts?.world?.status, "unsupported");
      assert.notEqual(m.primaryGenre, "platform");
    }

    assert.deepEqual(
      storeFixtures.map((a) => a.id).sort(),
      [...EXPECTED_5_FIXTURE_SUBSETS],
    );
    for (const f of storeFixtures) {
      assert.equal(f.runtimeKind, "fixture-subset");
      assert.equal(f.rocAppPlatform, false);
      assert.equal(f.leaderboardSupport?.eligible, false);
      assert.equal(f.leaderboardSupport?.reason, "fixture_subset");
      assert.notEqual(f.primaryGenre, "platform");
    }

    // 2. DOM-coupled shell files (read via repoPath; not imported directly in bare Node):
    //    Scan comment-stripped active code with balanced-block, whitespace-tolerant,
    //    anti-shadowing structural checks so comment spoofing, `||` injection, and
    //    earlier-branch shadowing fail while benign formatting/comments pass.
    const storeUiSrc = readFileSync(repoPath("pkgs/id-explorer/store/store.mjs"), "utf8");
    const storeCode = stripJsComments(storeUiSrc);

    // 2a. category(x): exact non-shadowed 3-way classification for built-in non-app kinds.
    const categoryBody = extractBalancedBlock(
      storeCode,
      /\bfunction\s+category\s*\(\s*x\s*\)\s*\{/,
      "{",
      "}",
    );
    assert.ok(categoryBody, "store/store.mjs must define function category(x)");
    assert.match(
      categoryBody,
      /\bif\s*\(\s*x\.kind\s*===\s*["']platform["']\s*\)\s*(?:\{\s*)?return\s+["']Platforms["']\s*;/,
      "category(x) must map strictly x.kind === 'platform' to 'Platforms'",
    );
    assert.match(
      categoryBody,
      /\bif\s*\(\s*x\.kind\s*===\s*["']cartridge-machine["']\s*\)\s*(?:\{\s*)?return\s+["']Cartridge machines["']\s*;/,
      "category(x) must map x.kind === 'cartridge-machine' to 'Cartridge machines'",
    );
    assert.match(
      categoryBody,
      /\bif\s*\(\s*x\.kind\s*===\s*["']fixture-subset["']\s*\)\s*(?:\{\s*)?return\s+["']Examples & Fixtures["']\s*;/,
      "category(x) must map x.kind === 'fixture-subset' to 'Examples & Fixtures'",
    );
    assert.equal(
      (categoryBody.match(/\breturn\s+["']Platforms["']/g) || []).length,
      1,
      "category(x) must return 'Platforms' strictly once (only for x.kind === 'platform')",
    );

    // 2b. Tab routing inside data.listings.filter(...): 'platform' tab strictly matches
    //     x.kind === 'platform' (no `||` disjunct or second tab === 'platform' arm), and
    //     'machine' tab matches x.kind === 'cartridge-machine'.
    const filterCall = extractBalancedBlock(
      storeCode,
      /\bvisible\s*=\s*data\.listings\.filter\s*\(/,
      "(",
      ")",
    );
    assert.ok(filterCall, "store/store.mjs must filter data.listings by active tab");
    assert.match(
      filterCall,
      /\(\s*tab\s*===\s*["']platform["']\s*&&\s*x\.kind\s*===\s*["']platform["']\s*\)/,
      "store/store.mjs must scope 'platform' tab strictly to x.kind === 'platform'",
    );
    assert.match(
      filterCall,
      /\(\s*tab\s*===\s*["']machine["']\s*&&\s*x\.kind\s*===\s*["']cartridge-machine["']\s*\)/,
      "store/store.mjs must filter cartridge-machine under dedicated 'machine' tab",
    );
    assert.equal(
      (filterCall.match(/\btab\s*===?\s*["']platform["']/g) || []).length,
      1,
      "store/store.mjs tab filter must have strictly one tab === 'platform' clause (no duplicate disjuncts)",
    );
    assert.equal(
      (filterCall.match(/["']cartridge-machine["']/g) || []).length,
      1,
      "store/store.mjs tab filter must reference 'cartridge-machine' strictly inside the 'machine' tab arm",
    );
    assert.equal(
      (filterCall.match(/["']fixture-subset["']/g) || []).length,
      0,
      "store/store.mjs tab filter must not route 'fixture-subset' into 'platform' tab",
    );

    // 2c. Availability filter rows: '@example' strictly filters x.kind === 'platform',
    //     and '@machine' strictly filters x.kind === 'cartridge-machine'.
    const availabilityBlock = extractBalancedBlock(
      storeCode,
      /\bconst\s+availability\s*=\s*\[/,
      "[",
      "]",
    );
    assert.ok(availabilityBlock, "store/store.mjs must declare const availability = [...]");
    assert.match(
      availabilityBlock,
      /\[\s*["']Platform previews["']\s*,\s*["']@example["']\s*,\s*\(?\s*x\s*\)?\s*=>\s*x\.namespace\s*===\s*["']id["']\s*&&\s*x\.kind\s*===\s*["']platform["']\s*,?\s*\]/,
      "store/store.mjs '@example' ('Platform previews') filter must strictly require x.namespace === 'id' && x.kind === 'platform'",
    );
    assert.match(
      availabilityBlock,
      /\[\s*["']Cartridge machines["']\s*,\s*["']@machine["']\s*,\s*\(?\s*x\s*\)?\s*=>\s*x\.namespace\s*===\s*["']id["']\s*&&\s*x\.kind\s*===\s*["']cartridge-machine["']\s*,?\s*\]/,
      "store/store.mjs must expose dedicated '@machine' filter for cartridge-machine entries",
    );
    assert.equal(
      (availabilityBlock.match(/["']Platform previews["']/g) || []).length,
      1,
      "availability array must declare 'Platform previews' strictly once",
    );
    assert.equal(
      (availabilityBlock.match(/["']@example["']/g) || []).length,
      1,
      "availability array must declare '@example' strictly once",
    );
    assert.equal(
      (availabilityBlock.match(/["']@machine["']/g) || []).length,
      1,
      "availability array must declare '@machine' strictly once",
    );

    // 2d. Card badge ternary inside #cards render: exact contiguous order from namespace check
    //     through all 3 kinds so shadowing or `||` injection is impossible.
    const cardsMapBody = extractBalancedBlock(
      storeCode,
      /\$\(\s*["']#cards["']\s*\)\s*\.replaceChildren\s*\(\s*\.\.\.\s*visible\.map\s*\(\s*\(?\s*x\s*\)?\s*=>\s*\{/,
      "{",
      "}",
    );
    assert.ok(cardsMapBody, "store/store.mjs must render #cards via visible.map");
    assert.match(
      cardsMapBody,
      /\bconst\s+caption\s*=\s*x\.namespace\s*!==\s*["']id["']\s*\?\s*\(?\s*x\.launch\s*\?\s*["']Publisher site["']\s*:\s*["']Download only["']\s*\)?\s*:\s*x\.kind\s*===\s*["']platform["']\s*\?\s*["']Browser platform["']\s*:\s*x\.kind\s*===\s*["']cartridge-machine["']\s*\?\s*["']Cartridge machine["']\s*:\s*x\.kind\s*===\s*["']fixture-subset["']\s*\?\s*["']Fixture preview["']\s*:\s*category\s*\(\s*x\s*\)\s*;/,
      "store/store.mjs card caption ternary must strictly separate platform / cartridge-machine / fixture-subset badges without shadowing",
    );
    assert.equal(
      (cardsMapBody.match(/Browser platform/gi) || []).length,
      1,
      "store/store.mjs card renderer must emit 'Browser platform' strictly once (for x.kind === 'platform')",
    );

    // 2e. launchGuide(x): strict bindings, contiguous edition ternary, and #21467 non-platform disclosure.
    const launchGuideBody = extractBalancedBlock(
      storeCode,
      /\bfunction\s+launchGuide\s*\(\s*x\s*\)\s*\{/,
      "{",
      "}",
    );
    assert.ok(launchGuideBody, "store/store.mjs must define function launchGuide(x)");
    assert.match(
      launchGuideBody,
      /\bconst\s+builtIn\s*=\s*x\.namespace\s*===\s*["']id["']\s*;/,
      "launchGuide(x) must scope builtIn to x.namespace === 'id'",
    );
    assert.match(
      launchGuideBody,
      /\bconst\s+presenter\s*=\s*builtIn\s*&&\s*x\.kind\s*===\s*["']platform["']\s*;/,
      "launchGuide(x) must scope presenter strictly to builtIn && x.kind === 'platform'",
    );
    assert.match(
      launchGuideBody,
      /\bconst\s+cartridgeMachine\s*=\s*builtIn\s*&&\s*x\.kind\s*===\s*["']cartridge-machine["']\s*;/,
      "launchGuide(x) must scope cartridgeMachine strictly to builtIn && x.kind === 'cartridge-machine'",
    );
    assert.match(
      launchGuideBody,
      /\bconst\s+fixturePreview\s*=\s*builtIn\s*&&\s*x\.kind\s*===\s*["']fixture-subset["']\s*;/,
      "launchGuide(x) must scope fixturePreview strictly to builtIn && x.kind === 'fixture-subset'",
    );
    assert.match(
      launchGuideBody,
      /\bconst\s+edition\s*=\s*!builtIn\s*\?\s*\(?\s*x\.launch\s*\?\s*["']Publisher website["']\s*:\s*["']Download only["']\s*\)?\s*:\s*presenter\s*\?\s*["']Browser platform["']\s*:\s*cartridgeMachine\s*\?\s*["']Cartridge machine runtime["']\s*:\s*fixturePreview\s*\?\s*["']Fixture preview["']\s*:\s*["']Runs in this browser["']\s*;/,
      "launchGuide(x) edition ternary must strictly separate Browser platform, Cartridge machine runtime, and Fixture preview without shadowing",
    );
    assert.equal(
      (launchGuideBody.match(/Browser platform/gi) || []).length,
      1,
      "launchGuide(x) must emit 'Browser platform' strictly once (for presenter)",
    );
    const nonPlatformGuideBlock = extractBalancedBlock(
      launchGuideBody,
      /\bif\s*\(\s*cartridgeMachine\s*\|\|\s*fixturePreview\s*\)\s*\{/,
      "{",
      "}",
    );
    assert.ok(
      nonPlatformGuideBlock,
      "launchGuide(x) must guard non-platform disclosures under if (cartridgeMachine || fixturePreview)",
    );
    assert.match(
      nonPlatformGuideBlock,
      /panel\.append\s*\(\s*el\s*\(\s*["']p["']\s*,\s*["']Not an ID\/Roc app platform \(promotion requires #21467 conformance\)\.["']\s*\)\s*\)\s*;/,
      "launchGuide(x) must emit active #21467 non-platform disclosure for cartridge machines and fixture previews",
    );

    // 2f. Compatibility / detail metadata table for cartridge machines and fixture previews.
    const compatGuardBlock = extractBalancedBlock(
      storeCode,
      /\bif\s*\(\s*x\.namespace\s*===\s*["']id["']\s*&&\s*\(\s*x\.kind\s*===\s*["']cartridge-machine["']\s*\|\|\s*x\.kind\s*===\s*["']fixture-subset["']\s*\)\s*\)\s*\{/,
      "{",
      "}",
    );
    assert.ok(
      compatGuardBlock,
      "store/store.mjs must populate Compatibility classification rows for cartridge-machine and fixture-subset entries",
    );
    assert.match(
      compatGuardBlock,
      /compatRows\.unshift\s*\(/,
      "store/store.mjs must unshift classification rows onto compatRows",
    );
    assert.match(
      compatGuardBlock,
      /\[\s*["']Classification["']\s*,\s*x\.kind\s*===\s*["']cartridge-machine["']\s*\?\s*["']Cartridge machine runtime["']\s*:\s*["']Fixture \/ SDK preview["']\s*,?\s*\]/,
      "store/store.mjs Compatibility table must classify cartridge-machine vs fixture-subset honestly",
    );
    assert.match(
      compatGuardBlock,
      /\[\s*["']ID\/Roc app platform["']\s*,\s*["']No \(requires #21467 conformance\)["']\s*,?\s*\]/,
      "store/store.mjs Compatibility table must state 'No (requires #21467 conformance)' for ID/Roc app platform",
    );
    assert.equal(
      /Browser platform/i.test(compatGuardBlock),
      false,
      "store/store.mjs Compatibility classification block must never label non-platforms as 'Browser platform'",
    );

    // 2g. platforms/platform.mjs: comment-stripped active code checks.
    const platformUiSrc = readFileSync(repoPath("pkgs/id-explorer/platforms/platform.mjs"), "utf8");
    const platformCode = stripJsComments(platformUiSrc);
    assert.equal(
      /Browser platform/i.test(platformCode),
      false,
      "platforms/platform.mjs active code must not emit generic 'Browser platform' labels",
    );
    assert.equal(
      /Platform previews?\b/i.test(platformCode),
      false,
      "platforms/platform.mjs active code must not emit generic 'Platform preview(s)' labels",
    );
    const platformMainBody = extractBalancedBlock(
      platformCode,
      /\basync\s+function\s+main\s*\(\s*\)\s*\{/,
      "{",
      "}",
    );
    assert.ok(platformMainBody, "platforms/platform.mjs must define async function main()");
    assert.match(
      platformMainBody,
      /\bconst\s+isRocPlatform\s*=\s*profile\.kind\s*===\s*["']platform["']\s*&&\s*profile\.rocAppPlatform\s*===\s*true\s*;/,
      "platforms/platform.mjs must require profile.kind === 'platform' && profile.rocAppPlatform === true for isRocPlatform",
    );
    assert.match(
      platformMainBody,
      /\bconst\s+isCartridgeMachine\s*=\s*profile\.kind\s*===\s*["']cartridge-machine["']\s*;/,
      "platforms/platform.mjs must identify cartridge machines via profile.kind === 'cartridge-machine'",
    );
    assert.ok(
      platformMainBody.includes("Cartridge machine preview"),
      "platforms/platform.mjs active code must distinguish cartridge machine previews",
    );
    assert.ok(
      platformMainBody.includes("Fixture preview"),
      "platforms/platform.mjs active code must distinguish fixture previews",
    );
    assert.ok(
      (
        platformMainBody.match(
          /Not an ID\/Roc app platform \(promotion requires #21467 conformance\)\./g,
        ) || []
      ).length >= 2,
      "platforms/platform.mjs active code must state the #21467 conformance boundary for both cartridge machines and fixture previews",
    );

    // 3. system/system.mjs formatRuntimeClassification across all 20 systems.
    for (const sys of defaultRegistry.list()) {
      const info = formatRuntimeClassification(sys);
      assert.equal(info.runtimeKind, "cartridge-machine");
      assert.equal(info.rocAppPlatform, false);
      assert.equal(info.tier, sys.compatibility.tier);
      assert.match(info.badge, /^Cartridge Machine/);
      assert.equal(/ID\/Roc App Platform/i.test(info.badge), false);
      assert.ok(info.meta.includes(sys.compatibility.upstreamName));
      assert.ok(info.meta.includes(sys.compatibility.tier));
      assert.ok(info.meta.includes(sys.compatibility.guestFormat));
      assert.ok(
        info.scope.includes("Not an ID/Roc app platform (promotion requires #21467 conformance)."),
        `${sys.systemId}: classification scope missing #21467 non-platform disclosure`,
      );
      assert.equal(
        (info.scope.match(/not an id\/roc app/gi) || []).length,
        1,
        `${sys.systemId}: non-platform disclosure must appear strictly once (no duplication)`,
      );
    }

    // 4. super/cabinet.mjs genre mapping and /try/system/<id>/ cabinet framing.
    assert.equal(
      resolvePrimaryGenre({ kind: "cartridge-machine", category: "cartridge-machine" }),
      "programming",
    );
    assert.equal(genreScreenMotif("cartridge-machine"), "programming");
    assert.equal(
      resolvePrimaryGenre({ kind: "fixture-subset", category: "fixture-subset" }),
      "simulation",
    );
    assert.equal(genreScreenMotif("fixture-subset"), "simulation");

    for (const sys of defaultRegistry.list()) {
      const framed = cabinetURL(
        { id: sys.systemId, launch: sys.cabinetRoute },
        "https://developing.today",
      );
      assert.equal(
        framed.href,
        `https://developing.today/try/system/${sys.systemId}/?return=super&cabinet=1`,
      );
    }
  },
);

// ============================================================================
// Test 7: Preserved id.vm-save/v1 Keys, Directory Layout & HTML Landmarks
// ============================================================================

test(
  oracleName(
    "ORA-TAX-32083",
    "id.vm-save/v1 save keys, directory layout, /try/system/<id>/ routes, and Explorer HTML classification landmarks remain preserved",
  ),
  async () => {
    const {
      SAVE_SCHEMA,
      buildSaveKey,
      createMemorySaveStore,
      createSaveEnvelope,
      validateSaveEnvelope,
    } = await importRepoModule("pkgs/id-explorer/platforms/save-envelope.mjs");
    const { defaultRegistry } = await importRepoModule(
      "pkgs/id-explorer/platforms/system-registry.mjs",
    );

    assert.equal(SAVE_SCHEMA, "id.vm-save/v1");

    const sha = "a".repeat(64);
    const store = createMemorySaveStore({ maxEntries: 32 });
    const seenKeys = new Set();

    for (const sys of defaultRegistry.list()) {
      const key = buildSaveKey(sys.systemId, sys.profileId, sha);
      assert.equal(key, `id:vm:v1:${sys.systemId}:${sys.profileId}:${sha}`);
      assert.equal(seenKeys.has(key), false, `Duplicate save key detected: ${key}`);
      seenKeys.add(key);

      const env = createSaveEnvelope({
        systemId: sys.systemId,
        profileId: sys.profileId,
        cartId: `${sys.systemId}/smoke`,
        sha256: sha,
        stateVersion: 1,
        payload: { marker: sys.systemId },
      });
      const valid = validateSaveEnvelope(env, {
        systemId: sys.systemId,
        profileId: sys.profileId,
        sha256: sha,
      });
      assert.equal(valid.ok, true, `${sys.systemId}: save envelope validation failed: ${valid.reason}`);
      const putRes = store.put(env);
      assert.equal(putRes.ok, true, `${sys.systemId}: save store put failed`);
      assert.equal(putRes.key, key);
    }
    assert.equal(store.size(), 20, "All 20 systems must persist under 20 isolated id:vm:v1 keys");

    // Preserved directory layout (no breaking renames).
    for (const dirRel of [
      "pkgs/id/platforms/fantasy-console",
      "pkgs/id-explorer/platforms",
      "pkgs/id-explorer/platforms/adapters",
    ]) {
      assert.equal(existsSync(repoPath(dirRel)), true, `Preserved directory missing: ${dirRel}`);
    }

    // Preserved Explorer HTML classification landmarks.
    const storeHtml = readFileSync(repoPath("pkgs/id-explorer/store/index.html"), "utf8");
    assert.ok(storeHtml.includes('data-tab="platform"'), "store/index.html missing data-tab='platform'");
    assert.ok(storeHtml.includes('data-tab="machine"'), "store/index.html missing data-tab='machine'");
    assert.ok(storeHtml.includes("Cartridge machines"), "store/index.html missing 'Cartridge machines' tab label");

    const systemHtml = readFileSync(repoPath("pkgs/id-explorer/system/index.html"), "utf8");
    for (const idAttr of [
      'id="runtime-classification"',
      'id="classification-badge"',
      'id="compatibility-meta"',
      'id="compatibility-scope"',
    ]) {
      assert.ok(systemHtml.includes(idAttr), `system/index.html missing ${idAttr}`);
    }

    const platformsHtml = readFileSync(repoPath("pkgs/id-explorer/platforms/index.html"), "utf8");
    assert.ok(platformsHtml.includes('id="classification"'), "platforms/index.html missing id='classification'");
  },
);

// ============================================================================
// Test 8: Architecture, Book & SDK Docs + #21467 Conformance Gate Artifacts
// ============================================================================

test(
  oracleName(
    "ORA-TAX-32083",
    "Architecture, book, and SDK docs distinguish cartridge machines from ID/Roc platforms and cite existing #21467 conformance kit artifacts",
  ),
  () => {
    const vmAbi = readFileSync(repoPath("pkgs/id-explorer/platforms/vm-abi-v1.md"), "utf8");
    for (const token of [
      "Runtime Taxonomy: Cartridge Machines vs ID/Roc App Platforms (#32083)",
      "id.runtime-classification/v1",
      "id-roc-platform",
      "cartridge-machine",
      "fixture-subset",
      "#21467",
      "id-platform-conformance",
      "platform_conformance_kit.rs",
    ]) {
      assert.ok(vmAbi.includes(token), `vm-abi-v1.md missing required #32083 token: ${token}`);
    }
    assert.match(
      vmAbi,
      /beside\*{0,2}\s+Plaza\s+ABI\s+v1/i,
      "vm-abi-v1.md must place Contract #3 adapters beside Plaza ABI v1",
    );

    const fcReadme = readFileSync(repoPath("pkgs/id/platforms/fantasy-console/README.md"), "utf8");
    for (const token of [
      "Three-category taxonomy (#32083)",
      "roc-app-platform",
      "cartridge-machine",
      "fixture-subset",
      "18 declarations covering all 20 Epic #31813 systems",
      "#21467",
      "id-platform-conformance",
      "platform_conformance_kit.rs",
      "platform_conformance_shortfall.py",
    ]) {
      assert.ok(fcReadme.includes(token), `fantasy-console/README.md missing token: ${token}`);
    }

    for (const docRel of [
      "pkgs/id/book/development/platform-development.md",
      "pkgs/id/book/research/research-platforms.md",
      "pkgs/id/book/research/research-apps.md",
      "pkgs/id/book/plans/launchpad-platform.md",
      "pkgs/id/examples/roc-world/ABI.md",
    ]) {
      const content = readFileSync(repoPath(docRel), "utf8");
      for (const token of ["#32083", "cartridge-machine", "#21467", "id-platform-conformance"]) {
        assert.ok(content.includes(token), `${docRel} missing required #32083/#21467 token: ${token}`);
      }
    }

    // Existing #21467 conformance kit artifacts (reused, not duplicated).
    for (const kitFile of [
      "pkgs/id/crates/id-caps/src/conformance_kit.rs",
      "pkgs/id/crates/id-caps/tests/platform_conformance_kit.rs",
      "scripts/platform_conformance_shortfall.py",
    ]) {
      assert.equal(
        existsSync(repoPath(kitFile)),
        true,
        `Existing #21467 conformance gate artifact missing: ${kitFile}`,
      );
    }
  },
);
