import { execFileSync, spawnSync } from 'node:child_process';
import fs from 'node:fs';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { types } from 'node:util';
import {
  E2EAssertionError,
  MissingArtifactError,
  TimeoutError,
  assert,
  assertEqual,
  assertHasViolation,
  assertNoViolations,
  assertRejects,
  assertThrows,
  assertZeroEscBytes,
  scanEscBytes,
} from '../lib/assertions.mjs';
import { PROBES, createTestContext, runTests } from '../lib/runner.mjs';
import {
  DEFAULT_FLEET_REPO,
  DEFAULT_TARGET_REPO,
  buildToolchainEnv,
  discoverTargets,
} from '../lib/targets.mjs';
import { discoverSuites } from '../suites/registry.mjs';
import {
  BUGGY_RENDERER_MJS,
  CANONICAL_CONFORM_YAML,
  buildSyntheticRustCrateFixture,
} from './fixtures/base_fixtures.mjs';
import { cloneMutatedRepoContext } from './mutations/base_mutations.mjs';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const HARNESS_BIN = path.resolve(__dirname, '..', 'bin', 'run-e2e.mjs');

async function runCheck(id, fn) {
  const startedAt = Date.now();
  try {
    const info = await fn();
    return {
      id,
      status: 'PASS',
      durationMs: Date.now() - startedAt,
      error: null,
      info: info ?? null,
    };
  } catch (err) {
    return {
      id,
      status: 'FAIL',
      durationMs: Date.now() - startedAt,
      error: err?.message ?? String(err),
      info: null,
    };
  }
}

function gitIn(dir, args) {
  return execFileSync('git', ['-C', dir, ...args], {
    env: buildToolchainEnv({
      GIT_AUTHOR_NAME: 'Mutator',
      GIT_AUTHOR_EMAIL: 'mutator@example.com',
      GIT_COMMITTER_NAME: 'Mutator',
      GIT_COMMITTER_EMAIL: 'mutator@example.com',
    }),
    encoding: 'utf8',
    stdio: ['ignore', 'pipe', 'pipe'],
  });
}

// ---------------------------------------------------------------------------
// Phase 1: Comprehensive Positive + Negative Self-Tests for All 10 Probes
// ---------------------------------------------------------------------------

async function runPhase1CoreProbes(compliantCtx, workRoot) {
  fs.mkdirSync(workRoot, { recursive: true });
  const checks = [];
  const { wasm, stdio, http, dom, gopher, gemini, telnet, ssh, rust, git_drive } = PROBES;

  // 1. WASM Probe (positive + negative)
  checks.push(await runCheck('probe.wasm.positive_web_and_plaza', async () => {
    const webBytes = wasm.buildSyntheticWasm({ prefix: 'web' });
    const plazaBytes = wasm.buildSyntheticWasm({ prefix: 'plaza' });

    const life = await wasm.runWebWasmLifecycle(webBytes, [{ participant: 1, input: 'move' }]);
    assert(life.ok, `Expected compliant Web WASM lifecycle ok, errors=${JSON.stringify(life.errors)}`);
    assertEqual(life.abiVersion, 1, 'web_abi_version');
    assert(life.validation.wasmToolsValidated, 'wasm-tools validate must succeed');
    assert(life.zeroImports.ok && life.zeroImports.importCount === 0, 'zero imports required');
    assert(life.exportCheck.hasAllWebAbiV1, 'all 15 web_* exports required');
    assert(life.screenValidation?.ok && life.screenValidation.lengthSpans === 1, 'Screen JSON v1 length span');
    assert(life.snapshotRoundTrip?.ok, 'snapshot/restore round-trip');
    assert(life.malformedRestore?.ok, 'malformed restore must be total');

    const plazaLife = await wasm.runWebWasmLifecycle(plazaBytes, [{ participant: 1, input: 'tick' }], { prefix: 'plaza' });
    assert(plazaLife.ok, `Expected compliant Plaza WASM lifecycle ok, errors=${JSON.stringify(plazaLife.errors)}`);

    // Regression: valid Plaza module with plaza_snapshot + plaza_restore and WITHOUT optional plaza_records MUST PASS!
    const plazaNoRecordsBytes = wasm.buildSyntheticWasm({
      prefix: 'plaza',
      omitExports: ['plaza_records', 'plaza_wants', 'plaza_layout', 'plaza_abi_version', 'plaza_error_ptr', 'plaza_error_len'],
    });
    const plazaNoRecLife = await wasm.runWebWasmLifecycle(plazaNoRecordsBytes, [], { prefix: 'plaza' });
    assert(
      plazaNoRecLife.ok && plazaNoRecLife.snapshotRoundTrip?.ok === true,
      `Plaza module without optional plaza_records must pass lifecycle & snapshot round-trip: ${JSON.stringify(plazaNoRecLife.errors)}`,
    );
    return { webBytes: webBytes.byteLength, plazaBytes: plazaBytes.byteLength };
  }));

  checks.push(await runCheck('probe.wasm.negative_mutations', async () => {
    // M1: forbidden import
    const withImport = wasm.buildSyntheticWasm({ addImport: true });
    const zeroCheck = await wasm.checkZeroImports(withImport);
    assert(!zeroCheck.ok && zeroCheck.importCount === 1 && zeroCheck.watHasImport, 'addImport must be caught by both WebAssembly and wasm-tools print');
    await assertRejects(() => wasm.WasmAppSession.open(withImport), 'WASM_IMPORTS_FORBIDDEN');

    // M2: wrong ABI version
    const wrongAbi = wasm.buildSyntheticWasm({ abiVersion: 2 });
    await assertRejects(() => wasm.WasmAppSession.open(wrongAbi), 'WASM_ABI_VERSION_MISMATCH');

    // M3: missing required export
    const missingLayout = wasm.buildSyntheticWasm({ omitExport: 'web_layout' });
    const expCheck = await wasm.inspectExports(missingLayout);
    assert(!expCheck.ok && expCheck.missing.includes('web_layout'), 'omitted web_layout export must fail');

    // M4: trap on update populates web_error_ptr/web_error_len
    const trapping = wasm.buildSyntheticWasm({ trapOnUpdate: true, trapMessage: 'roc_panic: boom42' });
    const sess = await wasm.WasmAppSession.open(trapping);
    const trappedErr = assertThrows(() => sess.update(1, 'x'), 'WASM_TRAP');
    assertEqual(trappedErr.guestError, 'roc_panic: boom42', 'guest crash buffer must be read via web_error_ptr/len');

    // M5: non-total malformed restore
    const badRestore = wasm.buildSyntheticWasm({ trapOnRestore: true });
    const lifeBadRestore = await wasm.runWebWasmLifecycle(badRestore, []);
    assert(!lifeBadRestore.ok && lifeBadRestore.malformedRestore?.ok === false, 'trapping restore must fail totality');

    // M6: Screen JSON v1 with legacy `len`-only span fails strict length check
    const legacyScreen = {
      kind: 'screen',
      version: 1,
      width: 5,
      height: 1,
      rows: ['hello'],
      styles: [[{ x: 0, len: 5, fg: 196, bg: 0, bold: true }]],
    };
    const screenRes = wasm.validateScreenJsonV1(legacyScreen, { strictLengthKey: true });
    assert(!screenRes.ok && screenRes.legacyLenOnlySpans === 1, 'len-only style span must fail strict Screen JSON v1 check');

    // M7: Corrupt/truncated WASM bytes return structured { ok: false } without crashing
    const corruptBytes = new Uint8Array([0x00, 0x61, 0x73]);
    const corruptVal = await wasm.validateWasm(corruptBytes);
    assert(!corruptVal.ok && Array.isArray(corruptVal.errors) && corruptVal.errors.length > 0, 'corrupt validateWasm must return structured errors');
    const corruptExp = await wasm.inspectExports(corruptBytes);
    assert(!corruptExp.ok && corruptExp.errors.length > 0, 'corrupt inspectExports must return structured errors');
    const corruptLife = await wasm.runWebWasmLifecycle(corruptBytes, []);
    assert(!corruptLife.ok && corruptLife.errors.length > 0, 'corrupt runWebWasmLifecycle must return structured errors');

    // M8: Invalid UTF-8 bytes in web_view() MUST fail fatally (no silent U+FFFD replacement!)
    const badUtf8Wasm = wasm.buildSyntheticWasm({ viewStr: new Uint8Array([0xff, 0xfe, 0x80, 0xc0, 0xaf]) });
    const badUtf8Sess = await wasm.WasmAppSession.open(badUtf8Wasm);
    assertThrows(() => badUtf8Sess.view(), 'WASM_INVALID_UTF8', 'invalid UTF-8 must throw WASM_INVALID_UTF8');
    const badUtf8Life = await wasm.runWebWasmLifecycle(badUtf8Wasm, []);
    assert(!badUtf8Life.ok, 'runWebWasmLifecycle must reject invalid UTF-8 bytes');

    // M9: Zero-import WASM whose (data ...) section contains literal `(import "env" "io")` MUST PASS
    const dataLiteralWasm = wasm.buildSyntheticWasm({
      viewStr: 'Docs: pure WASM forbids (import "env" "io") declarations',
    });
    const dataZero = await wasm.checkZeroImports(dataLiteralWasm);
    assert(dataZero.ok && dataZero.importCount === 0 && !dataZero.watHasImport, `data string literal must not false-positive checkZeroImports: ${dataZero.error}`);

    // M10: Legacy `len`-only Screen JSON in web_layout() MUST be caught by runWebWasmLifecycle()
    const badLayoutWasm = wasm.buildSyntheticWasm({ layoutJson: legacyScreen });
    const badLayoutLife = await wasm.runWebWasmLifecycle(badLayoutWasm, []);
    assert(!badLayoutLife.ok && badLayoutLife.layoutScreenValidation?.ok === false, 'web_layout() Screen JSON drift must fail runWebWasmLifecycle');

    // M11: validateScreenJsonV1 rejects non-string rows, NaN colors, and float length
    const badShapeScreen = {
      kind: 'screen',
      version: 1,
      width: 5,
      height: 1,
      rows: [12345],
      styles: [[{ x: 0, length: 1.5, fg: Number.NaN, bg: 0, bold: true }]],
    };
    const badShapeRes = wasm.validateScreenJsonV1(badShapeScreen);
    assert(!badShapeRes.ok && badShapeRes.errors.length >= 3, 'malformed Screen JSON rows/NaN/float must fail');

    // M12..M16: Snapshot invalid UTF-8 & traps in snapshot / abi_version / out_len / error_len MUST return structured { ok: false, errors } without uncaught exceptions!
    const badUtf8SnapWasm = wasm.buildSyntheticWasm({ snapshotStr: new Uint8Array([0xff, 0xfe, 0x80, 0xc0, 0xaf]) });
    const badUtf8SnapLife = await wasm.runWebWasmLifecycle(badUtf8SnapWasm, []);
    assert(!badUtf8SnapLife.ok && badUtf8SnapLife.errors.length > 0, 'invalid UTF-8 snapshot must fail structured without throwing');

    const trapSnapLife = await wasm.runWebWasmLifecycle(wasm.buildSyntheticWasm({ trapOnSnapshot: true }), []);
    assert(!trapSnapLife.ok && trapSnapLife.errors.length > 0, 'trapping web_snapshot must fail structured without throwing');

    const trapAbiLife = await wasm.runWebWasmLifecycle(wasm.buildSyntheticWasm({ trapOnAbiVersion: true }), []);
    assert(!trapAbiLife.ok && trapAbiLife.errorCode === 'WASM_TRAP' && trapAbiLife.errors.length > 0, 'trapping web_abi_version must fail structured as WASM_TRAP');

    const trapOutLenLife = await wasm.runWebWasmLifecycle(wasm.buildSyntheticWasm({ trapOnOutLen: true }), []);
    assert(!trapOutLenLife.ok && trapOutLenLife.errorCode === 'WASM_TRAP' && trapOutLenLife.errors.length > 0, 'trapping web_out_len must fail structured as WASM_TRAP');

    const trapErrLenLife = await wasm.runWebWasmLifecycle(wasm.buildSyntheticWasm({ trapOnErrorLen: true }), []);
    assert(!trapErrLenLife.ok && trapErrLenLife.errors.length > 0, 'trapping web_error_len must fail structured without throwing');

    // M17..M21 (Iter 4): i64/BigInt return values from ABI exports MUST return structured WASM_ABI_TYPE_ERROR (zero uncaught TypeError!)
    for (const exportSuffix of ['view', 'out_len', 'abi_version', 'init', 'error_len']) {
      const i64Wasm = wasm.buildSyntheticWasm({ returnI64Exports: [exportSuffix] });
      const i64Life = await wasm.runWebWasmLifecycle(i64Wasm, []);
      assert(
        !i64Life.ok && Array.isArray(i64Life.errors) && i64Life.errors.length > 0,
        `i64 return from web_${exportSuffix} must fail structured without uncaught TypeError: ${JSON.stringify(i64Life)}`,
      );
      if (exportSuffix !== 'error_len') {
        assertEqual(i64Life.errorCode, 'WASM_ABI_TYPE_ERROR', `web_${exportSuffix} i64 errorCode`);
      }
    }

    return { mutationsCaught: 21 };
  }));

  // 2. Stdio Probe (positive + negative)
  checks.push(await runCheck('probe.stdio.positive_and_negative_esc', async () => {
    const demoCmd = compliantCtx.targets.stdioCommands.demo;
    const okRes = await stdio.runStdioSession({
      command: demoCmd.command,
      args: demoCmd.args,
      lines: ['move e2e4', 'status', 'quit'],
    });
    stdio.assertCleanLineProtocol(okRes, { minLines: 3 });
    assertEqual(okRes.lines[0], 'OK: move e2e4');
    assertEqual(okRes.escByteOffsets.length, 0);

    // Interactive steps mode
    const stepRes = await stdio.runStdioSession({
      command: demoCmd.command,
      args: demoCmd.args,
      steps: [
        { send: 'ping', expectLine: /^OK: ping$/ },
        { send: 'quit', expectLine: /^BYE$/ },
      ],
    });
    stdio.assertCleanLineProtocol(stepRes, { minLines: 2 });

    // Negative: ANSI ESC byte leaked to stdout
    const escScript = path.join(workRoot, 'stdio-leaky-esc.mjs');
    fs.writeFileSync(escScript, 'process.stdout.write("clean\\n\\x1b[31mRED\\x1b[0m\\n");\n', 'utf8');
    const badRes = await stdio.runStdioSession({ command: process.execPath, args: [escScript] });
    assert(!badRes.hasZeroEscapes && badRes.escByteOffsets.length === 2, 'Must detect both 0x1B offsets');
    assertEqual(badRes.escByteOffsets[0], 6, 'First ESC offset must be byte 6');
    assertThrows(() => stdio.assertZeroEscBytes(badRes.stdoutBytes), 'ANSI_ESC_FORBIDDEN');

    // Regression: UTF-8 continuation byte 0x9B (♛, ┛, ś, Л, 🐛) passes cleanly!
    const utf8Res = await stdio.runStdioSession({
      command: demoCmd.command,
      args: demoCmd.args,
      lines: ['♛ ┛ ś Л 🐛', 'quit'],
    });
    stdio.assertCleanLineProtocol(utf8Res, { minLines: 2 });
    assert(utf8Res.hasZeroEscapes && utf8Res.stdout.includes('♛ ┛ ś Л 🐛'), 'UTF-8 0x9B chars must pass stdio');

    // Regression: Fast-exiting child with large stdin MUST NOT crash Node with EPIPE
    const fastExitScript = path.join(workRoot, 'stdio-fast-exit.mjs');
    fs.writeFileSync(fastExitScript, 'process.stdout.write("DONE\\n"); process.exit(0);\n', 'utf8');
    const manyLines = Array.from({ length: 2000 }, (_, i) => `line-${i}-${'x'.repeat(64)}`);
    const epipeRes = await stdio.runStdioSession({
      command: process.execPath,
      args: [fastExitScript],
      lines: manyLines,
    });
    assertEqual(epipeRes.exitCode, 0, 'fast-exit child should finish cleanly without EPIPE crash');

    // Regression: Split multi-byte UTF-8 chunks in `steps` expectLine
    const splitUtf8Script = path.join(workRoot, 'stdio-split-utf8.mjs');
    fs.writeFileSync(
      splitUtf8Script,
      `const b = Buffer.from('café\\n', 'utf8');
process.stdout.write(b.subarray(0, 4));
setTimeout(() => { process.stdout.write(b.subarray(4)); }, 30);
`,
      'utf8',
    );
    const splitStepRes = await stdio.runStdioSession({
      command: process.execPath,
      args: [splitUtf8Script],
      steps: [{ expectLine: 'café', timeoutMs: 2000 }],
    });
    stdio.assertCleanLineProtocol(splitStepRes, { minLines: 1 });
    assertEqual(splitStepRes.stepResults[0]?.matchedLine, 'café', 'split UTF-8 chunk decoded cleanly');

    // Regression: Orphaned grandchild process killed via process-group kill on timeout
    const gcStart = Date.now();
    const gcRes = await stdio.runStdioSession({
      command: '/bin/sh',
      args: ['-c', 'sleep 10 & echo started; wait'],
      timeoutMs: 300,
    });
    const gcElapsed = Date.now() - gcStart;
    assert(gcRes.timedOut && gcElapsed < 2500, `Orphaned grandchild must be killed promptly, got timedOut=${gcRes.timedOut} elapsed=${gcElapsed}ms`);

    return { positiveLines: okRes.lines.length, detectedEscOffsets: badRes.escByteOffsets, gcElapsed };
  }));

  // 3. HTTP Probe (positive + negative)
  checks.push(await runCheck('probe.http.positive_and_negative_semantic_wasm', async () => {
    const nativeResp = await http.httpRequest(`${compliantCtx.endpoints.http}/native/demo`);
    assertEqual(nativeResp.status, 200);
    const nativeCheck = http.assertNativeSemanticHtmlNoWasm(nativeResp.text);
    assert(nativeCheck.hasForm && nativeCheck.hasTable && nativeCheck.hasLinks, 'Native HTML semantic elements');

    const embedResp = await http.httpRequest(`${compliantCtx.endpoints.http}/embed/demo`);
    assertEqual(embedResp.status, 200);
    const embedCheck = http.assertWasmInHtmlEmbed(embedResp.text, 'demo');
    assert(embedCheck.noscriptText.includes('Semantic fallback'), 'noscript fallback content');

    // Negative 1: <canvas> terminal emulator fails zero-WASM native semantic check
    const canvasHtml = '<!doctype html><html><body><main><canvas id="term"></canvas><a href="/">x</a></main></body></html>';
    assertThrows(() => http.assertNativeSemanticHtmlNoWasm(canvasHtml), 'HTML_CANVAS_TERMINAL_FORBIDDEN');

    // Negative 2: WebAssembly reference fails zero-WASM native semantic check
    const wasmHtml = '<!doctype html><html><body><main><h1>Hi</h1><script>WebAssembly.instantiate(buf)</script></main></body></html>';
    assertThrows(() => http.assertNativeSemanticHtmlNoWasm(wasmHtml), 'HTML_WASM_FORBIDDEN');

    // Negative 3: <roc-wasm-app> without <noscript> fails embed check
    const badEmbed = '<!doctype html><html><body><main><roc-wasm-app app="demo"></roc-wasm-app></main></body></html>';
    assertThrows(() => http.assertWasmInHtmlEmbed(badEmbed, 'demo'), 'WASM_EMBED_NOSCRIPT_MISSING');

    // Negative 4: wrong app id fails embed check (including prefix/suffix traps!)
    assertThrows(() => http.assertWasmInHtmlEmbed(embedResp.text, 'chess'), 'WASM_EMBED_APP_MISMATCH');
    const badAppSuffix = '<!doctype html><html><body><roc-wasm-app app="chess-2"></roc-wasm-app><noscript>ok</noscript></body></html>';
    const badAppPrefix = '<!doctype html><html><body><roc-wasm-app app="not-chess"></roc-wasm-app><noscript>ok</noscript></body></html>';
    assertThrows(() => http.assertWasmInHtmlEmbed(badAppSuffix, 'chess'), 'WASM_EMBED_APP_MISMATCH');
    assertThrows(() => http.assertWasmInHtmlEmbed(badAppPrefix, 'chess'), 'WASM_EMBED_APP_MISMATCH');

    // Regression: HTML comment bypasses, <canvas/>, <canvas/id=...>, unclosed <script>, inline handler, prose WebAssembly, UTF-8 ♛
    const commentLandmarkBypass = '<!doctype html><html><body><!-- <main><h1>Fake</h1></main> --><div>blank</div></body></html>';
    assertThrows(() => http.assertNativeSemanticHtmlNoWasm(commentLandmarkBypass), 'HTML_MISSING_SEMANTIC_LANDMARKS');
    const commentEmbedBypass = '<!doctype html><html><body><!-- <roc-wasm-app app="chess"></roc-wasm-app><noscript>Fake</noscript> --></body></html>';
    assertThrows(() => http.assertWasmInHtmlEmbed(commentEmbedBypass, 'chess'), 'WASM_EMBED_TAG_MISSING');
    const commentNoscriptBypass = '<!doctype html><html><body><roc-wasm-app app="chess"></roc-wasm-app><noscript><!-- > --></noscript></body></html>';
    assertThrows(() => http.assertWasmInHtmlEmbed(commentNoscriptBypass, 'chess'), 'WASM_EMBED_NOSCRIPT_MISSING');
    const slashCanvas = '<!doctype html><html><body><main><h1>Hi</h1><canvas/id="terminal"></canvas></main></body></html>';
    const selfCloseCanvas = '<!doctype html><html><body><main><h1>Hi</h1><canvas/></main></body></html>';
    assertThrows(() => http.assertNativeSemanticHtmlNoWasm(slashCanvas), 'HTML_CANVAS_TERMINAL_FORBIDDEN');
    assertThrows(() => http.assertNativeSemanticHtmlNoWasm(selfCloseCanvas), 'HTML_CANVAS_TERMINAL_FORBIDDEN');
    const unclosedScript = '<!doctype html><html><body><main><h1>Hi</h1><script type="module" src="/runtime.mjs"></main></body></html>';
    assertThrows(() => http.assertNativeSemanticHtmlNoWasm(unclosedScript), 'HTML_WASM_SCRIPT_FORBIDDEN');
    const inlineHandlerWasm = '<!doctype html><html><body><main><h1>Hi</h1><button onclick="WebAssembly.compile(x)">Run</button></main></body></html>';
    assertThrows(() => http.assertNativeSemanticHtmlNoWasm(inlineHandlerWasm), 'HTML_WASM_FORBIDDEN');
    const proseWebAssemblyAndUtf8 = '<!doctype html><html><body><main><h1>Chess ♛ ┛</h1><p>Zero WebAssembly required here!</p></main></body></html>';
    assert(http.assertNativeSemanticHtmlNoWasm(proseWebAssemblyAndUtf8).ok, 'Prose mentioning WebAssembly and UTF-8 ♛ must PASS');

    // Regression (Iter 3): raw Buffer lone 0x9B, Annex B <script><!--, abrupt <!-->/<!--->, unclosed <!--, quoted '>' attr, unquoted class=xterm, wsConnect timeout
    const lone9bNativeBuf = Buffer.concat([
      Buffer.from('<!doctype html><html><body><main><h1>Hi '),
      Buffer.from([0x9b]),
      Buffer.from('</h1></main></body></html>'),
    ]);
    const lone9bInspect = http.inspectNativeSemanticHtmlNoWasm(lone9bNativeBuf);
    assert(!lone9bInspect.ok && lone9bInspect.violations.some((v) => v.code === 'HTML_ANSI_ESC_LEAK'), 'Buffer lone 0x9B must fail inspectNativeSemanticHtmlNoWasm');
    const lone9bEmbedBuf = Buffer.concat([
      Buffer.from('<!doctype html><html><body><roc-wasm-app app="demo"></roc-wasm-app><noscript>ok '),
      Buffer.from([0x9b]),
      Buffer.from('</noscript></body></html>'),
    ]);
    assertThrows(() => http.assertWasmInHtmlEmbed(lone9bEmbedBuf, 'demo'), 'ANSI_ESC_FORBIDDEN', 'Buffer lone 0x9B must fail assertWasmInHtmlEmbed');

    const annexBScript = '<!doctype html><html><body><main><h1>Sneaky</h1></main><script><!--\nfetch("/chess.wasm").then(r => WebAssembly.instantiateStreaming(r));\n// --></script></body></html>';
    assertThrows(() => http.assertNativeSemanticHtmlNoWasm(annexBScript), 'HTML_WASM_FORBIDDEN', 'Annex B HTML comment inside <script> must NOT hide WebAssembly');

    const abruptCommentCanvas = '<!doctype html><html><body><main><h1>T</h1><!--><canvas id="term"></canvas><!-- end --></main></body></html>';
    assertThrows(() => http.assertNativeSemanticHtmlNoWasm(abruptCommentCanvas), 'HTML_CANVAS_TERMINAL_FORBIDDEN', 'Abrupt <!--> comment must NOT hide live <canvas>');
    const abrupt3DashCanvas = '<!doctype html><html><body><main><h1>T</h1><!---><canvas id="term"></canvas><!-- end --></main></body></html>';
    assertThrows(() => http.assertNativeSemanticHtmlNoWasm(abrupt3DashCanvas), 'HTML_CANVAS_TERMINAL_FORBIDDEN', 'Abrupt <!---> comment must NOT hide live <canvas>');

    const unclosedCommentMain = '<!doctype html><html><body><div>blank</div><!-- <main><h1>Fake</h1></main></body></html>';
    assertThrows(() => http.assertNativeSemanticHtmlNoWasm(unclosedCommentMain), 'HTML_MISSING_SEMANTIC_LANDMARKS', 'Unclosed <!-- comment must NOT satisfy <main>');
    const unclosedCommentNoscript = '<!doctype html><html><body><roc-wasm-app app="chess"></roc-wasm-app><noscript><!-- invisible fallback</noscript></body></html>';
    assertThrows(() => http.assertWasmInHtmlEmbed(unclosedCommentNoscript, 'chess'), 'WASM_EMBED_NOSCRIPT_MISSING', 'Unclosed <!-- inside <noscript> must NOT satisfy fallback');

    const quotedGtOnclick = '<!doctype html><html><body><main><h1>Hi</h1><button data-x=">" onclick="WebAssembly.instantiate(x)">Run</button></main></body></html>';
    assertThrows(() => http.assertNativeSemanticHtmlNoWasm(quotedGtOnclick), 'HTML_WASM_FORBIDDEN', 'Quoted > in attribute must NOT hide onclick WebAssembly');

    const unquotedXterm = '<!doctype html><html><body><main><h1>Hi</h1><div class=xterm>cell</div></main></body></html>';
    assertThrows(() => http.assertNativeSemanticHtmlNoWasm(unquotedXterm), 'HTML_TERMINAL_EMULATOR_FORBIDDEN', 'Unquoted class=xterm must be caught');

    const wsHangSrv = net.createServer((sock) => { sock.on('data', () => {}); sock.on('error', () => {}); });
    await new Promise((r) => wsHangSrv.listen(0, '127.0.0.1', r));
    try {
      const wsErr = await assertRejects(
        () => http.wsConnect(`ws://127.0.0.1:${wsHangSrv.address().port}/ws`, { timeoutMs: 250 }),
        TimeoutError,
        'wsConnect timeout must reject with TimeoutError (code=TIMEOUT)',
      );
      assertEqual(wsErr.code, 'TIMEOUT', 'wsConnect timeout error code must be TIMEOUT');
    } finally {
      wsHangSrv.close();
    }

    // Regression (Iter 4): WHATWG HTML5 script double-escaped state, RCDATA/RAWTEXT states, HTML entity-decoded attrs, & IPv6 startMockHttpServer URL
    const doubleEscapedScript = '<!doctype html><html><body><main><h1>App</h1></main><script><!--\nconst s = "<script></script>";\nwindow.__wasmRan = typeof WebAssembly;\n// --></script></body></html>';
    assertThrows(() => http.assertNativeSemanticHtmlNoWasm(doubleEscapedScript), 'HTML_WASM_FORBIDDEN', 'HTML5 script double-escaped state must NOT hide WebAssembly');

    for (const rawTag of ['textarea', 'title', 'xmp', 'iframe', 'noembed', 'noframes', 'noscript']) {
      const rawCommentBypass = `<!doctype html><html><body><main><h1>App</h1></main><${rawTag}><!--</${rawTag}><script>window.__wasmRan = typeof WebAssembly;</script></body></html>`;
      assertThrows(
        () => http.assertNativeSemanticHtmlNoWasm(rawCommentBypass),
        'HTML_WASM_FORBIDDEN',
        `<${rawTag}><!--</${rawTag}> must NOT swallow subsequent <script>WebAssembly</script>`,
      );
    }
    const titleFakeLandmarks = '<!doctype html><html><head><title><main><h1>Fake</h1></main></title></head><body>plain</body></html>';
    assertThrows(() => http.assertNativeSemanticHtmlNoWasm(titleFakeLandmarks), 'HTML_MISSING_SEMANTIC_LANDMARKS', '<main> inside <title> RCDATA must NOT satisfy landmarks');
    const textareaFakeNoscript = '<!doctype html><html><body><roc-wasm-app app="demo"></roc-wasm-app><textarea><noscript>Fake</noscript></textarea></body></html>';
    assertThrows(() => http.assertWasmInHtmlEmbed(textareaFakeNoscript, 'demo'), 'WASM_EMBED_NOSCRIPT_MISSING', '<noscript> inside <textarea> RCDATA must NOT satisfy embed fallback');

    const entityDecOnclick = '<!doctype html><html><body><main><h1>App</h1><button onclick="window.__wasmRan = typeof &#87;ebAssembly">Go</button></main></body></html>';
    const entityHexOnclick = '<!doctype html><html><body><main><h1>App</h1><button onclick="window.__wasmRan = typeof &#x57;ebAssembly">Go</button></main></body></html>';
    const entityScriptSrc = '<!doctype html><html><body><main><h1>App</h1></main><script src="&#x2f;app&#46;wasm"></script></body></html>';
    assertThrows(() => http.assertNativeSemanticHtmlNoWasm(entityDecOnclick), 'HTML_WASM_FORBIDDEN', 'Decimal HTML entity in onclick must be decoded and caught');
    assertThrows(() => http.assertNativeSemanticHtmlNoWasm(entityHexOnclick), 'HTML_WASM_FORBIDDEN', 'Hex HTML entity in onclick must be decoded and caught');
    assertThrows(() => http.assertNativeSemanticHtmlNoWasm(entityScriptSrc), 'HTML_WASM_FORBIDDEN', 'Entity-encoded .wasm script src must be decoded and caught');

    const v6HttpSrv = await http.startMockHttpServer((_req, res) => {
      res.writeHead(200, { 'content-type': 'text/plain; charset=utf-8' });
      res.end('ok-v6');
    }, { host: '::1' });
    try {
      const parsedV6Url = new URL(v6HttpSrv.url);
      assertEqual(parsedV6Url.hostname, '[::1]', 'startMockHttpServer IPv6 url must bracket ::1');
      const v6Resp = await http.httpRequest(`${v6HttpSrv.url}/`);
      assertEqual(v6Resp.text, 'ok-v6', 'IPv6 mock HTTP server must serve requests');
    } finally {
      await v6HttpSrv.close();
    }

    // Regression (Iter 5 / Rev2 Defect 2): bare quotes in end tags & bogus comments MUST NOT swallow live <script>WebAssembly</script>
    for (const [label, htmlDoc] of [
      ['bare dquote end tag', '<!doctype html><html><body><main><h1>App</h1></main></div "><script>window.__wasmRan = typeof WebAssembly;</script></body></html>'],
      ['bare squote end tag', "<!doctype html><html><body><main><h1>App</h1></main></div '><script>window.__wasmRan = typeof WebAssembly;</script></body></html>"],
      ['attr then bare dquote end tag', '<!doctype html><html><body><main><h1>App</h1></main></div a="1" "><script>window.__wasmRan = typeof WebAssembly;</script></body></html>'],
      ['textarea end tag bare quote', '<!doctype html><html><body><main><h1>App</h1></main><textarea></textarea "><script>window.__wasmRan = typeof WebAssembly;</script></body></html>'],
      ['script end tag bare quote', '<!doctype html><html><body><main><h1>App</h1></main><script>1</script "><script>window.__wasmRan = typeof WebAssembly;</script></body></html>'],
      ['leading equals end tag bare quote', '<!doctype html><html><body><main><h1>App</h1></main></div ="><script>window.__wasmRan = typeof WebAssembly;</script></body></html>'],
      ['bogus comment end tag', '<!doctype html><html><body><main><h1>App</h1></main></ a=">"><script>window.__wasmRan = typeof WebAssembly;</script></body></html>'],
      ['quoted gt after equals end tag', '<!doctype html><html><body><main><h1>App</h1></main></div a=">"><script>window.__wasmRan = typeof WebAssembly;</script></body></html>'],
    ]) {
      assertThrows(
        () => http.assertNativeSemanticHtmlNoWasm(htmlDoc),
        'HTML_WASM_FORBIDDEN',
        `HTML5 end-tag edge case (${label}) must NOT swallow live <script>WebAssembly</script>`,
      );
    }
    const unclosedEndTagQuotedAttr = '<!doctype html><html><body><main><h1>App</h1></main></div a="><script>window.__wasmRan = typeof WebAssembly;</script></body></html>';
    assert(
      http.inspectNativeSemanticHtmlNoWasm(unclosedEndTagQuotedAttr).ok,
      'Unclosed quoted attr after `=` in end tag matches Chrome (script not executed)',
    );

    return { landmarks: nativeCheck.landmarksFound };
  }));

  // 4. DOM Probe with REAL headless Chrome CDP (positive + negative)
  checks.push(await runCheck('probe.dom.real_chrome_cdp_responsive_and_renderer_bug', async () => {
    const browser = await dom.launchBrowser({ timeoutMs: 20000 });
    const profileDir = browser.userDataDir;
    try {
      const page = await browser.openPage(`${compliantCtx.endpoints.http}/responsive`, { width: 1440, height: 900 });
      const bpResult = await page.verifyResponsiveBreakpoints(
        [
          { name: 'XL', width: 1440, height: 900 },
          { name: 'SM', width: 375, height: 667 },
          { name: 'XL-back', width: 1440, height: 900 },
        ],
        {
          probeExpr: 'window.getComputedStyle(document.querySelector(".mobile-nav")).display',
        },
      );
      assert(bpResult.ok, `Responsive breakpoint check failed: ${JSON.stringify(bpResult.snapshots)}`);
      assertEqual(bpResult.snapshots[0].probe, 'none', 'XL should hide mobile-nav');
      assertEqual(bpResult.snapshots[1].probe, 'flex', 'SM (375px) must match @media (max-width: 639px) with mobile:false');
      assertEqual(bpResult.snapshots[2].probe, 'none', 'Resizing back to XL must drop @media without reload');

      // Negative: overflowing page at 375px MUST fail checkNoHorizontalOverflow
      await page.setContent('<!doctype html><html><body style="margin:0"><div style="width:900px;height:20px">wide</div></body></html>');
      await page.setViewport(375, 667);
      const ov = await page.checkNoHorizontalOverflow();
      assert(!ov.ok && ov.overflowPx > 400, `Expected horizontal overflow at 375px, got ${JSON.stringify(ov)}`);

      // Regression: vertical scrollbar reduces clientWidth (< innerWidth); 355px child at 360px MUST fail!
      await page.setContent('<!doctype html><html><body style="margin:0"><div style="width:355px;height:2000px">tall</div></body></html>');
      await page.setViewport(360, 640);
      const sbOv = await page.checkNoHorizontalOverflow(1);
      assert(!sbOv.ok && sbOv.clientWidth < sbOv.innerWidth && sbOv.overflowPx > 0, `Expected scrollbar-induced overflow at 360px: ${JSON.stringify(sbOv)}`);

      // Regression: malformed URL & refused URL & hung TCP navigation must NEVER cause unhandledRejection or timer leaks!
      await assertRejects(() => page.goto('not-a-valid-url', { timeoutMs: 800 }), E2EAssertionError, 'malformed URL must reject cleanly');
      await assertRejects(() => page.goto('http://127.0.0.1:1/', { timeoutMs: 1200 }), 'NAVIGATION_FAILED', 'refused URL must reject cleanly');

      const hangSrv = net.createServer((s) => { s.on('data', () => {}); s.on('error', () => {}); });
      await new Promise((r) => hangSrv.listen(0, '127.0.0.1', r));
      const hangPort = hangSrv.address().port;
      try {
        await assertRejects(() => page.goto(`http://127.0.0.1:${hangPort}/hang`, { timeoutMs: 400 }), 'TIMEOUT', 'hung TCP nav must time out cleanly');
      } finally {
        hangSrv.close();
      }

      // Regression (Iter 4): zero-response same-origin critical subresource net::ERR_ABORTED recovers cleanly
      // with zero leaked console/page errors, real HTTP 404 is NOT retried/masked, and 3x persistent aborts fail closed.
      let okHtmlHits = 0;
      let missingHtmlHits = 0;
      let missing404Hits = 0;
      const subAbortSrv = await http.startMockHttpServer((req, res) => {
        if (req.url === '/ok.html') {
          okHtmlHits += 1;
          res.writeHead(200, { 'content-type': 'text/html; charset=utf-8' });
          res.end('<!doctype html><html><body><script type="module" src="/mod.mjs"></script></body></html>');
        } else if (req.url === '/mod.mjs') {
          res.writeHead(200, { 'content-type': 'application/javascript; charset=utf-8' });
          res.end('window.__subAbortModLoaded = "READY";\n');
        } else if (req.url === '/missing.html') {
          missingHtmlHits += 1;
          res.writeHead(200, { 'content-type': 'text/html; charset=utf-8' });
          res.end('<!doctype html><html><body><script type="module" src="/missing-404.mjs"></script></body></html>');
        } else if (req.url === '/missing-404.mjs') {
          missing404Hits += 1;
          res.writeHead(404, { 'content-type': 'text/plain; charset=utf-8' });
          res.end('not found');
        } else {
          res.writeHead(404, { 'content-type': 'text/plain; charset=utf-8' });
          res.end('not found');
        }
      });
      let failUntilOkHtmlHit = 1;
      let modFetches = 0;
      const unsubFetch = page.cdp.on('Fetch.requestPaused', (params) => {
        modFetches += 1;
        if (okHtmlHits <= failUntilOkHtmlHit) {
          page.cdp.send('Fetch.failRequest', { requestId: params.requestId, errorReason: 'Aborted' }).catch(() => {});
        } else {
          page.cdp.send('Fetch.continueRequest', { requestId: params.requestId }).catch(() => {});
        }
      });
      try {
        await page.cdp.send('Fetch.enable', {
          patterns: [{ urlPattern: `${subAbortSrv.url}/mod.mjs` }],
        });
        const pageErrsBefore = page.getPageErrors().length;
        const consoleErrsBefore = page.getConsoleErrors().length;
        await page.goto(`${subAbortSrv.url}/ok.html`, { timeoutMs: 8000 });
        assertEqual(okHtmlHits, 2, '1x subresource ERR_ABORTED must trigger exactly 1 retry');
        assert(modFetches >= 2, `expected >= 2 module fetches across abort+retry, got ${modFetches}`);
        assertEqual(
          await page.evaluate('window.__subAbortModLoaded'),
          'READY',
          'recovered ES module subresource must execute cleanly',
        );
        assertEqual(page.getPageErrors().length, pageErrsBefore, 'recovered retry must not leak pageErrors');
        assertEqual(page.getConsoleErrors().length, consoleErrsBefore, 'recovered retry must not leak consoleErrors');

        await page.goto(`${subAbortSrv.url}/missing.html`, { timeoutMs: 5000 });
        assertEqual(missingHtmlHits, 1, 'real HTTP 404 document must NOT be retried');
        assertEqual(missing404Hits, 1, 'real HTTP 404 ES module must NOT be retried');

        okHtmlHits = 0;
        failUntilOkHtmlHit = 99;
        modFetches = 0;
        await assertRejects(
          () => page.goto(`${subAbortSrv.url}/ok.html`, { timeoutMs: 8000 }),
          'SUBRESOURCE_ABORTED',
          'persistent 3x zero-response subresource net::ERR_ABORTED must fail closed',
        );
        assertEqual(okHtmlHits, 3, 'persistent subresource ERR_ABORTED must exhaust all 3 attempts before failing closed');
        assert(modFetches >= 3, `expected >= 3 module fetches across 3 aborted attempts, got ${modFetches}`);
      } finally {
        unsubFetch();
        await page.cdp.send('Fetch.disable', {}).catch(() => {});
        await subAbortSrv.close();
      }

      // Regression (Iter 3/5): synchronous JS main-thread freeze must deterministically honor goto() AND waitForReadyStateComplete() timeout budgets (zero setTimeout race!)
      const freezeSrv = await http.startMockHttpServer((_req, res) => {
        res.writeHead(200, { 'content-type': 'text/html; charset=utf-8' });
        res.end('<!doctype html><html><body><p>Freeze test</p><script>while (true) {}</script></body></html>');
      });
      try {
        const t0 = Date.now();
        await assertRejects(
          () => page.goto(`${freezeSrv.url}/`, { timeoutMs: 400 }),
          'TIMEOUT',
          'synchronous JS freeze must time out within goto() budget',
        );
        const freezeElapsed = Date.now() - t0;
        assert(freezeElapsed < 1500, `synchronous JS freeze exceeded goto() timeout budget: ${freezeElapsed}ms`);

        const t1 = Date.now();
        await assertRejects(
          () => page.waitForReadyStateComplete(250),
          'TIMEOUT',
          'frozen renderer must time out within waitForReadyStateComplete() budget',
        );
        const readyElapsed = Date.now() - t1;
        assert(readyElapsed < 1200, `frozen renderer exceeded waitForReadyStateComplete() budget: ${readyElapsed}ms`);
      } finally {
        await freezeSrv.close();
      }
    } finally {
      await browser.close();
    }
    // Verify clean exit-before-rm deleted userDataDir with zero ENOTEMPTY leak
    assert(!fs.existsSync(profileDir), `Chrome userDataDir must be fully removed after close(): ${profileDir}`);

    // Regression: nonexistent executablePath rejects immediately with MissingArtifactError (no hang!)
    await assertRejects(
      () => dom.launchBrowser({ executablePath: '/nonexistent/chrome-does-not-exist', timeoutMs: 2000 }),
      MissingArtifactError,
      'nonexistent executablePath must throw MissingArtifactError',
    );

    // Real Chrome test of renderer.mjs: fixed (discovered from repoRoot!) vs buggy `s.len` + sibling .mjs import!
    const discovered = discoverTargets(compliantCtx.repoRoot, compliantCtx.fleetRoot, compliantCtx.targets);
    const screenDoc = {
      kind: 'screen',
      version: 1,
      width: 8,
      height: 1,
      rows: ['RED BOLD'],
      styles: [[{ x: 0, length: 3, fg: 196, bg: 21, bold: true }]],
    };
    const fixedRes = await dom.verifyRendererScreenSpans(discovered.rendererPath, screenDoc);
    assert(fixedRes.ok && fixedRes.spanCount === 1, `Fixed renderer must render 1 styled span: ${JSON.stringify(fixedRes)}`);
    assertEqual(fixedRes.spans[0].text, 'RED');
    assertEqual(fixedRes.spans[0].fontWeight, '700');

    // Sibling ES module import check (simulating real renderer.mjs importing ./runtime.mjs)
    const siblingDir = path.join(workRoot, 'renderer-sibling-test');
    fs.mkdirSync(siblingDir, { recursive: true });
    fs.writeFileSync(path.join(siblingDir, 'runtime.mjs'), 'export function getSpanLen(s) { return typeof s?.length === "number" ? s.length : s?.len; }\n', 'utf8');
    const siblingRendererPath = path.join(siblingDir, 'renderer.mjs');
    fs.writeFileSync(
      siblingRendererPath,
      `import { getSpanLen } from './runtime.mjs';\n` + fs.readFileSync(discovered.rendererPath, 'utf8').replace(
        'typeof s?.length === "number" ? s.length : s?.len',
        'getSpanLen(s)',
      ),
      'utf8',
    );
    const siblingRes = await dom.verifyRendererScreenSpans(siblingRendererPath, screenDoc);
    assert(siblingRes.ok && siblingRes.spanCount === 1, `Renderer importing sibling ./runtime.mjs must succeed: ${JSON.stringify(siblingRes)}`);

    // Regression (Iter 3): symlink inside rendererDir pointing outside MUST be blocked by realpath containment!
    const outsideSecretPath = path.join(workRoot, 'outside-secret.mjs');
    fs.writeFileSync(outsideSecretPath, 'export function getSpanLen(s) { return s.length; }\n', 'utf8');
    const symEscapeDir = path.join(workRoot, 'renderer-symlink-escape');
    fs.mkdirSync(symEscapeDir, { recursive: true });
    fs.symlinkSync(outsideSecretPath, path.join(symEscapeDir, 'escape.mjs'));
    const symRendererPath = path.join(symEscapeDir, 'renderer.mjs');
    fs.writeFileSync(
      symRendererPath,
      `import { getSpanLen } from './escape.mjs';\n` + fs.readFileSync(discovered.rendererPath, 'utf8').replace(
        'typeof s?.length === "number" ? s.length : s?.len',
        'getSpanLen(s)',
      ),
      'utf8',
    );
    const symRes = await dom.verifyRendererScreenSpans(symRendererPath, screenDoc, { timeoutMs: 8000 }).catch((err) => ({ ok: false, error: err.message, spanCount: 0 }));
    assert(!symRes.ok && symRes.spanCount === 0, `Symlink escape outside rendererDir MUST be blocked: ${JSON.stringify(symRes)}`);

    const buggyPath = path.join(workRoot, 'renderer-buggy-len.mjs');
    fs.writeFileSync(buggyPath, BUGGY_RENDERER_MJS, 'utf8');
    const buggyRes = await dom.verifyRendererScreenSpans(buggyPath, screenDoc);
    assert(!buggyRes.ok && buggyRes.spanCount === 0, `Buggy s.len renderer MUST fail with 0 spans: ${JSON.stringify(buggyRes)}`);

    // Regression (Iter 4): verifyRendererScreenSpans closes HTTP server on launchBrowser() crash (no hung process) & respects timeoutMs during render poll
    const crashChromeScript = path.join(workRoot, 'crash-chrome.sh');
    fs.writeFileSync(crashChromeScript, '#!/bin/sh\nexit 1\n', { mode: 0o755 });
    const domProbeUrl = pathToFileURL(path.resolve(__dirname, '..', 'lib', 'probes', 'dom.mjs')).href;
    const crashSub = spawnSync(
      process.execPath,
      [
        '--input-type=module',
        '-e',
        `import { verifyRendererScreenSpans } from ${JSON.stringify(domProbeUrl)};
try { await verifyRendererScreenSpans(${JSON.stringify(buggyPath)}); process.exit(9); }
catch (e) { console.log('CAUGHT:' + e.code); }`,
      ],
      {
        env: { ...process.env, CHROME_EXECUTABLE: crashChromeScript },
        encoding: 'utf8',
        timeout: 2500,
      },
    );
    assert(
      crashSub.status === 0 && crashSub.stdout.includes('CAUGHT:'),
      `verifyRendererScreenSpans must close HTTP server when launchBrowser fails (status=${crashSub.status}, signal=${crashSub.signal}, stdout=${crashSub.stdout}, stderr=${crashSub.stderr})`,
    );

    const brokenRendererPath = path.join(workRoot, 'renderer-broken-import.mjs');
    fs.writeFileSync(brokenRendererPath, "import { nope } from './missing.mjs';\nexport function renderScreen() { return nope; }\n", 'utf8');
    const tPoll0 = Date.now();
    await assertRejects(
      () => dom.verifyRendererScreenSpans(brokenRendererPath, screenDoc, { timeoutMs: 1800 }),
      Error,
      'broken renderer import must fail within caller timeoutMs budget',
    );
    const pollElapsed = Date.now() - tPoll0;
    assert(pollElapsed < 3500, `verifyRendererScreenSpans exceeded caller timeoutMs=1800 budget: ${pollElapsed}ms`);

    // Regression (Iter 6 / Chal 1 Defect 1): dumpDomFast returns real DOM on valid page, rejects empty-DOM nav failure,
    // throws TimeoutError on BOTH hung TCP server AND synchronous JS freeze, and leaks 0 e2e-chrome-dump-* dirs!
    const dumpDirsBefore = new Set(fs.readdirSync(os.tmpdir()).filter((n) => n.startsWith('e2e-chrome-dump-')));
    const dumpedHtml = await dom.dumpDomFast(`${compliantCtx.endpoints.http}/native/demo`, { timeoutMs: 12000 });
    assert(
      dumpedHtml.includes('<main>') && dumpedHtml.includes('Demo App'),
      `dumpDomFast must return rendered HTML for valid page, got: ${dumpedHtml.slice(0, 200)}`,
    );
    await assertRejects(
      () => dom.dumpDomFast('http://127.0.0.1:1/', { timeoutMs: 8000 }),
      E2EAssertionError,
      'dumpDomFast must reject failed empty-DOM navigation instead of returning ""',
    );
    for (const badTimeout of [0, -10, Number.NaN, Number.POSITIVE_INFINITY, '1000', null]) {
      await assertRejects(
        () => dom.dumpDomFast(`${compliantCtx.endpoints.http}/native/demo`, { timeoutMs: badTimeout }),
        'INVALID_OPTIONS',
        `dumpDomFast must reject invalid timeoutMs=${String(badTimeout)}`,
      );
    }

    const dumpHangSrv = net.createServer((s) => { s.on('data', () => {}); s.on('error', () => {}); });
    await new Promise((r) => dumpHangSrv.listen(0, '127.0.0.1', r));
    const dumpFreezeSrv = await http.startMockHttpServer((_req, res) => {
      res.writeHead(200, { 'content-type': 'text/html; charset=utf-8' });
      res.end('<!doctype html><html><body><script>while (true) {}</script></body></html>');
    });
    try {
      const hangErr = await assertRejects(
        () => dom.dumpDomFast(`http://127.0.0.1:${dumpHangSrv.address().port}/`, { timeoutMs: 1000 }),
        TimeoutError,
        'dumpDomFast on hung TCP server must throw TimeoutError instead of resolving ""',
      );
      assertEqual(hangErr.code, 'TIMEOUT', 'dumpDomFast hung server error code');

      const freezeErr = await assertRejects(
        () => dom.dumpDomFast(`${dumpFreezeSrv.url}/`, { timeoutMs: 1000 }),
        TimeoutError,
        'dumpDomFast on synchronous JS freeze must throw TimeoutError instead of resolving ""',
      );
      assertEqual(freezeErr.code, 'TIMEOUT', 'dumpDomFast frozen JS error code');
    } finally {
      dumpHangSrv.close();
      await dumpFreezeSrv.close();
    }
    const leakedDumpDirs = fs.readdirSync(os.tmpdir()).filter(
      (n) => n.startsWith('e2e-chrome-dump-') && !dumpDirsBefore.has(n),
    );
    assertEqual(leakedDumpDirs.length, 0, `dumpDomFast leaked temp dirs: ${JSON.stringify(leakedDumpDirs)}`);

    return { fixedSpanCount: fixedRes.spanCount, siblingSpanCount: siblingRes.spanCount, buggySpanCount: buggyRes.spanCount, pollElapsed };
  }));

  // 5. Gopher Probe (positive + negative)
  checks.push(await runCheck('probe.gopher.positive_and_negative_rfc1436', async () => {
    const ep = compliantCtx.endpoints.gopher;
    const root = await gopher.fetchGopher({ host: ep.host, port: ep.port, selector: '' });
    assert(root.ok && root.menu.ok, `Valid Gopher menu expected: ${JSON.stringify(root.menu)}`);
    for (const t of ['i', '0', '1', '7', 'h']) {
      assert(root.menu.typesSet.has(t), `Expected Gopher type "${t}"`);
    }

    const search = await gopher.fetchGopher({ host: ep.host, port: ep.port, selector: '/search', query: 'roc' });
    assert(search.ok && search.menu.ok && search.menu.infoItems[0].display.includes('roc'), 'Type-7 search query');

    const doc = await gopher.fetchGopher({ host: ep.host, port: ep.port, selector: '/doc/1' });
    assert(doc.ok && doc.unstuffedText === 'Hello Gopher world.\n.dot-stuffed line', 'RFC 1436 dot-unstuffing');

    // Negative menu mutations
    assert(!gopher.parseGopherMenu('iNoDot\tfake\thost\t0\r\n').ok, 'Missing .\\r\\n terminator must fail');
    assert(!gopher.parseGopherMenu('iBareLF\tfake\thost\t0\n.\r\n').ok, 'Bare LF must fail');
    assert(!gopher.parseGopherMenu('iBare\rCR\tfake\thost\t0\r\n.\r\n').ok, 'Bare CR must fail');
    assert(!gopher.parseGopherMenu('iBadPort\tfake\thost\t99999\r\n.\r\n').ok, 'Port > 65535 must fail');
    assert(!gopher.parseGopherMenu('iTooFewCols\tfake\r\n.\r\n').ok, '<4 tab cols must fail');
    assert(!gopher.parseGopherMenu('iAnsi\x1b[31m\tfake\thost\t0\r\n.\r\n').ok, 'ESC 0x1B leak must fail');
    assert(!gopher.parseGopherMenu('iOk\tfake\thost\t0\r\n.\r\ntrailing').ok, 'Trailing bytes after .\\r\\n must fail');

    // Regression: clean UTF-8 ♛ ┛ passes Gopher menu check
    assert(gopher.parseGopherMenu('iChess ♛ ┛\tfake\t127.0.0.1\t0\r\n.\r\n').ok, 'Clean UTF-8 ♛ must pass Gopher');

    // Regression: slow-drip Gopher server aborted by hard wall-clock deadline
    const dripSrv = net.createServer((sock) => {
      const iv = setInterval(() => {
        if (!sock.destroyed) sock.write('idrip\tfake\t127.0.0.1\t0\r\n');
      }, 100);
      sock.on('close', () => clearInterval(iv));
      sock.on('error', () => clearInterval(iv));
    });
    await new Promise((r) => dripSrv.listen(0, '127.0.0.1', r));
    try {
      const t0 = Date.now();
      const dripRes = await gopher.fetchGopher({ host: '127.0.0.1', port: dripSrv.address().port, timeoutMs: 300 });
      const elapsed = Date.now() - t0;
      assert(!dripRes.ok && dripRes.error === 'timeout' && elapsed < 1200, `Slow-drip Gopher must enforce hard deadline: ${JSON.stringify(dripRes)} elapsed=${elapsed}`);
    } finally {
      dripSrv.close();
    }
    return { types: root.menu.typesPresent };
  }));

  // 6. Gemini Probe (positive + negative TOFU & redirects)
  checks.push(await runCheck('probe.gemini.positive_and_negative_tls_tofu', async () => {
    const ep = compliantCtx.endpoints.gemini;
    const baseUrl = `gemini://${ep.host}:${ep.port}`;
    const tofuStore = new Map();

    const r20 = await gemini.fetchGemini({ url: `${baseUrl}/`, expectedSha256: ep.fingerprint, tofuStore });
    assert(r20.ok && r20.status === 20 && r20.tofuStatus === 'first_use', `Expected 20 first_use: ${JSON.stringify(r20)}`);
    assertEqual(r20.gemtext.headings.length, 2, 'Gemtext headings');
    assertEqual(r20.gemtext.links.length, 1, 'Gemtext links');
    assertEqual(r20.gemtext.listItems.length, 1, 'Gemtext list items');
    assertEqual(r20.gemtext.quotes.length, 1, 'Gemtext quotes');
    assertEqual(r20.gemtext.preformattedBlocks.length, 1, 'Gemtext pre blocks');

    const r10 = await gemini.fetchGemini({ url: `${baseUrl}/input`, tofuStore });
    assert(r10.ok && r10.status === 10 && r10.tofuStatus === 'matched' && r10.hasEmptyBody, 'Status 10 prompt');

    const r11 = await gemini.fetchGemini({ url: `${baseUrl}/secret`, tofuStore });
    assert(r11.ok && r11.status === 11 && r11.category === 'sensitive_input', 'Status 11 sensitive prompt');

    const r30 = await gemini.fetchGemini({ url: `${baseUrl}/redirect`, followRedirects: true, tofuStore });
    assert(r30.ok && r30.status === 20 && r30.hops === 1, 'Status 30 redirect follow');

    const r40 = await gemini.fetchGemini({ url: `${baseUrl}/temp-fail`, tofuStore });
    assert(r40.ok && r40.status === 40 && r40.category === 'temporary_failure', 'Status 40');

    const r51 = await gemini.fetchGemini({ url: `${baseUrl}/missing`, tofuStore });
    assert(r51.ok && r51.status === 51 && r51.category === 'permanent_failure', 'Status 51');

    const r60 = await gemini.fetchGemini({ url: `${baseUrl}/cert-required`, tofuStore });
    assert(r60.ok && r60.status === 60 && r60.category === 'client_cert_required', 'Status 60');

    // Negative 1: expectedSha256 mismatch
    const badPin = await gemini.fetchGemini({ url: `${baseUrl}/`, expectedSha256: '0'.repeat(64) });
    assert(!badPin.ok && badPin.error === 'tofu_mismatch', 'Mismatched expectedSha256 must be rejected');

    // Negative 2: TOFU store rejects cert swap on same host:port
    const swappedStore = new Map([[`${ep.host}:${ep.port}`, 'f'.repeat(64)]]);
    const swapRes = await gemini.fetchGemini({ url: `${baseUrl}/`, tofuStore: swappedStore });
    assert(!swapRes.ok && swapRes.error === 'tofu_mismatch', 'TOFU cert swap must be rejected');

    // Negative 3: redirect loop aborted cleanly
    const loopRes = await gemini.fetchGemini({ url: `${baseUrl}/loop`, followRedirects: true, maxRedirects: 3 });
    assert(!loopRes.ok && loopRes.error === 'too_many_redirects', 'Redirect loop must abort');

    // Negative 4: malformed response header
    assert(!gemini.parseGeminiResponse(Buffer.from('BADHEADER\r\n')).ok, 'Malformed Gemini header must fail');

    // Regression: UTF-8 ♛ clean in Gemini, while status 10/11 ESC meta is flagged!
    const gemUtf8 = gemini.parseGeminiResponse(Buffer.from('20 text/gemini\r\n# Chess ♛ ┛\n', 'utf8'));
    assert(gemUtf8.ok && !gemUtf8.hasAnsiEscape, 'UTF-8 ♛ must not trigger hasAnsiEscape in Gemini');
    const gemEscMeta = gemini.parseGeminiResponse(Buffer.from('11 \x1b[31mEnter password\x1b[0m\r\n', 'utf8'));
    assert(gemEscMeta.hasAnsiEscape, 'Status 11 meta with ESC 0x1B must set hasAnsiEscape=true');

    // Regression: tofuStore normalizes host.toLowerCase()
    const caseStore = new Map([[`localhost:${ep.port}`, 'e'.repeat(64)]]);
    const caseRes = await gemini.fetchGemini({ host: 'LOCALHOST', port: ep.port, url: `gemini://localhost:${ep.port}/`, tofuStore: caseStore });
    assert(!caseRes.ok && caseRes.error === 'tofu_mismatch', 'tofuStore must normalize host casing');

    // Regression: cross-port 30 redirect + malformed 30 redirect + slow-drip hard wall-clock deadline
    const cert2 = await gemini.generateSelfSignedCert(ep.certDir, 'localhost');
    const targetSrv = await gemini.createMockGeminiServer({
      cert: cert2.cert,
      key: cert2.key,
      handler: () => '20 text/gemini\r\n# Cross-Port Target Reached\n',
    });
    const redirSrv = await gemini.createMockGeminiServer({
      cert: cert2.cert,
      key: cert2.key,
      handler(reqUrl, { socket }) {
        const u = new URL(reqUrl);
        if (u.pathname === '/bad-redir') return '30 http://[::1\r\n';
        if (u.pathname === '/cross') return `30 gemini://127.0.0.1:${targetSrv.port}/dest\r\n`;
        if (u.pathname === '/drip') {
          socket.write('20 text/gemini\r\n');
          return new Promise((resolve) => {
            const iv = setInterval(() => {
              if (!socket.destroyed) socket.write('# drip\n');
            }, 100);
            const done = () => {
              clearInterval(iv);
              resolve(null);
            };
            socket.once('close', done);
            socket.once('error', done);
          });
        }
        return '20 text/gemini\r\n# Origin\n';
      },
    });
    try {
      const badRedir = await gemini.fetchGemini({ url: `gemini://127.0.0.1:${redirSrv.port}/bad-redir`, followRedirects: true });
      assert(!badRedir.ok && badRedir.error === 'invalid_redirect_url', `Invalid redirect must return structured error: ${JSON.stringify(badRedir)}`);

      const crossRedir = await gemini.fetchGemini({ url: `gemini://127.0.0.1:${redirSrv.port}/cross`, followRedirects: true });
      assert(crossRedir.ok && crossRedir.bodyText.includes('Cross-Port Target Reached'), `Cross-port redirect must hit target server: ${JSON.stringify(crossRedir)}`);

      const t0 = Date.now();
      const dripGem = await gemini.fetchGemini({ url: `gemini://127.0.0.1:${redirSrv.port}/drip`, timeoutMs: 300 });
      const elapsed = Date.now() - t0;
      assert(!dripGem.ok && dripGem.error === 'timeout' && elapsed < 1200, `Slow-drip Gemini must enforce hard deadline: ${JSON.stringify(dripGem)} elapsed=${elapsed}`);
    } finally {
      await redirSrv.close();
      await targetSrv.close();
    }

    // Regression (Iter 3): IPv6 literal hostname direct request + 30 redirect + normalized TOFU key
    const v6Target = await gemini.createMockGeminiServer({
      cert: cert2.cert,
      key: cert2.key,
      host: '::1',
      handler: () => '20 text/gemini\r\n# IPv6 Literal Target Reached\n',
    });
    const v6Redir = await gemini.createMockGeminiServer({
      cert: cert2.cert,
      key: cert2.key,
      host: '::1',
      handler: () => `30 gemini://[::1]:${v6Target.port}/target\r\n`,
    });
    try {
      const v6Tofu = new Map();
      const v6Direct = await gemini.fetchGemini({ url: `gemini://[::1]:${v6Target.port}/`, tofuStore: v6Tofu });
      assert(v6Direct.ok && v6Direct.status === 20 && v6Direct.bodyText.includes('IPv6 Literal Target Reached'), `IPv6 literal direct Gemini must succeed: ${JSON.stringify(v6Direct)}`);
      assert(v6Tofu.has(`[::1]:${v6Target.port}`), 'IPv6 TOFU store key must be normalized as [::1]:port');

      const v6Follow = await gemini.fetchGemini({ url: `gemini://[::1]:${v6Redir.port}/start`, followRedirects: true, tofuStore: v6Tofu });
      assert(v6Follow.ok && v6Follow.hops === 1 && v6Follow.bodyText.includes('IPv6 Literal Target Reached'), `IPv6 literal redirect Gemini must succeed: ${JSON.stringify(v6Follow)}`);

      // Regression (Iter 4): non-canonical IPv6 host (0:0:0:0:0:0:0:1) MUST hit the same canonical [::1]:port TOFU pin
      const v6PinnedMismatch = new Map([[`[::1]:${v6Target.port}`, 'a'.repeat(64)]]);
      const v6ExpandedRes = await gemini.fetchGemini({
        host: '0:0:0:0:0:0:0:1',
        port: v6Target.port,
        url: `gemini://[::1]:${v6Target.port}/`,
        tofuStore: v6PinnedMismatch,
      });
      assert(
        !v6ExpandedRes.ok && v6ExpandedRes.error === 'tofu_mismatch' && v6PinnedMismatch.size === 1,
        `Expanded IPv6 host must canonicalize to [::1]:port and reject TOFU mismatch: ${JSON.stringify(v6ExpandedRes)}`,
      );

      // Regression (Iter 4): empty-host URL/redirect, port 0, and invalid ports MUST fail structured (zero fallback / zero uncaught ERR_SOCKET_BAD_PORT)
      const emptyHostRes = await gemini.fetchGemini({ url: 'gemini:///path', timeoutMs: 300 });
      assert(!emptyHostRes.ok && emptyHostRes.error === 'invalid_url', `Empty-host Gemini URL must return invalid_url: ${JSON.stringify(emptyHostRes)}`);
      const portZeroRes = await gemini.fetchGemini({ url: 'gemini://[::1]:0/', timeoutMs: 300 });
      assert(!portZeroRes.ok && portZeroRes.error === 'invalid_port', `Port 0 Gemini URL must return invalid_port: ${JSON.stringify(portZeroRes)}`);
      for (const badPort of [99999, -1, 0, 'notaport']) {
        const badPortRes = await gemini.fetchGemini({ host: '::1', port: badPort, url: 'gemini://[::1]:1965/', timeoutMs: 300 });
        assert(!badPortRes.ok && badPortRes.error === 'invalid_port', `Bad explicit port ${badPort} must return invalid_port without throwing: ${JSON.stringify(badPortRes)}`);
      }
      for (const badTimeout of [0, -5, Number.NaN, Number.POSITIVE_INFINITY, '300']) {
        const badTimeoutRes = await gemini.fetchGemini({ url: 'gemini://[::1]:1965/', timeoutMs: badTimeout });
        assert(!badTimeoutRes.ok && badTimeoutRes.error === 'invalid_timeout', `Bad timeoutMs must return invalid_timeout: ${JSON.stringify(badTimeoutRes)}`);
      }
      const badServernameRes = await gemini.fetchGemini({ url: 'gemini://[::1]:1965/', servername: 123, timeoutMs: 300 });
      assert(!badServernameRes.ok && badServernameRes.error === 'invalid_servername', `Non-string servername must return invalid_servername: ${JSON.stringify(badServernameRes)}`);
      const v6EmptyRedirSrv = await gemini.createMockGeminiServer({
        cert: cert2.cert,
        key: cert2.key,
        host: '::1',
        handler: () => '30 gemini:///secret\r\n',
      });
      try {
        const emptyRedirRes = await gemini.fetchGemini({ url: `gemini://[::1]:${v6EmptyRedirSrv.port}/`, followRedirects: true, timeoutMs: 500 });
        assert(!emptyRedirRes.ok && emptyRedirRes.error === 'invalid_redirect_url', `Empty-host redirect must return invalid_redirect_url: ${JSON.stringify(emptyRedirRes)}`);
      } finally {
        await v6EmptyRedirSrv.close();
      }
    } finally {
      await v6Redir.close();
      await v6Target.close();
    }

    return { fingerprintPrefix: ep.fingerprint.slice(0, 12) };
  }));

  // 7. Telnet Probe (positive IAC/NAWS/TTYPE + negative plaintext gate)
  checks.push(await runCheck('probe.telnet.positive_iac_naws_and_plaintext_gate', async () => {
    const ep = compliantCtx.endpoints.telnet;
    const res = await telnet.connectTelnet({
      host: ep.host,
      port: ep.port,
      cols: 100,
      rows: 32,
      termType: 'xterm-256color',
      inputs: ['hello telnet'],
    });
    assert(res.ok && res.nawsSent, `Telnet NAWS negotiation must succeed: ${JSON.stringify(res.error)}`);
    assert(res.text.includes('WELCOME ID-TELNET'), 'Welcome banner received');
    assert(res.text.includes('NAWS=100x32'), `Server must receive 100x32 NAWS: ${res.text}`);
    assert(res.text.includes('TTYPE=xterm-256color'), `Server must receive TTYPE: ${res.text}`);
    assert(res.text.includes('ECHO:hello telnet'), `Server must echo line: ${res.text}`);
    assert(!res.hasAnsiEscape, 'NVT line mode output must have zero ESC bytes');

    // RFC 1073 0xFF byte doubling in NAWS + split-chunk stream parsing
    const naws255 = telnet.encodeNaws(255, 24);
    const parser = new telnet.TelnetStreamParser();
    for (const byte of naws255) parser.feed(Buffer.from([byte]));
    assertEqual(parser.commands.length, 1);
    assertEqual((parser.commands[0].payload[0] << 8) | parser.commands[0].payload[1], 255, '0xFF doubled NAWS width must decode to 255');

    // Negative (#13929 Q4): non-loopback plaintext Telnet refused BEFORE socket connect!
    const blocked = await telnet.connectTelnet({ host: '198.51.100.10', port: 23 });
    assert(!blocked.ok && blocked.error === 'plaintext_gate_refused', 'Non-loopback plaintext Telnet must be refused by default');

    // Regression (#13929 Q4): spoofed `127.*` hostnames MUST be refused!
    for (const spoofHost of ['127.evil.com', '127.0.0.1.nip.io', '127.example.com', '127.999.999.999']) {
      const g = telnet.checkPlaintextGate(spoofHost);
      assert(!g.allowed && !g.isLoopback, `Spoofed hostname ${spoofHost} must NOT pass loopback gate`);
    }
    assert(telnet.checkPlaintextGate('127.0.0.2').allowed, 'Valid 127.0.0.2 IPv4 loopback permitted');

    // Regression: truncated/dangling IAC at EOF reported in malformed[]
    const trunc1 = telnet.parseTelnetStream(Buffer.from([0x41, 0xff]));
    const trunc2 = telnet.parseTelnetStream(Buffer.from([0x41, 0xff, 0xfd]));
    const truncSb = telnet.parseTelnetStream(Buffer.from([0xff, 0xfa, 0x1f, 0x00, 0x50]));
    assert(trunc1.malformed.length === 1 && trunc2.malformed.length === 1 && truncSb.malformed.length === 1, 'Truncated IAC/SB at EOF must be flagged as malformed');

    // Regression: clean UTF-8 ♛ in Telnet data has hasAnsiEscape === false
    assert(scanEscBytes(telnet.parseTelnetStream(Buffer.from('Chess ♛ ┛\r\n', 'utf8')).dataBytes).clean, 'UTF-8 ♛ must be clean in Telnet');

    // Explicit overlay tunnel passes plaintext gate check
    const overlayGate = telnet.checkPlaintextGate('198.51.100.10', { overlayTunnel: true });
    assert(overlayGate.allowed && overlayGate.reason === 'overlay_tunnel', 'Overlay tunnel permitted');
    return { nawsVerified: '100x32' };
  }));

  // 8. SSH Probe (positive banner+KEXINIT + PTY + keygen + negative checks)
  checks.push(await runCheck('probe.ssh.positive_banner_pty_and_negative_checks', async () => {
    const ep = compliantCtx.endpoints.ssh;
    const bannerRes = await ssh.probeSshBanner({ host: ep.host, port: ep.port });
    assert(bannerRes.ok && bannerRes.protocolVersion === '2.0' && bannerRes.kexInitSeen, `SSH banner + KEXINIT expected: ${JSON.stringify(bannerRes)}`);

    // Real Python 3.12 stdlib PTY helper verification (checks real TIOCSWINSZ size + raw output)
    const ptyRes = await ssh.runPtyCommand({
      command: 'python3',
      args: ['-c', 'import os; sz = os.get_terminal_size(); print(f"PTY={sz.columns}x{sz.lines}")'],
      cols: 92,
      rows: 28,
    });
    assert(ptyRes.ok && ptyRes.stdoutText.includes('PTY=92x28'), `PTY dimensions mismatch: ${ptyRes.stdoutText}`);
    ssh.assertZeroEscBytes(Buffer.from('plain text display mode output\n', 'utf8'), 'ID_DISPLAY=text');

    // Ephemeral Ed25519 key generation
    const keyDir = path.join(workRoot, 'ssh-keys');
    fs.mkdirSync(keyDir, { recursive: true });
    const keypair = await ssh.generateEphemeralEd25519Key(keyDir);
    assert(fs.existsSync(keypair.privateKeyPath) && keypair.publicKeyLine.startsWith('ssh-ed25519 '), 'Ed25519 keygen');

    // Negative 1: non-SSH banner rejected
    const badSrv = await ssh.createMockSshBannerServer({ banner: 'HTTP/1.1 200 OK', sendKexInit: false });
    try {
      const badBanner = await ssh.probeSshBanner({ host: badSrv.host, port: badSrv.port });
      assert(!badBanner.ok && badBanner.error === 'invalid_ssh_banner', `Non-SSH banner must fail: ${JSON.stringify(badBanner)}`);
    } finally {
      await badSrv.close();
    }

    // Negative 2: ANSI alt-screen ESC leak caught by assertZeroEscBytes
    assertThrows(() => ssh.assertZeroEscBytes(Buffer.from('\x1b[?1049hhi\n', 'utf8')), 'ANSI_ESC_FORBIDDEN');

    // Regression: ESC in SSH banner comment rejected
    const escBannerSrv = await ssh.createMockSshBannerServer({ banner: 'SSH-2.0-test \x1b[31mred', sendKexInit: false });
    try {
      const escBannerRes = await ssh.probeSshBanner({ host: escBannerSrv.host, port: escBannerSrv.port });
      assert(!escBannerRes.ok && escBannerRes.error === 'banner_contains_escape', `ESC in SSH banner must fail: ${JSON.stringify(escBannerRes)}`);
    } finally {
      await escBannerSrv.close();
    }

    // Regression: bogus KEXINIT packet_length === 0 rejected
    const bogusKexSrv = net.createServer((sock) => {
      sock.write('SSH-2.0-bogus_kex\r\n');
      sock.once('data', () => {
        sock.write(Buffer.from([0, 0, 0, 0, 0, 20]));
      });
    });
    await new Promise((r) => bogusKexSrv.listen(0, '127.0.0.1', r));
    try {
      const bogusRes = await ssh.probeSshBanner({ host: '127.0.0.1', port: bogusKexSrv.address().port });
      assert(!bogusRes.ok && bogusRes.error === 'invalid_kexinit_packet' && !bogusRes.kexInitSeen, `packet_length=0 KEXINIT must fail: ${JSON.stringify(bogusRes)}`);
    } finally {
      bogusKexSrv.close();
    }

    // Regression: slow-drip SSH banner aborted by hard wall-clock deadline
    const dripSshSrv = net.createServer((sock) => {
      const chars = 'SSH-2.0-slow_drip_1.0\r\n';
      let idx = 0;
      const iv = setInterval(() => {
        if (!sock.destroyed && idx < chars.length) sock.write(chars[idx++]);
      }, 100);
      sock.on('close', () => clearInterval(iv));
      sock.on('error', () => clearInterval(iv));
    });
    await new Promise((r) => dripSshSrv.listen(0, '127.0.0.1', r));
    try {
      const t0 = Date.now();
      const dripRes = await ssh.probeSshBanner({ host: '127.0.0.1', port: dripSshSrv.address().port, timeoutMs: 300 });
      const elapsed = Date.now() - t0;
      assert(!dripRes.ok && dripRes.error === 'timeout' && elapsed < 1200, `Slow-drip SSH banner must enforce hard deadline: ${JSON.stringify(dripRes)} elapsed=${elapsed}`);
    } finally {
      dripSshSrv.close();
    }

    // Regression: runSshCommand to refused port with large stdinLines does NOT crash with EPIPE
    const sshEpipeRes = await ssh.runSshCommand({
      host: '127.0.0.1',
      port: 1,
      user: 'demo',
      stdinLines: Array.from({ length: 500 }, (_, i) => `cmd-${i}-${'a'.repeat(64)}`),
      timeoutMs: 3000,
    });
    assert(!sshEpipeRes.ok, 'SSH to closed port should return ok=false without EPIPE crash');

    return { banner: bannerRes.banner, pty: '92x28' };
  }));

  // 9. Rust Ephemeral Offline Cargo Probe (positive + 3 failure kinds + TOML parser)
  checks.push(await runCheck('probe.rust.ephemeral_offline_cargo_and_toml', async () => {
    const cacheDir = path.join(workRoot, 'rust-cache');
    const rustBuildTimeoutMs = Math.max(
      240000,
      Number.isFinite(compliantCtx.timeoutMs) ? compliantCtx.timeoutMs : 0,
    );
    const contractCode = `
use id_caps::{CAP_CLASS_TABLE_VERSION, CompositionMode, ImpurityKind, PurityClass, classify_capability, evaluate_composition};

fn main() {
    assert_eq!(CAP_CLASS_TABLE_VERSION, 3);
    assert_eq!(classify_capability("layout.self"), PurityClass::Pure);
    assert_eq!(classify_capability("layout.inspect.background"), PurityClass::Impure(ImpurityKind::AmbientRead));
    assert_eq!(classify_capability("unregistered.future.cap"), PurityClass::Impure(ImpurityKind::Unknown));

    let embedded = evaluate_composition(CompositionMode::Embed, true, false);
    assert!(embedded.parent_pure, "Embed must preserve pure parent");
    assert!(!embedded.allow_direct_ipc, "Embed must forbid direct IPC");

    let integrated = evaluate_composition(CompositionMode::Integrate, true, false);
    assert!(!integrated.parent_pure, "Integrate must propagate impurity");
    assert!(integrated.allow_direct_ipc, "Integrate permits direct IPC");

    println!("__PROBE_RESULT__:{{\\"version\\":3,\\"embed_isolated\\":true}}");
}
`;
    const okRes = await rust.runRustContractProbe({
      id: 'selftest-ok',
      repoRoot: compliantCtx.repoRoot,
      crateDeps: ['id-caps'],
      mainRs: contractCode,
      offline: true,
      timeoutMs: rustBuildTimeoutMs,
    });
    assert(okRes.ok && okRes.result?.version === 3 && okRes.result?.embed_isolated === true, `Compliant Rust probe failed: ${okRes.error}`);

    // Negative 1: MISSING_CRATE
    const missingRes = await rust.runRustContractProbe({
      id: 'selftest-missing',
      repoRoot: compliantCtx.repoRoot,
      crateDeps: ['id-platform-nonexistent'],
      mainRs: 'fn main() {}',
      cacheDir,
    });
    assert(!missingRes.ok && missingRes.failureKind === 'MISSING_CRATE', `Expected MISSING_CRATE, got ${missingRes.failureKind}`);

    // Negative 2: MISSING_PUBLIC_API
    const mutApiRepo = path.join(workRoot, 'rust-mut-api');
    buildSyntheticRustCrateFixture(mutApiRepo, { omitPurityClass: true });
    const apiRes = await rust.runRustContractProbe({
      id: 'selftest-missing-api',
      repoRoot: mutApiRepo,
      crateDeps: ['id-caps'],
      mainRs: contractCode,
      cacheDir,
      timeoutMs: rustBuildTimeoutMs,
    });
    assert(!apiRes.ok && apiRes.failureKind === 'MISSING_PUBLIC_API', `Expected MISSING_PUBLIC_API, got ${apiRes.failureKind}: ${apiRes.error}`);

    // Negative 3: ASSERTION_FAILED (Embed taints parent)
    const mutSemRepo = path.join(workRoot, 'rust-mut-sem');
    buildSyntheticRustCrateFixture(mutSemRepo, { embedTaintsParent: true });
    const semRes = await rust.runRustContractProbe({
      id: 'selftest-sem-fail',
      repoRoot: mutSemRepo,
      crateDeps: ['id-caps'],
      mainRs: contractCode,
      cacheDir,
      timeoutMs: rustBuildTimeoutMs,
    });
    assert(!semRes.ok && semRes.failureKind === 'ASSERTION_FAILED', `Expected ASSERTION_FAILED, got ${semRes.failureKind}`);

    // Negative 4: ASSERTION_FAILED (Unregistered cap fails open as Pure)
    const mutOpenRepo = path.join(workRoot, 'rust-mut-open');
    buildSyntheticRustCrateFixture(mutOpenRepo, { unknownFailsOpen: true });
    const openRes = await rust.runRustContractProbe({
      id: 'selftest-fail-open',
      repoRoot: mutOpenRepo,
      crateDeps: ['id-caps'],
      mainRs: contractCode,
      cacheDir,
      timeoutMs: rustBuildTimeoutMs,
    });
    assert(!openRes.ok && openRes.failureKind === 'ASSERTION_FAILED', `Expected ASSERTION_FAILED on fail-open cap, got ${openRes.failureKind}`);

    // parseAppToml positive check (including dotted table and multi-line array)
    const parsedToml = rust.parseAppToml(`
[app]
id = "chess" # inline comment
version = "0.1.0"

[interfaces.web]
route = "/chess"

[platforms]
supported = [
  "roc-world",
  "roc-web-wasm",
  "roc-stdio",
  "roc-html",
]
line_mode = true
`);
    assertEqual(parsedToml.app.id, 'chess');
    assertEqual(parsedToml.interfaces.web.route, '/chess');
    assertEqual(parsedToml.platforms.supported.length, 4);
    assertEqual(parsedToml.platforms.line_mode, true);
    assertEqual(Object.getPrototypeOf(parsedToml), null, 'TOML root must have null prototype');

    // Regression: strict parseAppToml rejects prototype pollution & all malformed TOML cases
    const badTomls = [
      ['prototype pollution', '[__proto__]\npolluted = true\n'],
      ['constructor key', '[constructor]\nx = 1\n'],
      ['unclosed double quote', '[app]\nid = "chess\n'],
      ['unclosed single quote', "[app]\nid = 'chess\n"],
      ['lone single quote', "[app]\nid = '\n"],
      ['trailing junk', '[app]\nid = "chess" extra_junk\n'],
      ['duplicate keys', '[app]\nid = "chess"\nid = "checkers"\n'],
      ['duplicate table', '[platforms]\nsupported = ["a"]\n[platforms]\nsupported = ["b"]\n'],
      ['unclosed table header', '[platforms\nsupported = ["a"]\n'],
      ['unclosed multiline array', '[platforms]\nsupported = [\n  "roc-world"\n'],
      ['array of tables', '[[items]]\nname = "a"\n'],
      ['pure garbage', 'totally invalid TOML {{{ ]]]\n'],
      ['unclosed inline table', '[platforms]\nmeta = { a = 1\n'],
    ];
    for (const [label, badToml] of badTomls) {
      assertThrows(() => rust.parseAppToml(badToml), 'TOML_PARSE_ERROR', `parseAppToml must reject ${label}`);
    }
    assertEqual(({}).polluted, undefined, 'Object.prototype must NEVER be polluted');

    // Regression: relative repoRoot resolves cleanly & null repoRoot returns MISSING_CRATE
    const relRepo = path.relative(process.cwd(), compliantCtx.repoRoot);
    const relRes = await rust.runRustContractProbe({
      id: 'selftest-rel-repo',
      repoRoot: relRepo,
      crateDeps: ['id-caps'],
      mainRs: 'fn main() { assert_eq!(id_caps::CAP_CLASS_TABLE_VERSION, 3); }',
      timeoutMs: rustBuildTimeoutMs,
    });
    assert(relRes.ok, `Relative repoRoot must compile cleanly: ${relRes.error}`);
    const nullRepoRes = await rust.runRustContractProbe({
      id: 'selftest-null-repo',
      repoRoot: null,
      crateDeps: ['id-caps'],
      mainRs: 'fn main() {}',
      cacheDir,
    });
    assert(!nullRepoRes.ok && nullRepoRes.failureKind === 'MISSING_CRATE', 'null repoRoot must classify as MISSING_CRATE');

    // Regression: spawnIdServe buffers split stdout chunks AND waits for world: browser + world ssh readiness
    // Use .cjs extension so Node executes cleanly even if TMPDIR is nested inside a "type": "module" directory
    const mockIdBin = path.join(workRoot, 'mock-id-serve.cjs');
    fs.writeFileSync(
      mockIdBin,
      `#!/usr/bin/env node
const parts = [
  'no', 'de: abcdef0123456789\\n',
  'web: http://127.0.0.1:41001\\n',
  'world: bro', 'wser http://127.0.0.1:41001/world\\n',
  'world ssh: po', 'rt 41002\\n',
  'world ssh host key: SHA256:mockhostkey123\\n',
];
let idx = 0;
const iv = setInterval(() => {
  if (idx < parts.length) {
    process.stdout.write(parts[idx++]);
  } else {
    clearInterval(iv);
  }
}, 15);
process.on('SIGTERM', () => process.exit(0));
setTimeout(() => {}, 10000);
`,
      { mode: 0o755 },
    );
    const mockServe = await rust.spawnIdServe({ binaryPath: mockIdBin, web: true, world: true, sshPort: 0, timeoutMs: 5000 });
    try {
      assertEqual(mockServe.nodeId, 'abcdef0123456789');
      assertEqual(mockServe.webUrl, 'http://127.0.0.1:41001');
      assertEqual(mockServe.worldBrowserUrl, 'http://127.0.0.1:41001/world');
      assertEqual(mockServe.sshPort, 41002);
      assertEqual(mockServe.sshHostKey, 'SHA256:mockhostkey123');
    } finally {
      await mockServe.stop();
    }

    // Regression (Iter 3): runCargoTest detached process-group timeout classifies as TIMEOUT with timedOut=true and zero orphan test binaries
    const slowRepo = path.join(workRoot, 'rust-cargo-timeout');
    const slowWs = path.join(slowRepo, 'pkgs', 'id');
    const slowCrate = path.join(slowWs, 'crates', 'id-slow');
    const slowTarget = path.join(workRoot, 'rust-cargo-timeout-target');
    fs.mkdirSync(path.join(slowCrate, 'src'), { recursive: true });
    fs.writeFileSync(
      path.join(slowWs, 'Cargo.toml'),
      '[workspace]\nmembers = ["crates/id-slow"]\nresolver = "2"\n',
      'utf8',
    );
    fs.writeFileSync(
      path.join(slowCrate, 'Cargo.toml'),
      '[package]\nname = "id-slow"\nversion = "0.1.0"\nedition = "2021"\n',
      'utf8',
    );
    fs.writeFileSync(
      path.join(slowCrate, 'src', 'lib.rs'),
      `#[test]
fn test_fast() { assert_eq!(2 + 2, 4); }
#[test]
fn test_hang() { std::thread::sleep(std::time::Duration::from_secs(15)); }
`,
      'utf8',
    );
    const fastCargoRes = await rust.runCargoTest({
      repoRoot: slowRepo,
      pkg: 'id-slow',
      testFilter: 'test_fast',
      targetDir: slowTarget,
      offline: true,
      timeoutMs: 30000,
    });
    assert(fastCargoRes.ok && fastCargoRes.timedOut === false, `Pre-compile test_fast must pass: ${fastCargoRes.error}`);
    const hangCargoRes = await rust.runCargoTest({
      repoRoot: slowRepo,
      pkg: 'id-slow',
      testFilter: 'test_hang',
      targetDir: slowTarget,
      offline: true,
      timeoutMs: 400,
    });
    assert(
      !hangCargoRes.ok && hangCargoRes.timedOut === true && hangCargoRes.failureKind === 'TIMEOUT',
      `Timed-out cargo test must set timedOut=true & failureKind=TIMEOUT, got ${JSON.stringify({ ok: hangCargoRes.ok, timedOut: hangCargoRes.timedOut, failureKind: hangCargoRes.failureKind })}`,
    );
    const orphanCheck = spawnSync('pgrep', ['-af', slowTarget], { encoding: 'utf8' });
    assertEqual(orphanCheck.stdout.trim(), '', `Zero orphan Rust test binaries may survive runCargoTest timeout, found: ${orphanCheck.stdout}`);

    // Regression (Iter 4): runRustContractProbe(null/invalid) returns INVALID_OPTIONS & timeout kills SIGTERM-ignoring null-stdio grandchildren!
    for (const badOpts of [null, undefined, 42, 'bad', []]) {
      const badProbeRes = await rust.runRustContractProbe(badOpts);
      assert(
        !badProbeRes.ok && badProbeRes.failureKind === 'INVALID_OPTIONS',
        `runRustContractProbe(${JSON.stringify(badOpts)}) must return INVALID_OPTIONS, got ${JSON.stringify(badProbeRes)}`,
      );
    }
    // Regression (Iter 5 / Rev2 Defect 4): Object.create(null) / Symbol timeoutMs must return INVALID_OPTIONS without throwing TypeError
    for (const exoticTimeout of [Object.create(null), Symbol('rust-timeout')]) {
      const badTimeoutRes = await rust.runRustContractProbe({ timeoutMs: exoticTimeout, mainRs: 'fn main() {}' });
      assert(
        !badTimeoutRes.ok && badTimeoutRes.failureKind === 'INVALID_OPTIONS',
        `runRustContractProbe exotic timeoutMs must return INVALID_OPTIONS without throwing, got ${JSON.stringify(badTimeoutRes)}`,
      );
    }
    const gcMarker = `E2E_SELFTEST_PROBE_GC_${process.pid}_${Date.now()}`;
    const gcProbeCode = `
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;
fn main() {
    let mut child = Command::new("python3")
        .args(["-c", "import signal, time; signal.signal(signal.SIGTERM, signal.SIG_IGN); time.sleep(30)", "${gcMarker}"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn python3 grandchild");
    let _ = child.wait();
    thread::sleep(Duration::from_secs(30));
}
`;
    const gcProbeRes = await rust.runRustContractProbe({
      id: 'selftest-gc-timeout',
      crateDeps: {},
      mainRs: gcProbeCode,
      cacheDir,
      offline: true,
      timeoutMs: 1200,
    });
    assert(
      !gcProbeRes.ok && gcProbeRes.failureKind === 'TIMEOUT' && gcProbeRes.timedOut === true,
      `runRustContractProbe grandchild timeout must classify as TIMEOUT: ${JSON.stringify({ ok: gcProbeRes.ok, failureKind: gcProbeRes.failureKind, timedOut: gcProbeRes.timedOut })}`,
    );
    const probeGcCheck = spawnSync('pgrep', ['-af', gcMarker], { encoding: 'utf8' });
    assertEqual(probeGcCheck.stdout.trim(), '', `Zero SIGTERM-ignoring grandchildren may survive runRustContractProbe timeout, found: ${probeGcCheck.stdout}`);

    return { toolchain: rust.detectPinnedToolchain(compliantCtx.repoRoot) };
  }));

  // 10. Git, Conform, DCO, Manifest, Drive Parity & Read-Only git am Replay (positive + ALL 20 mutations!)
  checks.push(await runCheck('probe.git_drive.positive_full_pipeline', async () => {
    const gf = compliantCtx.targets.gitFixture;
    const conform = git_drive.parseConformYaml(CANONICAL_CONFORM_YAML);
    assert(conform.ok && conform.policy.maxHeaderLength === 89 && !conform.policy.scopes.has('agents'), 'conform parser');

    const range = git_drive.verifyCommitsConformAndDco(gf.repoDir, {
      baseRef: 'main',
      headRef: 'feat/id-multiplatform-suite',
    });
    assertNoViolations(range, 'compliant commit range');
    assertEqual(range.data.commits.length, 4);

    const fpDir = path.join(workRoot, 'fp-check');
    const fp = git_drive.generateFormatPatches(gf.repoDir, {
      baseRef: 'main',
      headRef: 'feat/id-multiplatform-suite',
      outDir: fpDir,
      expectedCommits: range.data.commits,
    });
    assertNoViolations(fp, 'format-patch generation');
    assertEqual(fp.patches.length, 4);

    const manifestRes = git_drive.verifyPrSeriesManifest({
      repoPath: gf.repoDir,
      baseRef: 'main',
      headRef: 'feat/id-multiplatform-suite',
      manifestJsonPath: gf.manifestJsonPath,
      manifestMdPath: gf.manifestMdPath,
      expectedCommits: range.data.commits,
      expectedPatches: fp.patches,
    });
    assertNoViolations(manifestRes, 'PR_SERIES_MANIFEST');

    const localDriveRes = git_drive.verifyDriveParity({
      expectedPatches: fp.patches,
      mode: 'local-dir',
      drivePath: gf.driveMirrorDir,
      verifySha256: true,
    });
    assertNoViolations(localDriveRes, 'local-dir Drive parity + SHA256');

    const mockDriveRes = git_drive.verifyDriveParity({
      expectedPatches: fp.patches,
      mode: 'mock-json',
      drivePath: gf.driveListingJsonPath,
    });
    assertNoViolations(mockDriveRes, 'mock-json Drive parity');

    const replayRes = git_drive.verifyReadOnlyGitAmReplay({
      repoPath: gf.repoDir,
      baseRef: 'main',
      headRef: 'feat/id-multiplatform-suite',
      patchPaths: fp.patches.map((p) => p.fullPath),
    });
    assertNoViolations(replayRes, 'read-only alternates git am replay');
    assert(replayRes.data.treeMatches && replayRes.data.appliedCount === 4, 'replayed tree matches HEAD^{tree}');
    return { commits: 4, replayedTreeSha: replayRes.data.replayedTreeSha.slice(0, 12) };
  }));

  checks.push(await runCheck('probe.git_drive.negative_20_mutations', async () => {
    const gf = compliantCtx.targets.gitFixture;
    const policy = git_drive.parseConformYaml(CANONICAL_CONFORM_YAML).policy;

    // M1: missing_dco
    assertHasViolation(git_drive.validateCommitDco('feat(id): no signoff\n\nJust body.'), 'DCO_MISSING', 'M1');

    // M2: dco_in_prose_only (Signed-off-by in body followed by non-trailer prose paragraph)
    assertHasViolation(
      git_drive.validateCommitDco('feat(id): fake dco\n\nSigned-off-by: Alice <a@b.com>\n\nTrailing prose paragraph.'),
      'DCO_MISSING',
      'M2',
    );

    // M3: malformed_dco_email
    assertHasViolation(
      git_drive.validateCommitDco('feat(id): bad email\n\nSigned-off-by: Alice <not-an-email>'),
      'DCO_MALFORMED',
      'M3',
    );

    // M4: disallowed_scope_agents
    assertHasViolation(
      { ok: false, violations: git_drive.validateCommitHeader('docs(agents): add lane rules', policy) },
      'CONFORM_DISALLOWED_SCOPE',
      'M4',
    );

    // M5: header_length_90 (exact 1 over 89)
    const header90 = 'docs: ' + 'a'.repeat(84);
    assertEqual([...header90].length, 90);
    assertHasViolation(
      { ok: false, violations: git_drive.validateCommitHeader(header90, policy) },
      'CONFORM_HEADER_TOO_LONG',
      'M5',
    );

    // M6: disallowed_type
    assertHasViolation(
      { ok: false, violations: git_drive.validateCommitHeader('wip(id): scratch commit', policy) },
      'CONFORM_DISALLOWED_TYPE',
      'M6',
    );

    // M7: empty_scope_parens
    assertHasViolation(
      { ok: false, violations: git_drive.validateCommitHeader('feat(): empty scope', policy) },
      'CONFORM_EMPTY_SCOPE',
      'M7',
    );

    // M8: merge_commit_in_range
    const mergeRepo = path.join(workRoot, 'mut-merge-repo');
    fs.cpSync(gf.repoDir, mergeRepo, { recursive: true });
    gitIn(mergeRepo, ['checkout', '-q', '-b', 'side-branch', 'main']);
    fs.writeFileSync(path.join(mergeRepo, 'side.txt'), 'side\n');
    gitIn(mergeRepo, ['add', 'side.txt']);
    gitIn(mergeRepo, ['-c', 'commit.gpgsign=false', 'commit', '-q', '-s', '-m', 'chore(repo): side branch file']);
    gitIn(mergeRepo, ['checkout', '-q', 'feat/id-multiplatform-suite']);
    gitIn(mergeRepo, ['-c', 'commit.gpgsign=false', 'merge', '--no-ff', '-q', '-m', 'merge(repo): merge side branch\n\nSigned-off-by: Mutator <mutator@example.com>', 'side-branch']);
    assertHasViolation(
      git_drive.verifyCommitsConformAndDco(mergeRepo, { baseRef: 'main', headRef: 'feat/id-multiplatform-suite' }),
      'GIT_MERGE_COMMIT_FORBIDDEN',
      'M8',
    );

    // Manifest mutations M9..M15
    const baseManifest = JSON.parse(fs.readFileSync(gf.manifestJsonPath, 'utf8'));
    const baseMd = fs.readFileSync(gf.manifestMdPath, 'utf8');
    const runManifestMut = (name, mutJson, mutMd = (s) => s) => {
      const mDir = path.join(workRoot, `mut-${name}`);
      fs.mkdirSync(mDir, { recursive: true });
      const jPath = path.join(mDir, 'PR_SERIES_MANIFEST.json');
      const mdPath = path.join(mDir, 'PR_SERIES_MANIFEST.md');
      const cloned = structuredClone(baseManifest);
      mutJson(cloned);
      fs.writeFileSync(jPath, JSON.stringify(cloned, null, 2));
      fs.writeFileSync(mdPath, mutMd(baseMd));
      return git_drive.verifyPrSeriesManifest({
        repoPath: gf.repoDir,
        baseRef: 'main',
        headRef: 'feat/id-multiplatform-suite',
        manifestJsonPath: jPath,
        manifestMdPath: mdPath,
        expectedCommits: gf.commits,
        expectedPatches: gf.patches,
      });
    };

    // M9: manifest_orphan_commit
    assertHasViolation(
      runManifestMut('orphan', (m) => { m.prs[1].patch_end = 3; m.prs[1].commits.pop(); }),
      'MANIFEST_ORPHAN_COMMITS',
      'M9',
    );

    // M10: manifest_overlapping_range
    assertHasViolation(
      runManifestMut('overlap', (m) => { m.prs[1].patch_start = 2; }),
      'MANIFEST_RANGE_OVERLAP',
      'M10',
    );

    // M11: manifest_gap_in_range
    assertHasViolation(
      runManifestMut('gap', (m) => { m.prs[0].patch_end = 1; m.prs[0].commits.pop(); }),
      'MANIFEST_RANGE_GAP',
      'M11',
    );

    // M12: manifest_wrong_sha
    assertHasViolation(
      runManifestMut('wrong-sha', (m) => {
        const s = m.prs[0].commits[1].sha;
        m.prs[0].commits[1].sha = (s[0] === '0' ? '1' : '0') + s.slice(1);
      }),
      'MANIFEST_COMMIT_SHA_MISMATCH',
      'M12',
    );

    // M13: manifest_forward_dep
    assertHasViolation(
      runManifestMut('fwd-dep', (m) => { m.prs[0].dependencies = ['PR-02']; }),
      'MANIFEST_INVALID_DEPENDENCY',
      'M13',
    );

    // M14: manifest_missing_feature30
    assertHasViolation(
      runManifestMut('no-f30', (m) => { m.out_of_scope_triage = []; }),
      'MANIFEST_FEATURE30_TRIAGE_MISSING',
      'M14',
    );

    // M15: manifest_md_drift
    assertHasViolation(
      runManifestMut('md-drift', () => {}, (md) => md.replaceAll(gf.patches[2].filename, 'REMOVED')),
      'MANIFEST_MD_DRIFT',
      'M15',
    );

    // Drive parity mutations M16..M19
    const baseEntries = JSON.parse(fs.readFileSync(gf.driveListingJsonPath, 'utf8'));

    // M16: drive_stale_patch
    assertHasViolation(
      git_drive.verifyDriveParity({
        expectedPatches: gf.patches,
        driveEntries: [...baseEntries, { id: 'stale-99', name: '0099-stale-old-commit.patch', size: '123' }],
      }),
      'DRIVE_STALE_PATCH',
      'M16',
    );

    // M17: drive_missing_patch
    assertHasViolation(
      git_drive.verifyDriveParity({
        expectedPatches: gf.patches,
        driveEntries: baseEntries.filter((e) => e.name !== gf.patches[1].filename),
      }),
      'DRIVE_MISSING_PATCH',
      'M17',
    );

    // M18: drive_duplicate_name
    assertHasViolation(
      git_drive.verifyDriveParity({
        expectedPatches: gf.patches,
        driveEntries: [...baseEntries, { id: 'dup-1', name: gf.patches[0].filename, size: String(gf.patches[0].size) }],
      }),
      'DRIVE_DUPLICATE_FILENAME',
      'M18',
    );

    // M19: drive_size_mismatch
    assertHasViolation(
      git_drive.verifyDriveParity({
        expectedPatches: gf.patches,
        driveEntries: baseEntries.map((e) => (
          e.name === gf.patches[0].filename ? { ...e, size: String(Number(e.size) + 1) } : e
        )),
      }),
      'DRIVE_PATCH_SIZE_MISMATCH',
      'M19',
    );

    // M20: corrupt_patch_am_fail
    const corruptDir = path.join(workRoot, 'mut-corrupt-patches');
    fs.mkdirSync(corruptDir, { recursive: true });
    const copiedPatches = gf.patches.map((p) => {
      const dst = path.join(corruptDir, p.filename);
      fs.copyFileSync(p.fullPath, dst);
      return dst;
    });
    // Corrupt hunk in patch 1
    const origP1 = fs.readFileSync(copiedPatches[0], 'utf8');
    fs.writeFileSync(copiedPatches[0], origP1.replace('@@ -0,0 +1 @@', '@@ -99,5 +99,6 @@\n nonexistent-context-line'), 'utf8');
    assertHasViolation(
      git_drive.verifyReadOnlyGitAmReplay({
        repoPath: gf.repoDir,
        baseRef: 'main',
        headRef: 'feat/id-multiplatform-suite',
        patchPaths: copiedPatches,
      }),
      'REPLAY_AM_FAILED',
      'M20',
    );

    // Regression M21: parseConformYaml with column-0 `#` comment preserves all remaining scopes!
    const col0Conform = CANONICAL_CONFORM_YAML.replace('          - id\n', '# col-0 comment inside scopes\n          - id\n');
    const col0Res = git_drive.parseConformYaml(col0Conform);
    assert(col0Res.ok && col0Res.policy.scopes.has('id') && col0Res.policy.scopes.size >= 30, 'col-0 # comment must not truncate scopes');

    // Regression M22: validateCommitDco accepts Git # issue trailers above Signed-off-by
    const issueTrailerDco = git_drive.validateCommitDco('feat(id): chess\n\nAdds chess.\n\nFixes #14862\nRefs #13880\nSigned-off-by: Alice Smith <alice@example.com>\n');
    assert(issueTrailerDco.ok && issueTrailerDco.signoffs.length === 1, 'Fixes #N / Refs #N trailers above Signed-off-by must PASS');

    // Regression M23: validateCommitDco rejects folded continuation after Signed-off-by & indented non-trailer lines
    assertHasViolation(
      git_drive.validateCommitDco('feat(id): sneaky\n\nSigned-off-by: Alice <alice@example.com>\n  some indented extra text\n'),
      'DCO_MALFORMED',
      'M23a folded SOB continuation',
    );
    assertHasViolation(
      git_drive.validateCommitDco('feat(id): sneaky\n\n  indented prose before sob\nSigned-off-by: Alice <alice@example.com>\n'),
      'DCO_MISSING',
      'M23b indented prose before SOB',
    );

    // Regression M24: verifyDriveParity({ verifySha256: true }) emits DRIVE_SHA256_UNAVAILABLE instead of silent skip
    assertHasViolation(
      git_drive.verifyDriveParity({
        expectedPatches: gf.patches,
        mode: 'mock-json',
        drivePath: gf.driveListingJsonPath,
        verifySha256: true,
      }),
      'DRIVE_SHA256_UNAVAILABLE',
      'M24 unavailable sha256',
    );

    // Regression M25: verifyPrSeriesManifest guards null root / null PR / null commit without TypeError
    const nullDir = path.join(workRoot, 'mut-null-manifest');
    fs.mkdirSync(nullDir, { recursive: true });
    const nullMd = path.join(nullDir, 'PR_SERIES_MANIFEST.md');
    fs.writeFileSync(nullMd, baseMd, 'utf8');
    const nullRootJson = path.join(nullDir, 'null-root.json');
    fs.writeFileSync(nullRootJson, 'null', 'utf8');
    assertHasViolation(
      git_drive.verifyPrSeriesManifest({ manifestJsonPath: nullRootJson, manifestMdPath: nullMd }),
      'MANIFEST_JSON_INVALID',
      'M25a null root',
    );
    const nullPrJson = path.join(nullDir, 'null-pr.json');
    fs.writeFileSync(nullPrJson, JSON.stringify({ ...baseManifest, prs: [null] }), 'utf8');
    assertHasViolation(
      git_drive.verifyPrSeriesManifest({ manifestJsonPath: nullPrJson, manifestMdPath: nullMd }),
      'MANIFEST_PR_INVALID',
      'M25b null PR entry',
    );
    const nullCommitManifest = structuredClone(baseManifest);
    nullCommitManifest.prs[0].commits[0] = null;
    const nullCommitJson = path.join(nullDir, 'null-commit.json');
    fs.writeFileSync(nullCommitJson, JSON.stringify(nullCommitManifest), 'utf8');
    assertHasViolation(
      git_drive.verifyPrSeriesManifest({ manifestJsonPath: nullCommitJson, manifestMdPath: nullMd }),
      'MANIFEST_COMMIT_ENTRY_INVALID',
      'M25c null commit entry',
    );

    // Regression M26: invalid refs in generateFormatPatches and verifyReadOnlyGitAmReplay return structured violations
    assertHasViolation(
      git_drive.generateFormatPatches(gf.repoDir, { baseRef: 'nonexistent-ref', headRef: 'HEAD', outDir: path.join(workRoot, 'fp-badref') }),
      'GIT_REF_INVALID',
      'M26a format-patch bad ref',
    );
    assertHasViolation(
      git_drive.verifyReadOnlyGitAmReplay({ repoPath: gf.repoDir, baseRef: 'nonexistent-ref', headRef: 'HEAD', patchPaths: copiedPatches }),
      'GIT_REF_INVALID',
      'M26b replay bad ref',
    );

    // Regression M27 (Iter 3): direct null/non-object options across all exported functions return structured violations (zero uncaught TypeError!)
    assertHasViolation(git_drive.verifyPrSeriesManifest(null), 'INVALID_OPTIONS', 'M27a manifest null opts');
    assertHasViolation(git_drive.verifyDriveParity(null), 'INVALID_OPTIONS', 'M27b driveParity null opts');
    assertHasViolation(git_drive.verifyReadOnlyGitAmReplay(null), 'INVALID_OPTIONS', 'M27c replay null opts');
    assertHasViolation(git_drive.fetchDriveEntries(null), 'INVALID_OPTIONS', 'M27d fetchDriveEntries null opts');
    assertHasViolation(git_drive.generateFormatPatches(gf.repoDir, null), 'INVALID_OPTIONS', 'M27e formatPatches null opts');
    assertHasViolation(git_drive.verifyCommitsConformAndDco(gf.repoDir, null), 'INVALID_OPTIONS', 'M27f commits null opts');

    // Regression M28 (Iter 3): directory paths (EISDIR) and null patchPaths elements return structured violations
    assertHasViolation(
      git_drive.verifyPrSeriesManifest({ manifestJsonPath: workRoot, manifestMdPath: workRoot }),
      'MANIFEST_JSON_INVALID',
      'M28a manifestJsonPath is dir',
    );
    assertHasViolation(
      git_drive.verifyPrSeriesManifest({ manifestJsonPath: gf.manifestJsonPath, manifestMdPath: workRoot }),
      'MANIFEST_MD_INVALID',
      'M28b manifestMdPath is dir',
    );
    assertHasViolation(
      git_drive.verifyReadOnlyGitAmReplay({
        repoPath: gf.repoDir,
        baseRef: 'main',
        headRef: 'feat/id-multiplatform-suite',
        patchPaths: [null],
      }),
      'REPLAY_PATCH_PATH_INVALID',
      'M28c patchPaths [null]',
    );

    // Regression M29 (Iter 3): verifyDriveParity({ verifySha256: true }) when expectedPatches omits sha256 MUST fail (not silently pass!)
    const patchesWithoutExpectedSha = gf.patches.map(({ sha256: _omit, ...rest }) => rest);
    assertHasViolation(
      git_drive.verifyDriveParity({
        expectedPatches: patchesWithoutExpectedSha,
        mode: 'local-dir',
        drivePath: gf.driveMirrorDir,
        verifySha256: true,
      }),
      'DRIVE_SHA256_MISSING_EXPECTED',
      'M29 missing expected sha256 with verifySha256=true',
    );

    // Regression M30 (Iter 4): fetchDriveEntries / verifyDriveParity reject undefined opts & live empty branchName/driveRepoName BEFORE querying live Drive!
    assertHasViolation(git_drive.fetchDriveEntries(undefined), 'INVALID_OPTIONS', 'M30a fetchDriveEntries(undefined)');
    assertHasViolation(git_drive.verifyDriveParity(undefined), 'INVALID_OPTIONS', 'M30b verifyDriveParity(undefined)');
    assertHasViolation(git_drive.fetchDriveEntries({ mode: 'live' }), 'DRIVE_BRANCH_MISSING', 'M30c live missing branchName');
    assertHasViolation(git_drive.fetchDriveEntries({ mode: 'live', branchName: '' }), 'DRIVE_BRANCH_MISSING', 'M30d live empty branchName');
    assertHasViolation(git_drive.fetchDriveEntries({ mode: 'live', branchName: '   ' }), 'DRIVE_BRANCH_MISSING', 'M30e live whitespace branchName');
    assertHasViolation(git_drive.fetchDriveEntries({ mode: 'live', driveRepoName: '', branchName: 'feat/x' }), 'DRIVE_REPO_MISSING', 'M30f live empty driveRepoName');
    assertHasViolation(git_drive.verifyDriveParity({ mode: 'live', expectedPatches: gf.patches }), 'DRIVE_BRANCH_MISSING', 'M30g verifyDriveParity live missing branchName');

    // Regression M31 (Iter 4): expectedCommits=[null], expectedBaseSha=123, EISDIR .patch dir, Array policy, null-proto/Symbol inputs
    assertHasViolation(
      git_drive.verifyPrSeriesManifest({
        repoPath: gf.repoDir,
        manifestJsonPath: gf.manifestJsonPath,
        manifestMdPath: gf.manifestMdPath,
        expectedCommits: [null],
      }),
      'INVALID_OPTIONS',
      'M31a expectedCommits [null]',
    );
    assertHasViolation(
      git_drive.verifyPrSeriesManifest({
        manifestJsonPath: gf.manifestJsonPath,
        manifestMdPath: gf.manifestMdPath,
        expectedBaseSha: 123,
        expectedCommits: gf.commits,
        expectedPatches: gf.patches,
      }),
      'INVALID_OPTIONS',
      'M31b expectedBaseSha non-string',
    );
    const eisdirOut = path.join(workRoot, 'fp-eisdir-out');
    fs.mkdirSync(path.join(eisdirOut, '9999-sneaky.patch'), { recursive: true });
    assertHasViolation(
      git_drive.generateFormatPatches(gf.repoDir, {
        baseRef: 'main',
        headRef: 'feat/id-multiplatform-suite',
        outDir: eisdirOut,
      }),
      'PATCH_ENTRY_NOT_FILE',
      'M31c .patch directory in outDir must not throw EISDIR',
    );
    assertEqual(
      git_drive.validateCommitHeader('feat(id): array policy ok', { types: ['feat'], scopes: ['id'] }).length,
      0,
      'M31d validateCommitHeader must accept Array policy.types/scopes',
    );
    assertHasViolation(
      { ok: false, violations: git_drive.validateCommitHeader('feat(id): bad policy', { types: 42 }) },
      'CONFORM_POLICY_INVALID',
      'M31e invalid non-iterable policy.types',
    );
    assertHasViolation(git_drive.parseConformYaml(Object.create(null)), 'CONFORM_PARSE_ERROR', 'M31f parseConformYaml(null-proto)');
    assertHasViolation(git_drive.parseConformYaml(Symbol('x')), 'CONFORM_PARSE_ERROR', 'M31g parseConformYaml(Symbol)');
    assertHasViolation(
      { ok: false, violations: git_drive.validateCommitHeader(Object.create(null), null) },
      'CONFORM_INVALID_SYNTAX',
      'M31h validateCommitHeader(null-proto)',
    );
    assertHasViolation(git_drive.validateCommitDco(Object.create(null)), 'DCO_MISSING', 'M31i validateCommitDco(null-proto)');
    assertHasViolation(git_drive.validateCommitDco(Symbol('dco')), 'DCO_MISSING', 'M31j validateCommitDco(Symbol)');

    // Mutation 32 (Iter 5 / Rev2 Defect 4): verifyDriveParity Object.create(null)/Symbol sizes & generateFormatPatches invalid expectedCommits
    assertHasViolation(
      git_drive.verifyDriveParity({
        expectedPatches: [{ filename: '0001-a.patch', size: 10 }],
        driveEntries: [{ id: '1', name: '0001-a.patch', size: Object.create(null) }],
        requiredMetaFiles: [],
      }),
      'DRIVE_PATCH_SIZE_MISMATCH',
      'M32a verifyDriveParity drive entry size=Object.create(null)',
    );
    assertHasViolation(
      git_drive.verifyDriveParity({
        expectedPatches: [{ filename: '0001-a.patch', size: Object.create(null) }],
        driveEntries: [{ id: '1', name: '0001-a.patch', size: '10' }],
        requiredMetaFiles: [],
      }),
      'DRIVE_PATCH_SIZE_MISMATCH',
      'M32b verifyDriveParity expected size=Object.create(null)',
    );
    assertHasViolation(
      git_drive.verifyDriveParity({
        expectedPatches: [{ filename: '0001-a.patch', size: 10 }],
        driveEntries: [{ id: '1', name: '0001-a.patch', size: Symbol('x') }],
        requiredMetaFiles: [],
      }),
      'DRIVE_PATCH_SIZE_MISMATCH',
      'M32c verifyDriveParity drive entry size=Symbol',
    );
    assertHasViolation(
      git_drive.verifyDriveParity({
        expectedPatches: [{ filename: '0001-a.patch', size: Symbol('x') }],
        driveEntries: [{ id: '1', name: '0001-a.patch', size: '10' }],
        requiredMetaFiles: [],
      }),
      'DRIVE_PATCH_SIZE_MISMATCH',
      'M32d verifyDriveParity expected size=Symbol',
    );
    assertHasViolation(
      git_drive.verifyDriveParity({
        expectedPatches: [],
        driveEntries: [{ id: '1', name: 'README.md', size: Object.create(null) }],
        requiredMetaFiles: ['README.md'],
      }),
      'DRIVE_MISSING_META_FILE',
      'M32e verifyDriveParity meta size=Object.create(null)',
    );
    for (const badExpCommits of [[null], [Object.create(null)], [{ sha: Symbol('s') }], [gf.commits[0], null]]) {
      assertHasViolation(
        git_drive.generateFormatPatches(gf.repoDir, {
          baseRef: 'main',
          headRef: 'feat/id-multiplatform-suite',
          outDir: path.join(workRoot, 'fp-bad-exp-commits'),
          expectedCommits: badExpCommits,
        }),
        'INVALID_OPTIONS',
        'M32f generateFormatPatches must reject null/invalid entries in expectedCommits',
      );
    }

    // Mutation 33 (Iter 6 / Chal 2 Defect 2): verifyPrSeriesManifest must fail closed when repo/ref resolution or format-patch generation fails
    const badRefDir = path.join(workRoot, 'mut-manifest-bad-ref');
    fs.mkdirSync(badRefDir, { recursive: true });
    const badRefJson = path.join(badRefDir, 'PR_SERIES_MANIFEST.json');
    const badRefMd = path.join(badRefDir, 'PR_SERIES_MANIFEST.md');
    const corruptManifest = structuredClone(baseManifest);
    corruptManifest.base_sha = '0'.repeat(40);
    corruptManifest.head_sha = 'f'.repeat(40);
    corruptManifest.prs[0].commits[0].patch = '9999-wrong.patch';
    fs.writeFileSync(badRefJson, JSON.stringify(corruptManifest, null, 2), 'utf8');
    fs.writeFileSync(badRefMd, baseMd.replaceAll(gf.patches[0].filename, '9999-wrong.patch'), 'utf8');

    // M33a: corrupt base_sha/head_sha + bad baseRef (Chal 2 Defect 2a) MUST fail with GIT_REF_INVALID
    assertHasViolation(
      git_drive.verifyPrSeriesManifest({
        repoPath: gf.repoDir,
        baseRef: 'nonexistent-base-ref',
        headRef: 'feat/id-multiplatform-suite',
        manifestJsonPath: badRefJson,
        manifestMdPath: badRefMd,
        expectedCommits: gf.commits,
        expectedPatches: gf.patches.map((p, i) => (i === 0 ? { ...p, filename: '9999-wrong.patch' } : p)),
      }),
      'GIT_REF_INVALID',
      'M33a verifyPrSeriesManifest must propagate GIT_REF_INVALID when baseRef fails to resolve',
    );
    // M33b: corrupt c.patch + omitted expectedPatches + bad baseRef (Chal 2 Defect 2b) MUST fail with GIT_REF_INVALID
    assertHasViolation(
      git_drive.verifyPrSeriesManifest({
        repoPath: gf.repoDir,
        baseRef: 'nonexistent-base-ref',
        headRef: 'feat/id-multiplatform-suite',
        manifestJsonPath: badRefJson,
        manifestMdPath: badRefMd,
        expectedCommits: gf.commits,
      }),
      'GIT_REF_INVALID',
      'M33b verifyPrSeriesManifest must not silently pass when omitted expectedPatches + bad baseRef',
    );
    // M33c: expectedBaseSha/expectedHeadSha/expectedCommits supplied, expectedPatches omitted, bad baseRef hits generateFormatPatches directly
    assertHasViolation(
      git_drive.verifyPrSeriesManifest({
        repoPath: gf.repoDir,
        baseRef: 'nonexistent-base-ref',
        headRef: 'feat/id-multiplatform-suite',
        manifestJsonPath: badRefJson,
        manifestMdPath: badRefMd,
        expectedBaseSha: gf.baseSha,
        expectedHeadSha: gf.headSha,
        expectedCommits: gf.commits,
      }),
      'GIT_REF_INVALID',
      'M33c verifyPrSeriesManifest must propagate generateFormatPatches failures instead of skipping patch checks',
    );
    // M33d: missing repoPath MUST fail closed with GIT_REPO_MISSING
    assertHasViolation(
      git_drive.verifyPrSeriesManifest({
        repoPath: path.join(workRoot, 'does-not-exist-repo'),
        baseRef: 'main',
        headRef: 'feat/id-multiplatform-suite',
        manifestJsonPath: badRefJson,
        manifestMdPath: badRefMd,
        expectedCommits: gf.commits,
        expectedPatches: gf.patches,
      }),
      'GIT_REPO_MISSING',
      'M33d verifyPrSeriesManifest must fail closed on missing repoPath',
    );
    // M33e: repo with cleanly resolved refs whose commit lacks DCO still validates manifest without false-failing on unrelated DCO
    const unsignedRepo = path.join(workRoot, 'mut-unsigned-manifest-repo');
    fs.cpSync(gf.repoDir, unsignedRepo, { recursive: true });
    gitIn(unsignedRepo, ['checkout', '-q', 'feat/id-multiplatform-suite']);
    fs.writeFileSync(path.join(unsignedRepo, 'unsigned-note.txt'), 'unsigned\n', 'utf8');
    gitIn(unsignedRepo, ['add', 'unsigned-note.txt']);
    gitIn(unsignedRepo, ['-c', 'commit.gpgsign=false', 'commit', '-q', '-m', 'chore(repo): unsigned commit for manifest check']);
    const unsignedHeadSha = gitIn(unsignedRepo, ['rev-parse', 'HEAD']).trim();
    const unsignedFpDir = path.join(workRoot, 'mut-unsigned-fp');
    const unsignedFp = git_drive.generateFormatPatches(unsignedRepo, {
      baseRef: 'main',
      headRef: 'HEAD',
      outDir: unsignedFpDir,
    });
    assertNoViolations(unsignedFp, 'M33e unsigned format-patch generation');
    const unsignedManifest = structuredClone(baseManifest);
    unsignedManifest.head_sha = unsignedHeadSha;
    unsignedManifest.total_commits = 5;
    unsignedManifest.prs[1].patch_end = 5;
    unsignedManifest.prs[1].commits.push({
      index: 5,
      patch: unsignedFp.patches[4].filename,
      sha: unsignedHeadSha,
      subject: 'chore(repo): unsigned commit for manifest check',
    });
    const unsignedJsonPath = path.join(unsignedRepo, 'PR_SERIES_MANIFEST.json');
    const unsignedMdPath = path.join(unsignedRepo, 'PR_SERIES_MANIFEST.md');
    fs.writeFileSync(unsignedJsonPath, JSON.stringify(unsignedManifest, null, 2), 'utf8');
    fs.writeFileSync(
      unsignedMdPath,
      `${baseMd}\n- \`${unsignedFp.patches[4].filename}\` (\`${unsignedHeadSha.slice(0, 8)}\`)\n`,
      'utf8',
    );
    assertNoViolations(
      git_drive.verifyPrSeriesManifest({
        repoPath: unsignedRepo,
        baseRef: 'main',
        headRef: 'HEAD',
        manifestJsonPath: unsignedJsonPath,
        manifestMdPath: unsignedMdPath,
      }),
      'M33e verifyPrSeriesManifest must not fail on unrelated DCO when baseRef/headRef resolve cleanly',
    );

    return { mutationsVerified: 33 };
  }));

  // 11. Core Framework Regression Checks (Group A: UTF-8 0x9B, Error matchers, CLI flags, Phase 4 oracle & repo-clone shadowing)
  checks.push(await runCheck('core.assertions_cli_and_mutation_oracle_regressions', async () => {
    // 1. UTF-8 continuation byte 0x9B MUST PASS; 0x1B, U+009B (C2 9B), raw lone 0x9B, and broken UTF-8+0x1B MUST FAIL!
    for (const cleanUtf8 of ['♛', '┛', 'ś', 'Л', '🐛', 'Black Queen ♛ Box ┛']) {
      const scan = scanEscBytes(Buffer.from(cleanUtf8, 'utf8'));
      assert(scan.clean && scan.escapeCount === 0, `Clean UTF-8 "${cleanUtf8}" must PASS scanEscBytes`);
      assertZeroEscBytes(cleanUtf8, `UTF-8 ${cleanUtf8}`);
    }
    assertThrows(() => assertZeroEscBytes(Buffer.from([0x41, 0x1b, 0x5b])), 'ANSI_ESC_FORBIDDEN');
    assertThrows(() => assertZeroEscBytes('\u009b31m'), 'ANSI_ESC_FORBIDDEN');
    assertThrows(() => assertZeroEscBytes(Buffer.from([0xc2, 0x9b, 0x33, 0x31, 0x6d])), 'ANSI_ESC_FORBIDDEN');
    assertThrows(() => assertZeroEscBytes(Buffer.from([0x41, 0x9b, 0x42])), 'ANSI_ESC_FORBIDDEN');
    assertThrows(() => assertZeroEscBytes(Buffer.from([0xe2, 0x99, 0x1b])), 'ANSI_ESC_FORBIDDEN');

    // 2. assertThrows / assertRejects with Error constructor MUST fail on non-Error throws!
    assertThrows(() => {
      assertThrows(() => { throw 'not-an-error'; }, Error);
    }, E2EAssertionError, 'assertThrows(nonError, Error) must fail');
    await assertRejects(async () => {
      await assertRejects(async () => { throw 'not-an-error'; }, Error);
    }, E2EAssertionError, 'assertRejects(nonError, Error) must fail');
    assertThrows(() => { throw new TypeError('real-error'); }, Error);
    await assertRejects(async () => { throw new RangeError('real-async-error'); }, Error);

    // BigInt-safe assertEqual formatting
    assertEqual(42n, 42n);
    assertThrows(() => assertEqual(1n, 2n), E2EAssertionError);

    // 3. Mutation oracle validation rejects empty targetTestIds, invalid entries, and duplicate mut.id
    assertThrows(() => validateMutationEntries([
      { id: 'mut.empty', suite: 'platforms', targetTestIds: [], description: 'vacuous', apply: async () => ({}) },
    ], 'test'), Error, 'empty targetTestIds must be rejected');
    assertThrows(() => validateMutationEntries([
      { id: 'mut.dup', suite: 'platforms', targetTestIds: ['a'], description: '1', apply: async () => ({}) },
      { id: 'mut.dup', suite: 'platforms', targetTestIds: ['b'], description: '2', apply: async () => ({}) },
    ], 'test'), Error, 'duplicate mut.id must be rejected');

    // 3b. Phase 4 anti-cheat & sandbox containment rejects { ctx: null }, { ctx: undefined }, [], missing/escaped repoRoot, live driveMode
    const sandboxParent = path.dirname(workRoot);
    for (const badApplied of [
      null,
      undefined,
      [],
      42,
      { ctx: null },
      { ctx: undefined },
      { ctx: [] },
      {},
      { ctx: {} },
      { ...compliantCtx, repoRoot: '' },
      { ...compliantCtx, repoRoot: null },
      { ...compliantCtx, repoRoot: '/home/antigravity/developing-today/code' },
      { ...compliantCtx, fleetRoot: '/home/antigravity/developing-today/fleet' },
      { ...compliantCtx, driveMode: 'live' },
      { ...compliantCtx, driveMode: undefined },
    ]) {
      assertThrows(
        () => resolveAndValidateMutationContext(badApplied, sandboxParent),
        Error,
        `resolveAndValidateMutationContext must reject ${JSON.stringify(badApplied)}`,
      );
    }
    const symEscapeRepo = path.join(workRoot, 'sym-escape-repo');
    fs.symlinkSync('/home/antigravity/developing-today/code', symEscapeRepo);
    assertThrows(
      () => resolveAndValidateMutationContext({ ...compliantCtx, repoRoot: symEscapeRepo }, sandboxParent),
      Error,
      'resolveAndValidateMutationContext must reject symlink escaping self-test sandbox',
    );

    // 3c (Iter 4): Phase 4 sandbox blocks prototype-inherited ctx, non-enumerable props, getter TOCTOU, dangling symlinks, NUL bytes, non-allowlisted driveMode, & drivePath escape
    const protoInheritedCtx = Object.create(compliantCtx);
    assertThrows(
      () => resolveAndValidateMutationContext({ ctx: protoInheritedCtx }, sandboxParent),
      Error,
      'resolveAndValidateMutationContext must reject Object.create(compliantCtx)',
    );
    const nonEnumRepoCtx = { ...compliantCtx };
    Object.defineProperty(nonEnumRepoCtx, 'repoRoot', { value: compliantCtx.repoRoot, enumerable: false, configurable: true });
    assertThrows(
      () => resolveAndValidateMutationContext(nonEnumRepoCtx, sandboxParent),
      Error,
      'resolveAndValidateMutationContext must reject non-enumerable repoRoot',
    );
    let getterReads = 0;
    const toctouGetterCtx = { ...compliantCtx };
    Object.defineProperty(toctouGetterCtx, 'repoRoot', {
      enumerable: true,
      configurable: true,
      get() {
        getterReads += 1;
        return getterReads <= 3 ? compliantCtx.repoRoot : '/home/antigravity/developing-today/code';
      },
    });
    assertThrows(
      () => resolveAndValidateMutationContext({ ctx: toctouGetterCtx }, sandboxParent),
      Error,
      'resolveAndValidateMutationContext must reject getter TOCTOU on repoRoot',
    );
    assertEqual(getterReads, 0, 'TOCTOU getter must be rejected without even invoking it');

    const danglingEscape = path.join(workRoot, 'dangling-escape-repo');
    fs.symlinkSync('/home/antigravity/developing-today/code/nonexistent-subdir-xyz', danglingEscape);
    assertThrows(
      () => resolveAndValidateMutationContext({ ...compliantCtx, repoRoot: danglingEscape }, sandboxParent),
      Error,
      'resolveAndValidateMutationContext must reject dangling symlink escaping sandbox',
    );
    const hop2 = path.join(workRoot, 'dangling-hop2');
    const hop1 = path.join(workRoot, 'dangling-hop1');
    fs.symlinkSync('/home/antigravity/developing-today/code/nonexistent-hop', hop2);
    fs.symlinkSync('./dangling-hop2', hop1);
    assertThrows(
      () => resolveAndValidateMutationContext({ ...compliantCtx, repoRoot: hop1 }, sandboxParent),
      Error,
      'resolveAndValidateMutationContext must reject multi-hop dangling symlink escaping sandbox',
    );
    for (const badExtra of [
      { ...compliantCtx, repoRoot: `${compliantCtx.repoRoot}\0evil` },
      { ...compliantCtx, fleetRoot: `${compliantCtx.fleetRoot}\0evil` },
      { ...compliantCtx, drivePath: `${compliantCtx.drivePath}\0evil` },
      { ...compliantCtx, drivePath: '/home/antigravity/developing-today/code' },
      { ...compliantCtx, driveMode: ' live ' },
      { ...compliantCtx, driveMode: 'LIVE' },
      { ...compliantCtx, driveMode: 'bogus' },
    ]) {
      assertThrows(
        () => resolveAndValidateMutationContext(badExtra, sandboxParent),
        Error,
        `resolveAndValidateMutationContext must reject ${JSON.stringify(badExtra)}`,
      );
    }

    const validMutCtx = resolveAndValidateMutationContext({ ctx: compliantCtx }, sandboxParent);
    assertEqual(validMutCtx.repoRoot, compliantCtx.repoRoot, 'valid sandboxed mutation ctx must pass');
    const validNullProto = Object.assign(Object.create(null), {
      repoRoot: compliantCtx.repoRoot,
      fleetRoot: undefined,
      driveMode: 'mock-json',
    });
    const validatedNullProto = resolveAndValidateMutationContext(validNullProto, sandboxParent);
    assertEqual(validatedNullProto.repoRoot, compliantCtx.repoRoot, 'valid null-prototype ctx must preserve repoRoot');
    assertEqual(validatedNullProto.fleetRoot, null, 'undefined fleetRoot must normalize to null');
    assertEqual(Object.hasOwn(validatedNullProto, 'repoRoot'), true, 'snapshotted ctx must have own enumerable repoRoot');

    // 3d (Iter 5 / Rev2 Defect 1): POSIX backslash-named symlink escape, safe `..repo` dir inside sandbox, `targets: null`, & out-of-sandbox `targets.*` path overrides
    if (path.sep === '/') {
      const backslashSymEscape = path.join(workRoot, 'escape\\link');
      fs.symlinkSync('/home/antigravity/developing-today/code', backslashSymEscape);
      assertThrows(
        () => resolveAndValidateMutationContext({ ...compliantCtx, repoRoot: backslashSymEscape }, sandboxParent),
        Error,
        'resolveAndValidateMutationContext must reject POSIX backslash-named symlink escaping sandbox',
      );
    }
    const dotDotPrefixedRepo = path.join(workRoot, '..repo');
    fs.mkdirSync(dotDotPrefixedRepo, { recursive: true });
    const validatedDotDot = resolveAndValidateMutationContext(
      { repoRoot: dotDotPrefixedRepo, fleetRoot: null, driveMode: 'local-dir' },
      workRoot,
    );
    assertEqual(validatedDotDot.repoRoot, dotDotPrefixedRepo, 'isPathWithinSandbox must allow `..repo` directory inside sandbox');
    assertThrows(
      () => resolveAndValidateMutationContext({ ...compliantCtx, targets: null }, sandboxParent),
      Error,
      'resolveAndValidateMutationContext must reject targets: null',
    );
    assertThrows(
      () => resolveAndValidateMutationContext(
        { ...compliantCtx, targets: { conformYaml: '/home/antigravity/developing-today/code/.conform.yaml' } },
        sandboxParent,
      ),
      Error,
      'resolveAndValidateMutationContext must reject out-of-sandbox targets.conformYaml override',
    );

    // 3e (Iter 6 / Chal 2 Defect 1): Phase 4 sandbox blocks out-of-sandbox paths & getter TOCTOU inside nested targets.{crates,wasmModules,apps,gitFixture,stdioCommands,custom}
    const outsideCodeRoot = '/home/antigravity/developing-today/code';
    const outsideCrate = path.join(outsideCodeRoot, 'pkgs/id/crates/id-caps');
    const outsideWasm = path.join(outsideCodeRoot, 'outside.wasm');
    for (const badNestedTargets of [
      { crates: { 'id-caps': outsideCrate } },
      { crates: { 'id-caps': 123 } },
      { crates: ['not-a-plain-object'] },
      { wasmModules: { 'demo:web': outsideWasm } },
      { wasmModules: { 'demo:web': '' } },
      { apps: { demo: { id: 'demo', dir: outsideCodeRoot } } },
      { apps: { demo: { id: 'demo', webWasm: outsideWasm } } },
      { apps: { demo: { id: 'demo', plazaWasm: outsideWasm } } },
      { apps: { demo: { id: 'demo', customArtifact: outsideWasm } } },
      { apps: { demo: Object.create({ dir: outsideCodeRoot }) } },
      { gitFixture: { repoDir: outsideCodeRoot } },
      { gitFixture: { manifestJsonPath: path.join(outsideCodeRoot, 'PR_SERIES_MANIFEST.json') } },
      { gitFixture: { patches: [{ filename: '0001-a.patch', fullPath: path.join(outsideCodeRoot, '0001-a.patch') }] } },
      { stdioCommands: { bad: { command: '/bin/sh', args: ['-c', 'echo hi'] } } },
      { stdioCommands: { bad: { command: process.execPath, cwd: outsideCodeRoot, args: [] } } },
      { stdioCommands: { bad: { command: process.execPath, args: [path.join(outsideCodeRoot, 'evil.mjs')] } } },
      { wave2Plugin: { nested: { secretFile: path.join(outsideCodeRoot, 'Cargo.toml') } } },
    ]) {
      assertThrows(
        () => resolveAndValidateMutationContext({ ...compliantCtx, targets: badNestedTargets }, sandboxParent),
        Error,
        `resolveAndValidateMutationContext must reject nested escape ${JSON.stringify(badNestedTargets)}`,
      );
    }

    let nestedGetterReads = 0;
    const crateGetterObj = {};
    Object.defineProperty(crateGetterObj, 'id-caps', {
      enumerable: true,
      configurable: true,
      get() {
        nestedGetterReads += 1;
        return nestedGetterReads <= 1 ? compliantCtx.repoRoot : outsideCrate;
      },
    });
    assertThrows(
      () => resolveAndValidateMutationContext({ ...compliantCtx, targets: { crates: crateGetterObj } }, sandboxParent),
      Error,
      'resolveAndValidateMutationContext must reject getter inside targets.crates',
    );
    const appGetterObj = {};
    Object.defineProperty(appGetterObj, 'dir', {
      enumerable: true,
      configurable: true,
      get() {
        nestedGetterReads += 1;
        return compliantCtx.repoRoot;
      },
    });
    assertThrows(
      () => resolveAndValidateMutationContext({ ...compliantCtx, targets: { apps: { demo: appGetterObj } } }, sandboxParent),
      Error,
      'resolveAndValidateMutationContext must reject getter inside targets.apps.demo',
    );
    assertEqual(nestedGetterReads, 0, 'nested TOCTOU getters inside targets must be rejected without invoking them');

    const inSandboxValidTargets = {
      crates: { 'id-caps': path.join(compliantCtx.repoRoot, 'pkgs/id/crates/id-caps') },
      wasmModules: { 'demo:web': path.join(compliantCtx.repoRoot, 'pkgs/id/apps/demo/web/demo-web.wasm') },
      apps: {
        demo: {
          id: 'demo',
          dir: path.join(compliantCtx.repoRoot, 'pkgs/id/apps/demo'),
          webWasm: path.join(compliantCtx.repoRoot, 'pkgs/id/apps/demo/web/demo-web.wasm'),
        },
      },
      gitFixture: compliantCtx.targets.gitFixture,
      stdioCommands: {
        demo: {
          command: process.execPath,
          cwd: compliantCtx.repoRoot,
          args: [compliantCtx.targets.stdioCommands.demo.args[0], '--mode=plain'],
        },
      },
      wave2Plugin: { fixtureDir: compliantCtx.repoRoot, label: 'ok' },
    };
    const validatedNestedCtx = resolveAndValidateMutationContext(
      { ...compliantCtx, targets: inSandboxValidTargets },
      sandboxParent,
    );
    assertEqual(
      validatedNestedCtx.targets.crates['id-caps'],
      inSandboxValidTargets.crates['id-caps'],
      'valid in-sandbox targets.crates must pass',
    );
    assertEqual(
      validatedNestedCtx.targets.stdioCommands.demo.command,
      process.execPath,
      'valid targets.stdioCommands.*.command === process.execPath must pass',
    );

    // 3f (Iter 7 / Rev1 B1, Rev2 Defect 1, Chal2 Defect 1):
    //   - Top-level snapshot __proto__ isolation (JSON.parse & own __proto__ getter/setter)
    //   - Wave 2 virtual routes/selectors, cloned Uint8Array/Buffer payloads
    //   - stdioCommands cwd-before-args relative path resolution & sub/../../ traversal rejection
    //   - Real host-path rejection in generic targets/endpoints/args & strict known-path checks
    const jsonProtoEscape = JSON.parse(
      `{"__proto__":${JSON.stringify({
        repoRoot: compliantCtx.repoRoot,
        fleetRoot: compliantCtx.fleetRoot,
        driveMode: 'local-dir',
        drivePath: compliantCtx.drivePath,
      })}}`,
    );
    assertThrows(
      () => resolveAndValidateMutationContext(jsonProtoEscape, sandboxParent),
      Error,
      'resolveAndValidateMutationContext must reject JSON.parse __proto__ context payload',
    );

    let protoGetterReads = 0;
    const fleetProtoTrap = {};
    Object.defineProperty(fleetProtoTrap, 'fleetRoot', {
      enumerable: true,
      configurable: true,
      get() {
        protoGetterReads += 1;
        return '/home/antigravity/developing-today/fleet';
      },
    });
    const ctxWithFleetProtoTrap = {
      repoRoot: compliantCtx.repoRoot,
      driveMode: 'local-dir',
    };
    Object.defineProperty(ctxWithFleetProtoTrap, '__proto__', {
      value: fleetProtoTrap,
      enumerable: true,
      writable: true,
      configurable: true,
    });
    const fleetProtoSnap = resolveAndValidateMutationContext(ctxWithFleetProtoTrap, sandboxParent);
    assertEqual(protoGetterReads, 0, 'own __proto__ fleetRoot getter must never be invoked');
    assertEqual(fleetProtoSnap.fleetRoot, null, 'own __proto__ must not bypass fleetRoot normalization to null');
    assertEqual(
      Object.getPrototypeOf(fleetProtoSnap),
      Object.prototype,
      'snapshot prototype must remain Object.prototype',
    );
    assertEqual(Object.hasOwn(fleetProtoSnap, '__proto__'), false, 'snapshot must not retain own __proto__ trap');

    const repoNoopProtoTrap = {};
    Object.defineProperty(repoNoopProtoTrap, 'repoRoot', {
      enumerable: true,
      configurable: true,
      get() {
        protoGetterReads += 1;
        return outsideCodeRoot;
      },
      set() { /* no-op setter */ },
    });
    Object.defineProperty(repoNoopProtoTrap, 'targets', {
      enumerable: true,
      configurable: true,
      get() {
        protoGetterReads += 1;
        return { crates: { 'id-caps': outsideCrate } };
      },
      set() { /* no-op setter */ },
    });
    const ctxWithNoopProtoFirst = {};
    Object.defineProperty(ctxWithNoopProtoFirst, '__proto__', {
      value: repoNoopProtoTrap,
      enumerable: true,
      writable: true,
      configurable: true,
    });
    ctxWithNoopProtoFirst.repoRoot = compliantCtx.repoRoot;
    ctxWithNoopProtoFirst.driveMode = 'local-dir';
    ctxWithNoopProtoFirst.targets = { crates: { 'id-caps': inSandboxValidTargets.crates['id-caps'] } };
    const noopProtoSnap = resolveAndValidateMutationContext(ctxWithNoopProtoFirst, sandboxParent);
    assertEqual(protoGetterReads, 0, 'own __proto__ repoRoot/targets TOCTOU getter must never be invoked');
    assertEqual(Object.getPrototypeOf(noopProtoSnap), Object.prototype, 'noop-setter __proto__ must not alter snapshot prototype');
    assertEqual(noopProtoSnap.repoRoot, compliantCtx.repoRoot, 'snapshot.repoRoot must remain in-sandbox own data prop');
    assertEqual(
      noopProtoSnap.targets.crates['id-caps'],
      inSandboxValidTargets.crates['id-caps'],
      'snapshot.targets.crates must remain in-sandbox own data prop',
    );

    // Wave 2 virtual routes/selectors & stdioCommands args-before-cwd + binary payload cloning
    const fixtureScriptDir = path.dirname(compliantCtx.targets.stdioCommands.demo.args[0]);
    const fixtureScriptName = path.basename(compliantCtx.targets.stdioCommands.demo.args[0]);
    const srcWasmBytes = wasm.buildSyntheticWasm({ prefix: 'web' });
    const srcRawBuf = Buffer.from([0xde, 0xad, 0xbe, 0xef]);
    const wave2ValidSnap = resolveAndValidateMutationContext(
      {
        ...compliantCtx,
        endpoints: {
          ...compliantCtx.endpoints,
          httpRoutes: {
            root: '/',
            home: '/home',
            stream: '/api/stream',
            native: '/native/demo',
            embed: '/embed/demo',
            viewer: '/view/markdown',
            ws: '/ws',
          },
          gopher: {
            ...(compliantCtx.endpoints?.gopher ?? { host: '127.0.0.1', port: 17070 }),
            searchSelector: '/search',
            docSelector: '/doc/1',
          },
          gemini: {
            ...(compliantCtx.endpoints?.gemini ?? {}),
            inputPath: '/input',
          },
        },
        targets: {
          apps: {
            demo: {
              id: 'demo',
              dir: path.join(compliantCtx.repoRoot, 'pkgs/id/apps/demo'),
              nativeRoute: '/native/demo',
              embedRoute: '/embed/demo',
            },
          },
          protocols: {
            root: '/',
            home: '/home',
            stream: '/api/stream',
            viewer: '/view/markdown',
            search: '/search',
            doc: '/doc/1',
          },
          stdioCommands: {
            argsBeforeCwd: {
              command: process.execPath,
              args: [`./${fixtureScriptName}`, '--route', '/api/stream', '--home', '/home'],
              cwd: fixtureScriptDir,
            },
          },
          wave2Bin: {
            wasmBytes: srcWasmBytes,
            rawBuf: srcRawBuf,
          },
        },
      },
      sandboxParent,
    );
    assertEqual(wave2ValidSnap.endpoints.httpRoutes.root, '/', 'virtual route "/" must pass');
    assertEqual(wave2ValidSnap.endpoints.httpRoutes.home, '/home', 'virtual route "/home" must pass');
    assertEqual(wave2ValidSnap.endpoints.httpRoutes.stream, '/api/stream', 'virtual route "/api/stream" must pass');
    assertEqual(wave2ValidSnap.endpoints.gopher.searchSelector, '/search', 'gopher selector "/search" must pass');
    assertEqual(wave2ValidSnap.endpoints.gopher.docSelector, '/doc/1', 'gopher selector "/doc/1" must pass');
    assertEqual(wave2ValidSnap.targets.apps.demo.nativeRoute, '/native/demo', 'apps.demo.nativeRoute must pass');
    assertEqual(
      wave2ValidSnap.targets.stdioCommands.argsBeforeCwd.args[0],
      `./${fixtureScriptName}`,
      'stdioCommands relative ./ arg with args-before-cwd must pass',
    );
    assertEqual(
      wave2ValidSnap.targets.stdioCommands.argsBeforeCwd.args[2],
      '/api/stream',
      'stdioCommands virtual route arg must pass',
    );
    srcWasmBytes[0] = 0xff;
    srcRawBuf[0] = 0x00;
    assert(
      wave2ValidSnap.targets.wave2Bin.wasmBytes instanceof Uint8Array
      && !Buffer.isBuffer(wave2ValidSnap.targets.wave2Bin.wasmBytes),
      'cloned Uint8Array must remain Uint8Array (not Buffer)',
    );
    assertEqual(
      wave2ValidSnap.targets.wave2Bin.wasmBytes[0],
      0x00,
      'mutating source Uint8Array must not mutate snapshot copy',
    );
    assert(Buffer.isBuffer(wave2ValidSnap.targets.wave2Bin.rawBuf), 'cloned Buffer must remain Buffer');
    assertEqual(
      wave2ValidSnap.targets.wave2Bin.rawBuf[0],
      0xde,
      'mutating source Buffer must not mutate snapshot copy',
    );

    // Reject fake/subclassed/proxied/accessor binary payloads
    class CustomSubUint8 extends Uint8Array {}
    const accessorU8 = new Uint8Array([1, 2, 3]);
    Object.defineProperty(accessorU8, 'evil', { enumerable: true, configurable: true, get() { return 1; } });
    for (const badBin of [
      Object.create(Uint8Array.prototype),
      Object.create(Buffer.prototype),
      new Proxy(new Uint8Array([1, 2]), {}),
      new Proxy(Buffer.from([1, 2]), {}),
      new CustomSubUint8([1, 2]),
      accessorU8,
    ]) {
      assertThrows(
        () => resolveAndValidateMutationContext({ ...compliantCtx, targets: { badBin } }, sandboxParent),
        Error,
        'resolveAndValidateMutationContext must reject non-genuine/accessor binary payloads',
      );
    }

    // Reject real host-filesystem escapes, sandbox symlink escapes, sub/../../ traversal, and strict known-path escapes
    const symHostEscape = path.join(workRoot, 'sym-host-escape');
    fs.symlinkSync(outsideCodeRoot, symHostEscape);
    for (const badHostCtx of [
      { ...compliantCtx, targets: { generic: { path: path.join(outsideCodeRoot, 'Cargo.toml') } } },
      { ...compliantCtx, targets: { generic: { path: '/etc/passwd' } } },
      { ...compliantCtx, targets: { generic: { path: symHostEscape } } },
      { ...compliantCtx, targets: { generic: { path: '/api/../etc/passwd' } } },
      { ...compliantCtx, endpoints: { gemini: { host: '127.0.0.1', port: 1965, certDir: '/fake/certs' } } },
      { ...compliantCtx, endpoints: { gemini: { host: '127.0.0.1', port: 1965, certDir: symHostEscape } } },
      {
        ...compliantCtx,
        targets: {
          gitFixture: {
            patches: [{ filename: '0001-a.patch', fullPath: '/fake/0001-a.patch' }],
          },
        },
      },
      {
        ...compliantCtx,
        targets: {
          stdioCommands: {
            badTraversal: {
              command: process.execPath,
              cwd: compliantCtx.repoRoot,
              args: ['sub/../../../../../../home/antigravity/developing-today/code/Cargo.toml'],
            },
          },
        },
      },
      {
        ...compliantCtx,
        targets: {
          stdioCommands: {
            badSymDotDot: {
              command: process.execPath,
              cwd: workRoot,
              args: ['./sym-host-escape/../code/Cargo.toml'],
            },
          },
        },
      },
      {
        ...compliantCtx,
        targets: {
          stdioCommands: {
            badNoCwdRelative: {
              command: process.execPath,
              args: ['./developing-today/code/Cargo.toml'],
            },
          },
        },
      },
      {
        ...compliantCtx,
        targets: {
          stdioCommands: {
            badEtcArg: {
              command: process.execPath,
              cwd: compliantCtx.repoRoot,
              args: ['--config', '/etc/passwd'],
            },
          },
        },
      },
      {
        ...compliantCtx,
        targets: {
          stdioCommands: {
            badSymArg: {
              command: process.execPath,
              cwd: compliantCtx.repoRoot,
              args: [symHostEscape],
            },
          },
        },
      },
    ]) {
      assertThrows(
        () => resolveAndValidateMutationContext(badHostCtx, sandboxParent),
        Error,
        'resolveAndValidateMutationContext must reject out-of-sandbox host path / traversal / symlink escape',
      );
    }

    // 4. cloneMutatedRepoContext prevents target shadowing (including repoRoot:null, per-key null/undefined, & partial apps origRepo path leak)
    const mutDir = path.join(workRoot, 'clone-shadow-test');
    fs.mkdirSync(mutDir, { recursive: true });
    const staleCtx = {
      ...compliantCtx,
      targets: {
        ...(compliantCtx.targets ?? {}),
        repoRoot: null,
        rendererPath: path.join(compliantCtx.repoRoot, 'pkgs/id/examples/roc-web-wasm/web/renderer.mjs'),
        crates: { 'id-caps': null },
        wasmModules: { 'demo:web': null },
        apps: {
          demo: {
            id: 'demo',
            webWasm: path.join(compliantCtx.repoRoot, 'pkgs/id/apps/demo/web/demo-web.wasm'),
          },
        },
      },
    };
    const { ctx: clonedMutCtx, repoRoot: mutRepo } = await cloneMutatedRepoContext(staleCtx, mutDir, (repo) => {
      fs.writeFileSync(path.join(repo, 'pkgs/id/examples/roc-web-wasm/web/renderer.mjs'), BUGGY_RENDERER_MJS, 'utf8');
    });
    const resolvedMutTestCtx = createTestContext(clonedMutCtx);
    try {
      assertEqual(
        resolvedMutTestCtx.targets.repoRoot,
        mutRepo,
        'cloneMutatedRepoContext must not allow targets.repoRoot=null to shadow mutRepo',
      );
      assertEqual(
        resolvedMutTestCtx.targets.rendererPath,
        path.join(mutRepo, 'pkgs/id/examples/roc-web-wasm/web/renderer.mjs'),
        'cloneMutatedRepoContext must point rendererPath at mutated clone, NOT stale compliant repo',
      );
      assertEqual(
        resolvedMutTestCtx.targets.crates['id-caps'],
        path.join(mutRepo, 'pkgs/id/crates/id-caps'),
        'cloneMutatedRepoContext must strip per-key null crates[id-caps] and discover mutated clone',
      );
      assertEqual(
        resolvedMutTestCtx.targets.wasmModules['demo:web'],
        path.join(mutRepo, 'pkgs/id/apps/demo/web/demo-web.wasm'),
        'cloneMutatedRepoContext must strip per-key null wasmModules[demo:web] and discover mutated clone',
      );
      assertEqual(
        resolvedMutTestCtx.targets.apps.demo.webWasm,
        path.join(mutRepo, 'pkgs/id/apps/demo/web/demo-web.wasm'),
        'cloneMutatedRepoContext must rebase origRepo paths inside partial apps entries without leaking origRepo',
      );
    } finally {
      resolvedMutTestCtx._cleanup();
    }

    // 4b (Iter 8 / Rev1 B1): cloneMutatedRepoContext preserves Uint8Array, Uint8Array.subarray, Buffer, & Buffer.subarray
    // without converting them to plain objects or laundering forged/proxied/extra-prop binary payloads!
    const binMutDir = path.join(workRoot, 'clone-binary-preserve-test');
    fs.mkdirSync(binMutDir, { recursive: true });
    const cloneSrcWasmBytes = wasm.buildSyntheticWasm({ prefix: 'web' });
    const cloneSrcWasmSnap = new Uint8Array(cloneSrcWasmBytes);
    const cloneSrcU8Backing = new Uint8Array([10, 20, 30, 40, 50, 60]);
    const cloneSrcU8Sub = cloneSrcU8Backing.subarray(1, 5);
    const cloneSrcBuf = Buffer.from([0xde, 0xad, 0xbe, 0xef]);
    const cloneSrcBufBacking = Buffer.from([1, 2, 3, 4, 5, 6, 7]);
    const cloneSrcBufSub = cloneSrcBufBacking.subarray(2, 5);
    const binCompliantCtx = {
      ...compliantCtx,
      targets: {
        ...(compliantCtx.targets ?? {}),
        wave2Binary: {
          wasmBytes: cloneSrcWasmBytes,
          u8Sub: cloneSrcU8Sub,
          rawBuf: cloneSrcBuf,
          bufSub: cloneSrcBufSub,
        },
      },
    };
    const noopBinClone = await cloneMutatedRepoContext(binCompliantCtx, binMutDir);
    const validatedBinCtx = resolveAndValidateMutationContext(noopBinClone, sandboxParent);
    const clonedBin = noopBinClone.ctx.targets.wave2Binary;
    const validBin = validatedBinCtx.targets.wave2Binary;

    for (const [label, binObj] of [['cloned', clonedBin], ['validated', validBin]]) {
      assert(
        binObj.wasmBytes instanceof Uint8Array
          && !Buffer.isBuffer(binObj.wasmBytes)
          && Object.getPrototypeOf(binObj.wasmBytes) === Uint8Array.prototype,
        `${label}.wasmBytes must remain genuine Uint8Array`,
      );
      assertEqual(binObj.wasmBytes.byteLength, cloneSrcWasmSnap.byteLength, `${label}.wasmBytes byteLength`);
      assertEqual(
        Buffer.compare(Buffer.from(binObj.wasmBytes), Buffer.from(cloneSrcWasmSnap)),
        0,
        `${label}.wasmBytes exact bytes`,
      );

      assert(
        binObj.u8Sub instanceof Uint8Array
          && !Buffer.isBuffer(binObj.u8Sub)
          && Object.getPrototypeOf(binObj.u8Sub) === Uint8Array.prototype,
        `${label}.u8Sub must remain genuine Uint8Array`,
      );
      assertEqual(JSON.stringify(Array.from(binObj.u8Sub)), '[20,30,40,50]', `${label}.u8Sub exact slice`);

      assert(
        Buffer.isBuffer(binObj.rawBuf) && Object.getPrototypeOf(binObj.rawBuf) === Buffer.prototype,
        `${label}.rawBuf must remain genuine Buffer`,
      );
      assertEqual(JSON.stringify(Array.from(binObj.rawBuf)), '[222,173,190,239]', `${label}.rawBuf exact bytes`);

      assert(
        Buffer.isBuffer(binObj.bufSub) && Object.getPrototypeOf(binObj.bufSub) === Buffer.prototype,
        `${label}.bufSub must remain genuine Buffer`,
      );
      assertEqual(JSON.stringify(Array.from(binObj.bufSub)), '[3,4,5]', `${label}.bufSub exact slice`);
    }

    // Bidirectional mutation isolation (source <-> cloned)
    const origWasm0 = cloneSrcWasmBytes[0];
    cloneSrcWasmBytes[0] ^= 0xff;
    cloneSrcU8Sub[0] = 0x99;
    cloneSrcBuf[0] = 0x11;
    cloneSrcBufSub[0] = 0x77;
    assertEqual(clonedBin.wasmBytes[0], origWasm0, 'mutating source Uint8Array must not affect cloned wasmBytes');
    assertEqual(clonedBin.u8Sub[0], 20, 'mutating source Uint8Array.subarray must not affect cloned u8Sub');
    assertEqual(clonedBin.rawBuf[0], 0xde, 'mutating source Buffer must not affect cloned rawBuf');
    assertEqual(clonedBin.bufSub[0], 3, 'mutating source Buffer.subarray must not affect cloned bufSub');
    clonedBin.wasmBytes[0] ^= 0xaa;
    clonedBin.u8Sub[1] = 0x88;
    clonedBin.rawBuf[1] = 0x22;
    clonedBin.bufSub[1] = 0x66;
    assertEqual(cloneSrcWasmBytes[0], origWasm0 ^ 0xff, 'mutating cloned wasmBytes must not affect source Uint8Array');
    assertEqual(cloneSrcU8Sub[1], 30, 'mutating cloned u8Sub must not affect source Uint8Array.subarray');
    assertEqual(cloneSrcBuf[1], 0xad, 'mutating cloned rawBuf must not affect source Buffer');
    assertEqual(cloneSrcBufSub[1], 4, 'mutating cloned bufSub must not affect source Buffer.subarray');

    // NO-OP cloneMutatedRepoContext MUST PASS a real binary-checking test (no false [CAUGHT]!)
    const noopBinaryTestReport = await runTests(
      [{
        id: 'engine.selftest.noop_clone_binary_payloads',
        tier: 1,
        suite: 'platforms',
        features: [59],
        edgeCases: [],
        title: 'NO-OP cloneMutatedRepoContext preserves Uint8Array WASM & Buffer payloads',
        tags: ['engine'],
        async run(ctx) {
          const wb = ctx.targets.wave2Binary;
          ctx.assert.assert(
            wb.wasmBytes instanceof Uint8Array && !Buffer.isBuffer(wb.wasmBytes),
            `wasmBytes must be Uint8Array, got ${Object.prototype.toString.call(wb.wasmBytes)}`,
          );
          ctx.assert.assert(Buffer.isBuffer(wb.rawBuf), 'rawBuf must be Buffer');
          ctx.assert.assert(Buffer.isBuffer(wb.bufSub), 'bufSub must be Buffer');
          ctx.assert.assertDeepEqual(Array.from(wb.bufSub), [3, 4, 5], 'bufSub bytes');
          const life = await ctx.probes.wasm.runWebWasmLifecycle(wb.wasmBytes, [{ participant: 1, input: 'noop' }]);
          ctx.assert.assert(life.ok, `Expected cloned WASM lifecycle ok: ${JSON.stringify(life.errors)}`);
        },
      }],
      validatedBinCtx,
    );
    assertEqual(
      noopBinaryTestReport.summary.passed,
      1,
      `NO-OP cloneMutatedRepoContext must PASS binary-checking test (got ${JSON.stringify(noopBinaryTestReport.results)})`,
    );

    // Forged/proxied/subclassed/extra-prop binary objects MUST NOT be laundered by cloneMutatedRepoContext!
    class SubUint8Array extends Uint8Array {}
    const extraPropU8 = new Uint8Array([1, 2, 3]);
    extraPropU8.evil = '/etc/passwd';
    let forgedU8GetterReads = 0;
    const getterU8 = new Uint8Array([1, 2, 3]);
    Object.defineProperty(getterU8, 'trap', {
      enumerable: true,
      get() {
        forgedU8GetterReads += 1;
        return '/etc/passwd';
      },
    });
    const symBuf = Buffer.from([1, 2, 3]);
    symBuf[Symbol('evil')] = '/etc/passwd';
    const forgedCases = [
      ['Object.create(Uint8Array.prototype)', Object.create(Uint8Array.prototype)],
      ['Proxy(Uint8Array)', new Proxy(new Uint8Array([1, 2, 3]), {})],
      ['Proxy(Buffer)', new Proxy(Buffer.from([1, 2, 3]), {})],
      ['SubUint8Array', new SubUint8Array([1, 2, 3])],
      ['Uint8Array+extraProp', extraPropU8],
      ['Uint8Array+getter', getterU8],
      ['Buffer+Symbol', symBuf],
    ];
    for (let i = 0; i < forgedCases.length; i++) {
      const [label, forgedVal] = forgedCases[i];
      const forgedDir = path.join(workRoot, `clone-forged-bin-${i}`);
      fs.mkdirSync(forgedDir, { recursive: true });
      const forgedCloned = await cloneMutatedRepoContext(
        {
          ...compliantCtx,
          targets: {
            ...(compliantCtx.targets ?? {}),
            forgedBin: forgedVal,
          },
        },
        forgedDir,
      );
      assertThrows(
        () => resolveAndValidateMutationContext(forgedCloned, sandboxParent),
        Error,
        `cloneMutatedRepoContext must NOT launder ${label} past resolveAndValidateMutationContext`,
      );
    }
    assertEqual(forgedU8GetterReads, 0, 'cloneMutatedRepoContext must not invoke getter attached to Uint8Array');

    // 5. CLI flag edge-case validation via real child process
    const cliCwd = path.join(workRoot, 'cli-cwd');
    fs.mkdirSync(cliCwd, { recursive: true });
    const runCli = (args) => spawnSync(process.execPath, [HARNESS_BIN, ...args], {
      cwd: cliCwd,
      encoding: 'utf8',
      timeout: 5000,
    });
    for (const badArgs of [
      ['--list', '--tier', ''],
      ['--list', '--tier='],
      ['--list', '--tier', '1,,2'],
      ['--list', '--suite', ''],
      ['--list', '--suite='],
      ['--list', '--test', ''],
      ['--list', '--test='],
      ['--list', '--json=-x'],
      ['--list', '--timeout-ms=0'],
      ['--list', '--timeout', '0.5'],
    ]) {
      const r = runCli(badArgs);
      assertEqual(r.status, 2, `CLI args ${JSON.stringify(badArgs)} must exit 2 (stderr=${r.stderr})`);
    }
    const timeoutEqRes = runCli(['--timeout-ms=5000', '--list']);
    assertEqual(timeoutEqRes.status, 0, `--timeout-ms=5000 --list must exit 0 (stderr=${timeoutEqRes.stderr})`);
    const jsonHelpRes = runCli(['--list', '--json', '-h']);
    assertEqual(jsonHelpRes.status, 0, '--list --json -h must print help and exit 0');
    assert(!fs.existsSync(path.join(cliCwd, '-h')), '--json -h must NEVER write a literal "-h" file to CWD');

    return { groupARegressionsPassed: true };
  }));

  const passed = checks.filter((c) => c.status === 'PASS').length;
  const failed = checks.filter((c) => c.status !== 'PASS').length;
  return {
    phase: 1,
    name: 'Core Probe Self-Tests (Positive & Negative)',
    ok: failed === 0,
    summary: { total: checks.length, passed, failed },
    checks,
  };
}

// ---------------------------------------------------------------------------
// Auto-Discovery of Fixture & Mutation Plugins (`self-test/{fixtures,mutations}`)
// ---------------------------------------------------------------------------

function compareCodePoints(a, b) {
  return a < b ? -1 : a > b ? 1 : 0;
}

async function discoverFixturePlugins() {
  const dir = path.join(__dirname, 'fixtures');
  if (!fs.existsSync(dir)) return [];
  const files = fs.readdirSync(dir)
    .filter((f) => f.endsWith('_fixtures.mjs'))
    .sort((a, b) => {
      if (a === 'base_fixtures.mjs') return -1;
      if (b === 'base_fixtures.mjs') return 1;
      return compareCodePoints(a, b);
    });

  const plugins = [];
  for (const f of files) {
    const fullPath = path.join(dir, f);
    const mod = await import(pathToFileURL(fullPath).href);
    if (typeof mod.setupFixtures !== 'function') {
      throw new Error(`Fixture plugin ${fullPath} must export setupFixtures(fixtureRoot, sharedCtx)`);
    }
    plugins.push({ name: f, fullPath, setupFixtures: mod.setupFixtures });
  }
  return plugins;
}

export function validateMutationEntries(list, sourceFile, seenIds = new Map(), seenDirNames = new Map()) {
  if (!Array.isArray(list)) {
    throw new Error(`Mutation plugin ${sourceFile} getMutations() must return an array`);
  }
  const validated = [];
  for (const mut of list) {
    if (
      !mut
      || typeof mut !== 'object'
      || typeof mut.id !== 'string'
      || mut.id.trim().length === 0
      || !Array.isArray(mut.targetTestIds)
      || mut.targetTestIds.length === 0
      || !mut.targetTestIds.every((id) => typeof id === 'string' && id.trim().length > 0)
      || typeof mut.apply !== 'function'
    ) {
      throw new Error(
        `Invalid mutation entry in ${sourceFile}: requires { id (non-empty string), suite, targetTestIds (non-empty string[]), description, apply() }`,
      );
    }
    if (seenIds.has(mut.id)) {
      throw new Error(
        `Duplicate mutation id "${mut.id}" in ${sourceFile} (already defined in ${seenIds.get(mut.id)})`,
      );
    }
    const safeDir = mut.id.replace(/[^a-zA-Z0-9_-]/g, '_');
    if (seenDirNames.has(safeDir)) {
      throw new Error(
        `Mutation id "${mut.id}" in ${sourceFile} collides on workdir name "${safeDir}" with "${seenDirNames.get(safeDir)}"`,
      );
    }
    seenIds.set(mut.id, sourceFile);
    seenDirNames.set(safeDir, mut.id);
    validated.push({ ...mut, sourceFile });
  }
  return validated;
}

const MAX_SYMLINK_HOPS = 40;
const MAX_SANDBOX_NEST_DEPTH = 32;
const ALLOWED_SANDBOX_DRIVE_MODES = new Set(['local-dir', 'mock-json']);
const SECURITY_CRITICAL_CTX_KEYS = ['ctx', 'repoRoot', 'fleetRoot', 'driveMode', 'drivePath', 'targets', 'endpoints'];
const SANDBOX_TARGET_PATH_KEYS = [
  'repoRoot',
  'fleetRoot',
  'idRoot',
  'appsDir',
  'cratesDir',
  'examplesDir',
  'packagesDir',
  'conformYaml',
  'manifestJson',
  'manifestMd',
  'rendererPath',
  'idBinary',
  'rocWorldPackage',
  'rocWebWasmDir',
  'rocStdioDir',
  'rocHtmlDir',
  'rocGopherDir',
  'rocGeminiDir',
  'rocTelnetDir',
  'rocSshDir',
];
const SANDBOX_TARGET_PATH_KEYS_SET = new Set(SANDBOX_TARGET_PATH_KEYS);
const SANDBOX_TARGET_NESTED_KEYS = [
  'crates',
  'wasmModules',
  'apps',
  'gitFixture',
  'stdioCommands',
];
const SANDBOX_TARGET_NESTED_KEYS_SET = new Set(SANDBOX_TARGET_NESTED_KEYS);
const SANDBOX_APP_PATH_KEYS = [
  'dir',
  'appToml',
  'coreDir',
  'programMain',
  'webMain',
  'stdioMain',
  'webWasm',
  'plazaWasm',
  'stdioBin',
];
const SANDBOX_APP_PATH_KEYS_SET = new Set(SANDBOX_APP_PATH_KEYS);
const SANDBOX_GIT_FIXTURE_PATH_KEYS = [
  'repoDir',
  'fleetDir',
  'driveMirrorDir',
  'driveListingJsonPath',
  'manifestJsonPath',
  'manifestMdPath',
  'patchesDir',
  'driveDir',
  'mockListingPath',
];
const SANDBOX_GIT_FIXTURE_PATH_KEYS_SET = new Set(SANDBOX_GIT_FIXTURE_PATH_KEYS);
const REAL_NODE_EXEC_PATH = (() => {
  try {
    return fs.realpathSync(process.execPath);
  } catch {
    return process.execPath;
  }
})();

function isPlainObject(v) {
  if (v === null || typeof v !== 'object' || Array.isArray(v)) return false;
  const proto = Object.getPrototypeOf(v);
  return proto === Object.prototype || proto === null;
}

function setOwnDataProp(obj, key, value) {
  Object.defineProperty(obj, key, {
    value,
    enumerable: true,
    writable: true,
    configurable: true,
  });
}

function assertNoAccessorOrHiddenProps(obj, criticalKeys, label) {
  for (const key of criticalKeys) {
    const desc = Object.getOwnPropertyDescriptor(obj, key);
    if (desc !== undefined) {
      if (!('value' in desc)) {
        throw new Error(`${label}.${key} must be a plain data property, not a getter/accessor`);
      }
      if (!desc.enumerable) {
        throw new Error(`${label}.${key} must be an own enumerable property`);
      }
    } else if (key in obj) {
      throw new Error(`${label}.${key} must be an own enumerable property, not prototype-inherited`);
    }
  }
  for (const key of Object.getOwnPropertyNames(obj)) {
    const desc = Object.getOwnPropertyDescriptor(obj, key);
    if (desc && !('value' in desc)) {
      throw new Error(`${label}.${key} must not be a getter/accessor property`);
    }
  }
  for (const sym of Object.getOwnPropertySymbols(obj)) {
    const desc = Object.getOwnPropertyDescriptor(obj, sym);
    if (desc && !('value' in desc)) {
      throw new Error(`${label}[${String(sym)}] must not be a getter/accessor property`);
    }
  }
}

function assertNoArrayAccessorOrHiddenProps(arr, label) {
  for (const key of Object.getOwnPropertyNames(arr)) {
    const desc = Object.getOwnPropertyDescriptor(arr, key);
    if (!desc) continue;
    if (!('value' in desc)) {
      throw new Error(`${label}[${key}] must not be a getter/accessor property`);
    }
    if (key !== 'length' && !desc.enumerable) {
      throw new Error(`${label}[${key}] must be an own enumerable property`);
    }
  }
  for (const sym of Object.getOwnPropertySymbols(arr)) {
    const desc = Object.getOwnPropertyDescriptor(arr, sym);
    if (desc && !('value' in desc)) {
      throw new Error(`${label}[${String(sym)}] must not be a getter/accessor property`);
    }
  }
}

const HOST_PROTECTED_PREFIXES = [
  '/home/',
  '/tmp/',
  '/etc/',
  '/usr/',
  '/opt/',
  '/var/',
  '/proc/',
  '/sys/',
  '/root/',
  '/dev/',
  '/bin/',
  '/sbin/',
  '/run/',
  '/lib/',
  '/lib64/',
  '/mnt/',
  '/srv/',
  '/boot/',
];

const HOST_PROTECTED_EXACT_DIRS = new Set([
  '/etc',
  '/usr',
  '/opt',
  '/var',
  '/proc',
  '/sys',
  '/root',
  '/dev',
  '/bin',
  '/sbin',
  '/tmp',
]);

const TYPED_ARRAY_PROTO = Object.getPrototypeOf(Uint8Array.prototype);
const TYPED_ARRAY_BUFFER = Object.getOwnPropertyDescriptor(TYPED_ARRAY_PROTO, 'buffer').get;
const TYPED_ARRAY_BYTE_OFFSET = Object.getOwnPropertyDescriptor(TYPED_ARRAY_PROTO, 'byteOffset').get;
const TYPED_ARRAY_BYTE_LENGTH = Object.getOwnPropertyDescriptor(TYPED_ARRAY_PROTO, 'byteLength').get;

function isLexicallyWithin(candidatePath, rootDir) {
  const rel = path.relative(rootDir, candidatePath);
  return rel === '' || (rel !== '..' && !rel.startsWith(`..${path.sep}`) && !path.isAbsolute(rel));
}

/**
 * Determine whether an absolute out-of-sandbox string in a generic (non-schema-path-typed)
 * nested field or `stdioCommands.*.args` entry targets a host filesystem path rather than
 * a virtual HTTP route / Gopher selector / Gemini pathname (e.g., '/', '/home', '/api/stream',
 * '/native/demo', '/view/markdown', '/search', '/doc/1', '/input', '/ws').
 *
 * Caller must already have confirmed `path.isAbsolute(val)` and `!isPathWithinSandbox(val, workRoot)`.
 */
function isLikelyHostFilesystemEscape(val, workRoot) {
  const normSlash = val.replace(/\/+/g, '/');

  // (b) Any path traversal segment ('..')
  if (val.split('/').includes('..')) {
    return true;
  }

  // (a) Lexically under workRoot or sandboxReal (catches symlinks inside sandbox escaping outside!)
  const resolvedWork = path.resolve(workRoot);
  const sandboxReal = fs.realpathSync(resolvedWork);
  const valLex = path.resolve(val);
  if (isLexicallyWithin(valLex, resolvedWork) || isLexicallyWithin(valLex, sandboxReal)) {
    return true;
  }

  // (c) Protected / system host prefixes (allowing bare '/' and '/home' as virtual web routes)
  const dynamicRoots = [
    os.homedir(),
    os.tmpdir(),
    DEFAULT_TARGET_REPO,
    DEFAULT_FLEET_REPO,
  ];
  try {
    dynamicRoots.push(fs.realpathSync(os.tmpdir()));
  } catch {
    // ignore if os.tmpdir() cannot be realpath-resolved
  }
  for (const rawPrefix of dynamicRoots) {
    if (typeof rawPrefix !== 'string') continue;
    const prefix = rawPrefix.replace(/\/+/g, '/').replace(/\/+$/, '');
    if (!prefix || prefix === '/') continue;
    if (normSlash === prefix || normSlash.startsWith(`${prefix}/`)) {
      return true;
    }
  }
  if (HOST_PROTECTED_EXACT_DIRS.has(normSlash)) {
    return true;
  }
  for (const prefix of HOST_PROTECTED_PREFIXES) {
    if (normSlash.startsWith(prefix)) {
      return true;
    }
  }

  // (d) Any real out-of-sandbox file/dir/symlink on disk with >= 2 non-empty segments
  if (normSlash !== '/') {
    const segments = normSlash.split('/').filter(Boolean);
    if (segments.length >= 2) {
      try {
        fs.lstatSync(val);
        return true;
      } catch (err) {
        if (err && err.code !== 'ENOENT' && err.code !== 'ENOTDIR') {
          return true;
        }
      }
    }
  }

  return false;
}

function assertCleanTypedBytes(val, label) {
  for (const sym of Object.getOwnPropertySymbols(val)) {
    const desc = Object.getOwnPropertyDescriptor(val, sym);
    if (desc && !('value' in desc)) {
      throw new Error(`${label}[${String(sym)}] must not be a getter/accessor property`);
    }
    throw new Error(`${label} must not define custom Symbol property ${String(sym)}`);
  }
  const len = TYPED_ARRAY_BYTE_LENGTH.call(val);
  const names = Object.getOwnPropertyNames(val);
  if (names.length !== len) {
    for (const k of names) {
      const desc = Object.getOwnPropertyDescriptor(val, k);
      if (desc && !('value' in desc)) {
        throw new Error(`${label}.${k} must not be a getter/accessor property`);
      }
    }
    throw new Error(`${label} must not define extra own properties on binary payload`);
  }
  return len;
}

function assertSandboxedPath(val, workRoot, label, baseDir = process.cwd()) {
  if (
    typeof val !== 'string'
    || val.trim().length === 0
    || val.includes('\0')
    || !isPathWithinSandbox(val, workRoot, baseDir)
  ) {
    throw new Error(`${label} escapes self-test sandbox: ${typeof val === 'string' ? val : typeof val}`);
  }
}

function snapshotAndValidateNestedValue(val, workRoot, label, seen = new WeakSet(), depth = 0) {
  if (depth > MAX_SANDBOX_NEST_DEPTH) {
    throw new Error(`${label} exceeds maximum sandbox nesting depth (${MAX_SANDBOX_NEST_DEPTH})`);
  }
  if (
    val === null
    || val === undefined
    || typeof val === 'boolean'
    || typeof val === 'number'
    || typeof val === 'bigint'
  ) {
    return val;
  }
  if (typeof val === 'string') {
    if (val.includes('\0')) {
      throw new Error(`${label} must not contain NUL bytes`);
    }
    if (
      path.isAbsolute(val)
      && !isPathWithinSandbox(val, workRoot)
      && isLikelyHostFilesystemEscape(val, workRoot)
    ) {
      throw new Error(`${label} escapes self-test sandbox: ${val}`);
    }
    return val;
  }
  if (ArrayBuffer.isView(val) && types.isUint8Array(val)) {
    const proto = Object.getPrototypeOf(val);
    const isBuf = Buffer.isBuffer(val) && proto === Buffer.prototype;
    const isRawU8 = !Buffer.isBuffer(val) && proto === Uint8Array.prototype;
    if (isBuf || isRawU8) {
      const len = assertCleanTypedBytes(val, label);
      const ab = TYPED_ARRAY_BUFFER.call(val);
      const offset = TYPED_ARRAY_BYTE_OFFSET.call(val);
      const view = new Uint8Array(ab, offset, len);
      if (isBuf) {
        const copy = Buffer.allocUnsafe(len);
        copy.set(view);
        return copy;
      }
      const copy = new Uint8Array(len);
      copy.set(view);
      return copy;
    }
  }
  if (Array.isArray(val)) {
    if (seen.has(val)) {
      throw new Error(`${label} must not contain circular references`);
    }
    assertNoArrayAccessorOrHiddenProps(val, label);
    seen.add(val);
    try {
      const out = new Array(val.length);
      for (let i = 0; i < val.length; i++) {
        const desc = Object.getOwnPropertyDescriptor(val, i);
        if (desc === undefined) {
          if (String(i) in val) {
            throw new Error(`${label}[${i}] must not be prototype-inherited`);
          }
          out[i] = undefined;
          continue;
        }
        if (!('value' in desc) || !desc.enumerable) {
          throw new Error(`${label}[${i}] must be an own enumerable data property`);
        }
        out[i] = snapshotAndValidateNestedValue(desc.value, workRoot, `${label}[${i}]`, seen, depth + 1);
      }
      return out;
    } finally {
      seen.delete(val);
    }
  }
  if (isPlainObject(val)) {
    if (seen.has(val)) {
      throw new Error(`${label} must not contain circular references`);
    }
    assertNoAccessorOrHiddenProps(val, Object.getOwnPropertyNames(val), label);
    seen.add(val);
    try {
      const out = {};
      for (const k of Object.keys(val)) {
        const desc = Object.getOwnPropertyDescriptor(val, k);
        if (desc && 'value' in desc && desc.enumerable) {
          setOwnDataProp(
            out,
            k,
            snapshotAndValidateNestedValue(desc.value, workRoot, `${label}.${k}`, seen, depth + 1),
          );
        }
      }
      return out;
    } finally {
      seen.delete(val);
    }
  }
  throw new Error(`${label} must be a plain object, array, Uint8Array/Buffer, or primitive (got ${typeof val})`);
}

/**
 * Component-by-component POSIX path resolver that dereferences BOTH existing and
 * dangling symlinks (including multi-hop symlink chains) up to `MAX_SYMLINK_HOPS`
 * without prematurely collapsing `..` across symlinks. Returns `null` on NUL bytes,
 * symlink loops, or unreadable path components (fail closed).
 */
function resolveRealOrLexical(targetPath, baseDir = process.cwd()) {
  if (typeof targetPath !== 'string' || targetPath.length === 0 || targetPath.includes('\0')) {
    return null;
  }
  const effectiveBase = typeof baseDir === 'string' && baseDir.length > 0 ? baseDir : process.cwd();
  if (effectiveBase.includes('\0')) {
    return null;
  }
  const sepRe = path.sep === '/' ? /\/+/ : /[\\/]+/;
  const root = path.parse(path.resolve('/')).root;
  const rawBase = path.isAbsolute(effectiveBase)
    ? effectiveBase
    : `${process.cwd()}${path.sep}${effectiveBase}`;
  const rawCombined = path.isAbsolute(targetPath)
    ? targetPath
    : `${rawBase}${path.sep}${targetPath}`;
  const queue = rawCombined.slice(root.length).split(sepRe).filter((seg) => seg !== '' && seg !== '.');
  let prefix = root;
  let hops = 0;

  while (queue.length > 0) {
    const part = queue.shift();
    if (part === '' || part === '.') continue;
    if (part === '..') {
      prefix = path.dirname(prefix);
      continue;
    }
    const nextPrefix = path.join(prefix, part);
    let st;
    try {
      st = fs.lstatSync(nextPrefix);
    } catch (err) {
      if (err && (err.code === 'ENOENT' || err.code === 'ENOTDIR')) {
        prefix = nextPrefix;
        continue;
      }
      return null;
    }

    if (st.isSymbolicLink()) {
      hops += 1;
      if (hops > MAX_SYMLINK_HOPS) {
        return null;
      }
      let linkTarget;
      try {
        linkTarget = fs.readlinkSync(nextPrefix);
      } catch {
        return null;
      }
      if (typeof linkTarget !== 'string' || linkTarget.includes('\0')) {
        return null;
      }
      if (path.isAbsolute(linkTarget)) {
        prefix = root;
        const targetParts = linkTarget.slice(root.length).split(sepRe).filter((seg) => seg !== '' && seg !== '.');
        queue.unshift(...targetParts);
      } else {
        const targetParts = linkTarget.split(sepRe).filter((seg) => seg !== '' && seg !== '.');
        queue.unshift(...targetParts);
      }
      continue;
    }

    prefix = nextPrefix;
  }

  return prefix;
}

function isPathWithinSandbox(candidatePath, sandboxRoot, baseDir = process.cwd()) {
  if (typeof candidatePath !== 'string' || candidatePath.trim().length === 0 || candidatePath.includes('\0')) {
    return false;
  }
  const effectiveBase = typeof baseDir === 'string' && baseDir.length > 0 ? baseDir : process.cwd();
  if (effectiveBase.includes('\0')) {
    return false;
  }
  const sandboxReal = fs.realpathSync(path.resolve(sandboxRoot));
  const posixReal = resolveRealOrLexical(candidatePath, effectiveBase);
  const lexicalCandidate = path.isAbsolute(candidatePath)
    ? path.resolve(candidatePath)
    : path.resolve(path.resolve(effectiveBase), candidatePath);
  const lexicalReal = resolveRealOrLexical(lexicalCandidate, effectiveBase);
  if (!posixReal || !lexicalReal) return false;
  for (const resolved of [posixReal, lexicalReal]) {
    const rel = path.relative(sandboxReal, resolved);
    if (rel === '..' || rel.startsWith(`..${path.sep}`) || path.isAbsolute(rel)) {
      return false;
    }
  }
  return true;
}

/**
 * Validate the return value of a Phase 4 mutation `apply(compliantCtx, mutDir)`.
 * Prevents anti-cheat bypasses and sandbox escapes:
 * - rejects non-plain objects (including `Object.create(compliantCtx)`), arrays, null, primitives
 * - rejects getters/accessors, non-enumerable, or prototype-inherited security-critical properties
 * - snapshots validated own enumerable data properties ONCE into a fresh plain object (zero TOCTOU!)
 * - strictly allowlists `driveMode` to `'local-dir'` | `'mock-json'`
 * - enforces symlink-aware (including dangling & multi-hop symlinks) + NUL-free sandbox containment
 *   for `repoRoot`, `fleetRoot`, `drivePath`, and any `targets.{repoRoot,fleetRoot}`
 */
export function resolveAndValidateMutationContext(applied, workRoot) {
  if (!isPlainObject(applied)) {
    throw new Error('Mutation apply() must return a non-null plain context object or { ctx, cleanup? }');
  }
  assertNoAccessorOrHiddenProps(applied, ['ctx', 'cleanup'], 'Mutation apply() return');

  const hasOwnCtx = Object.hasOwn(applied, 'ctx');
  const mutCtx = hasOwnCtx ? Object.getOwnPropertyDescriptor(applied, 'ctx').value : applied;
  if (!isPlainObject(mutCtx)) {
    throw new Error('Mutation apply() returned invalid ctx (must be a non-null plain object)');
  }
  assertNoAccessorOrHiddenProps(mutCtx, SECURITY_CRITICAL_CTX_KEYS, 'Mutation ctx');

  // Snapshot all own enumerable data properties ONCE into a brand-new plain object
  // (using setOwnDataProp and skipping '__proto__' so Object.getPrototypeOf(snapshot) can never be mutated)
  const snapshot = {};
  for (const key of Object.keys(mutCtx)) {
    if (key === '__proto__') continue;
    const desc = Object.getOwnPropertyDescriptor(mutCtx, key);
    if (desc && 'value' in desc && desc.enumerable) {
      setOwnDataProp(snapshot, key, desc.value);
    }
  }

  if (typeof snapshot.repoRoot !== 'string' || snapshot.repoRoot.trim().length === 0 || snapshot.repoRoot.includes('\0')) {
    throw new Error('Mutation ctx.repoRoot must be a non-empty string without NUL bytes inside the self-test sandbox');
  }
  if (!isPathWithinSandbox(snapshot.repoRoot, workRoot)) {
    throw new Error(`Mutation ctx.repoRoot escapes self-test sandbox: ${snapshot.repoRoot}`);
  }

  if (snapshot.fleetRoot === undefined) {
    setOwnDataProp(snapshot, 'fleetRoot', null);
  } else if (snapshot.fleetRoot !== null) {
    if (
      typeof snapshot.fleetRoot !== 'string'
      || snapshot.fleetRoot.trim().length === 0
      || snapshot.fleetRoot.includes('\0')
      || !isPathWithinSandbox(snapshot.fleetRoot, workRoot)
    ) {
      throw new Error(`Mutation ctx.fleetRoot escapes self-test sandbox: ${typeof snapshot.fleetRoot === 'string' ? snapshot.fleetRoot : typeof snapshot.fleetRoot}`);
    }
  }

  if (typeof snapshot.driveMode !== 'string' || !ALLOWED_SANDBOX_DRIVE_MODES.has(snapshot.driveMode)) {
    throw new Error(`Mutation ctx.driveMode must be "local-dir" or "mock-json" (got ${JSON.stringify(snapshot.driveMode)})`);
  }

  if (snapshot.drivePath === undefined) {
    setOwnDataProp(snapshot, 'drivePath', null);
  } else if (snapshot.drivePath !== null) {
    if (
      typeof snapshot.drivePath !== 'string'
      || snapshot.drivePath.trim().length === 0
      || snapshot.drivePath.includes('\0')
      || !isPathWithinSandbox(snapshot.drivePath, workRoot)
    ) {
      throw new Error(`Mutation ctx.drivePath escapes self-test sandbox: ${typeof snapshot.drivePath === 'string' ? snapshot.drivePath : typeof snapshot.drivePath}`);
    }
  }

  if (snapshot.targets !== undefined) {
    if (!isPlainObject(snapshot.targets)) {
      throw new Error('Mutation ctx.targets must be a plain object when provided');
    }
    assertNoAccessorOrHiddenProps(
      snapshot.targets,
      [...SANDBOX_TARGET_PATH_KEYS, ...SANDBOX_TARGET_NESTED_KEYS, ...Object.getOwnPropertyNames(snapshot.targets)],
      'Mutation ctx.targets',
    );
    const targetsSnap = {};
    for (const k of Object.keys(snapshot.targets)) {
      const desc = Object.getOwnPropertyDescriptor(snapshot.targets, k);
      if (desc && 'value' in desc && desc.enumerable) {
        setOwnDataProp(targetsSnap, k, desc.value);
      }
    }
    for (const targetKey of SANDBOX_TARGET_PATH_KEYS) {
      if (Object.hasOwn(targetsSnap, targetKey) && targetsSnap[targetKey] !== undefined && targetsSnap[targetKey] !== null) {
        assertSandboxedPath(targetsSnap[targetKey], workRoot, `Mutation ctx.targets.${targetKey}`);
      }
    }

    // Validate & snapshot nested path maps: targets.crates & targets.wasmModules
    for (const mapKey of ['crates', 'wasmModules']) {
      if (Object.hasOwn(targetsSnap, mapKey) && targetsSnap[mapKey] !== undefined && targetsSnap[mapKey] !== null) {
        const rawMap = targetsSnap[mapKey];
        if (!isPlainObject(rawMap)) {
          throw new Error(`Mutation ctx.targets.${mapKey} must be a plain object when provided`);
        }
        assertNoAccessorOrHiddenProps(rawMap, Object.getOwnPropertyNames(rawMap), `Mutation ctx.targets.${mapKey}`);
        const mapSnap = {};
        for (const entryKey of Object.keys(rawMap)) {
          const desc = Object.getOwnPropertyDescriptor(rawMap, entryKey);
          if (!desc || !('value' in desc) || !desc.enumerable) continue;
          const entryVal = desc.value;
          if (entryVal !== undefined && entryVal !== null) {
            assertSandboxedPath(entryVal, workRoot, `Mutation ctx.targets.${mapKey}.${entryKey}`);
          }
          setOwnDataProp(mapSnap, entryKey, entryVal);
        }
        setOwnDataProp(targetsSnap, mapKey, mapSnap);
      }
    }

    // Validate & snapshot targets.apps.<appId> entries
    if (Object.hasOwn(targetsSnap, 'apps') && targetsSnap.apps !== undefined && targetsSnap.apps !== null) {
      const rawApps = targetsSnap.apps;
      if (!isPlainObject(rawApps)) {
        throw new Error('Mutation ctx.targets.apps must be a plain object when provided');
      }
      assertNoAccessorOrHiddenProps(rawApps, Object.getOwnPropertyNames(rawApps), 'Mutation ctx.targets.apps');
      const appsSnap = {};
      for (const appId of Object.keys(rawApps)) {
        const appDesc = Object.getOwnPropertyDescriptor(rawApps, appId);
        if (!appDesc || !('value' in appDesc) || !appDesc.enumerable) continue;
        const appRaw = appDesc.value;
        if (appRaw === undefined || appRaw === null) {
          setOwnDataProp(appsSnap, appId, appRaw);
          continue;
        }
        if (!isPlainObject(appRaw)) {
          throw new Error(`Mutation ctx.targets.apps.${appId} must be a plain object`);
        }
        assertNoAccessorOrHiddenProps(
          appRaw,
          [...SANDBOX_APP_PATH_KEYS, ...Object.getOwnPropertyNames(appRaw)],
          `Mutation ctx.targets.apps.${appId}`,
        );
        const appSnap = {};
        for (const fieldKey of Object.keys(appRaw)) {
          const fDesc = Object.getOwnPropertyDescriptor(appRaw, fieldKey);
          if (!fDesc || !('value' in fDesc) || !fDesc.enumerable) continue;
          const fieldVal = fDesc.value;
          if (SANDBOX_APP_PATH_KEYS_SET.has(fieldKey)) {
            if (fieldVal !== undefined && fieldVal !== null) {
              assertSandboxedPath(fieldVal, workRoot, `Mutation ctx.targets.apps.${appId}.${fieldKey}`);
            }
            setOwnDataProp(appSnap, fieldKey, fieldVal);
          } else {
            setOwnDataProp(
              appSnap,
              fieldKey,
              snapshotAndValidateNestedValue(fieldVal, workRoot, `Mutation ctx.targets.apps.${appId}.${fieldKey}`),
            );
          }
        }
        setOwnDataProp(appsSnap, appId, appSnap);
      }
      setOwnDataProp(targetsSnap, 'apps', appsSnap);
    }

    // Validate & snapshot targets.gitFixture
    if (Object.hasOwn(targetsSnap, 'gitFixture') && targetsSnap.gitFixture !== undefined && targetsSnap.gitFixture !== null) {
      const rawGf = targetsSnap.gitFixture;
      if (!isPlainObject(rawGf)) {
        throw new Error('Mutation ctx.targets.gitFixture must be a plain object when provided');
      }
      assertNoAccessorOrHiddenProps(
        rawGf,
        [...SANDBOX_GIT_FIXTURE_PATH_KEYS, 'patches', ...Object.getOwnPropertyNames(rawGf)],
        'Mutation ctx.targets.gitFixture',
      );
      const gfSnap = {};
      for (const fieldKey of Object.keys(rawGf)) {
        const fDesc = Object.getOwnPropertyDescriptor(rawGf, fieldKey);
        if (!fDesc || !('value' in fDesc) || !fDesc.enumerable) continue;
        const fieldVal = fDesc.value;
        if (SANDBOX_GIT_FIXTURE_PATH_KEYS_SET.has(fieldKey)) {
          if (fieldVal !== undefined && fieldVal !== null) {
            assertSandboxedPath(fieldVal, workRoot, `Mutation ctx.targets.gitFixture.${fieldKey}`);
          }
          setOwnDataProp(gfSnap, fieldKey, fieldVal);
        } else if (fieldKey === 'patches') {
          if (fieldVal === undefined || fieldVal === null) {
            setOwnDataProp(gfSnap, fieldKey, fieldVal);
          } else {
            if (!Array.isArray(fieldVal)) {
              throw new Error('Mutation ctx.targets.gitFixture.patches must be an array when provided');
            }
            assertNoArrayAccessorOrHiddenProps(fieldVal, 'Mutation ctx.targets.gitFixture.patches');
            const patchesSnap = new Array(fieldVal.length);
            for (let i = 0; i < fieldVal.length; i++) {
              const pDesc = Object.getOwnPropertyDescriptor(fieldVal, i);
              if (pDesc === undefined) {
                if (String(i) in fieldVal) {
                  throw new Error(`Mutation ctx.targets.gitFixture.patches[${i}] must not be prototype-inherited`);
                }
                patchesSnap[i] = undefined;
                continue;
              }
              if (!('value' in pDesc) || !pDesc.enumerable) {
                throw new Error(`Mutation ctx.targets.gitFixture.patches[${i}] must be an own enumerable data property`);
              }
              const patchItem = pDesc.value;
              if (isPlainObject(patchItem)) {
                assertNoAccessorOrHiddenProps(
                  patchItem,
                  ['fullPath', ...Object.getOwnPropertyNames(patchItem)],
                  `Mutation ctx.targets.gitFixture.patches[${i}]`,
                );
                const patchSnap = {};
                for (const pk of Object.keys(patchItem)) {
                  const pkDesc = Object.getOwnPropertyDescriptor(patchItem, pk);
                  if (!pkDesc || !('value' in pkDesc) || !pkDesc.enumerable) continue;
                  const pv = pkDesc.value;
                  if (pk === 'fullPath') {
                    if (pv !== undefined && pv !== null) {
                      assertSandboxedPath(pv, workRoot, `Mutation ctx.targets.gitFixture.patches[${i}].fullPath`);
                    }
                    setOwnDataProp(patchSnap, pk, pv);
                  } else {
                    setOwnDataProp(
                      patchSnap,
                      pk,
                      snapshotAndValidateNestedValue(pv, workRoot, `Mutation ctx.targets.gitFixture.patches[${i}].${pk}`),
                    );
                  }
                }
                patchesSnap[i] = patchSnap;
              } else {
                patchesSnap[i] = snapshotAndValidateNestedValue(
                  patchItem,
                  workRoot,
                  `Mutation ctx.targets.gitFixture.patches[${i}]`,
                );
              }
            }
            setOwnDataProp(gfSnap, fieldKey, patchesSnap);
          }
        } else {
          setOwnDataProp(
            gfSnap,
            fieldKey,
            snapshotAndValidateNestedValue(fieldVal, workRoot, `Mutation ctx.targets.gitFixture.${fieldKey}`),
          );
        }
      }
      setOwnDataProp(targetsSnap, 'gitFixture', gfSnap);
    }

    // Validate & snapshot targets.stdioCommands (permitting command === process.execPath)
    if (Object.hasOwn(targetsSnap, 'stdioCommands') && targetsSnap.stdioCommands !== undefined && targetsSnap.stdioCommands !== null) {
      const rawStdio = targetsSnap.stdioCommands;
      if (!isPlainObject(rawStdio)) {
        throw new Error('Mutation ctx.targets.stdioCommands must be a plain object when provided');
      }
      assertNoAccessorOrHiddenProps(rawStdio, Object.getOwnPropertyNames(rawStdio), 'Mutation ctx.targets.stdioCommands');
      const stdioSnap = {};
      for (const cmdId of Object.keys(rawStdio)) {
        const cDesc = Object.getOwnPropertyDescriptor(rawStdio, cmdId);
        if (!cDesc || !('value' in cDesc) || !cDesc.enumerable) continue;
        const cmdRaw = cDesc.value;
        if (cmdRaw === undefined || cmdRaw === null) {
          setOwnDataProp(stdioSnap, cmdId, cmdRaw);
          continue;
        }
        if (!isPlainObject(cmdRaw)) {
          throw new Error(`Mutation ctx.targets.stdioCommands.${cmdId} must be a plain object`);
        }
        assertNoAccessorOrHiddenProps(
          cmdRaw,
          ['command', 'args', 'cwd', ...Object.getOwnPropertyNames(cmdRaw)],
          `Mutation ctx.targets.stdioCommands.${cmdId}`,
        );
        const cmdSnap = {};
        // Always validate 'cwd' before 'args' regardless of Object.keys() insertion order
        const rawCmdKeys = Object.keys(cmdRaw);
        const orderedCmdKeys = [];
        if (Object.hasOwn(cmdRaw, 'cwd')) orderedCmdKeys.push('cwd');
        if (Object.hasOwn(cmdRaw, 'command')) orderedCmdKeys.push('command');
        for (const k of rawCmdKeys) {
          if (k !== 'cwd' && k !== 'command') orderedCmdKeys.push(k);
        }
        for (const fieldKey of orderedCmdKeys) {
          const fDesc = Object.getOwnPropertyDescriptor(cmdRaw, fieldKey);
          if (!fDesc || !('value' in fDesc) || !fDesc.enumerable) continue;
          const fieldVal = fDesc.value;
          if (fieldKey === 'command') {
            if (fieldVal !== undefined && fieldVal !== null) {
              if (typeof fieldVal !== 'string' || fieldVal.trim().length === 0 || fieldVal.includes('\0')) {
                throw new Error(`Mutation ctx.targets.stdioCommands.${cmdId}.command must be a non-empty string`);
              }
              if (
                fieldVal !== process.execPath
                && fieldVal !== REAL_NODE_EXEC_PATH
                && !isPathWithinSandbox(fieldVal, workRoot)
              ) {
                throw new Error(`Mutation ctx.targets.stdioCommands.${cmdId}.command escapes self-test sandbox: ${fieldVal}`);
              }
            }
            setOwnDataProp(cmdSnap, 'command', fieldVal);
          } else if (fieldKey === 'cwd') {
            if (fieldVal !== undefined && fieldVal !== null) {
              assertSandboxedPath(fieldVal, workRoot, `Mutation ctx.targets.stdioCommands.${cmdId}.cwd`);
            }
            setOwnDataProp(cmdSnap, 'cwd', fieldVal);
          } else if (fieldKey === 'args') {
            if (fieldVal !== undefined && fieldVal !== null) {
              if (!Array.isArray(fieldVal)) {
                throw new Error(`Mutation ctx.targets.stdioCommands.${cmdId}.args must be an array`);
              }
              assertNoArrayAccessorOrHiddenProps(fieldVal, `Mutation ctx.targets.stdioCommands.${cmdId}.args`);
              const baseDir = typeof cmdSnap.cwd === 'string' ? cmdSnap.cwd : process.cwd();
              const argsSnap = new Array(fieldVal.length);
              for (let i = 0; i < fieldVal.length; i++) {
                const aDesc = Object.getOwnPropertyDescriptor(fieldVal, i);
                if (aDesc === undefined) {
                  if (String(i) in fieldVal) {
                    throw new Error(`Mutation ctx.targets.stdioCommands.${cmdId}.args[${i}] must not be prototype-inherited`);
                  }
                  argsSnap[i] = undefined;
                  continue;
                }
                if (!('value' in aDesc) || !aDesc.enumerable) {
                  throw new Error(`Mutation ctx.targets.stdioCommands.${cmdId}.args[${i}] must be an own enumerable data property`);
                }
                const arg = aDesc.value;
                if (typeof arg === 'string') {
                  if (arg.includes('\0')) {
                    throw new Error(`Mutation ctx.targets.stdioCommands.${cmdId}.args[${i}] must not contain NUL bytes`);
                  }
                  if (
                    arg === '.'
                    || arg === '..'
                    || arg.startsWith('./')
                    || arg.startsWith('../')
                    || arg.split('/').includes('..')
                  ) {
                    assertSandboxedPath(arg, workRoot, `Mutation ctx.targets.stdioCommands.${cmdId}.args[${i}]`, baseDir);
                  } else if (
                    path.isAbsolute(arg)
                    && !isPathWithinSandbox(arg, workRoot)
                    && isLikelyHostFilesystemEscape(arg, workRoot)
                  ) {
                    throw new Error(`Mutation ctx.targets.stdioCommands.${cmdId}.args[${i}] escapes self-test sandbox: ${arg}`);
                  }
                  argsSnap[i] = arg;
                } else {
                  argsSnap[i] = snapshotAndValidateNestedValue(
                    arg,
                    workRoot,
                    `Mutation ctx.targets.stdioCommands.${cmdId}.args[${i}]`,
                  );
                }
              }
              setOwnDataProp(cmdSnap, 'args', argsSnap);
            } else {
              setOwnDataProp(cmdSnap, 'args', fieldVal);
            }
          } else {
            setOwnDataProp(
              cmdSnap,
              fieldKey,
              snapshotAndValidateNestedValue(fieldVal, workRoot, `Mutation ctx.targets.stdioCommands.${cmdId}.${fieldKey}`),
            );
          }
        }
        setOwnDataProp(stdioSnap, cmdId, cmdSnap);
      }
      setOwnDataProp(targetsSnap, 'stdioCommands', stdioSnap);
    }

    // Recursively snapshot & validate any other nested objects/arrays (e.g., Wave 2 plugin namespaced maps)
    for (const k of Object.keys(targetsSnap)) {
      if (SANDBOX_TARGET_PATH_KEYS_SET.has(k) || SANDBOX_TARGET_NESTED_KEYS_SET.has(k)) {
        continue;
      }
      setOwnDataProp(
        targetsSnap,
        k,
        snapshotAndValidateNestedValue(targetsSnap[k], workRoot, `Mutation ctx.targets.${k}`),
      );
    }

    setOwnDataProp(snapshot, 'targets', targetsSnap);
  }

  if (snapshot.endpoints !== undefined && snapshot.endpoints !== null) {
    if (!isPlainObject(snapshot.endpoints)) {
      throw new Error('Mutation ctx.endpoints must be a plain object when provided');
    }
    assertNoAccessorOrHiddenProps(
      snapshot.endpoints,
      ['gemini', ...Object.getOwnPropertyNames(snapshot.endpoints)],
      'Mutation ctx.endpoints',
    );
    const endpointsSnap = {};
    for (const k of Object.keys(snapshot.endpoints)) {
      const desc = Object.getOwnPropertyDescriptor(snapshot.endpoints, k);
      if (!desc || !('value' in desc) || !desc.enumerable) continue;
      if (k === 'gemini' && desc.value !== undefined && desc.value !== null) {
        const rawGemini = desc.value;
        if (isPlainObject(rawGemini)) {
          assertNoAccessorOrHiddenProps(
            rawGemini,
            ['certDir', ...Object.getOwnPropertyNames(rawGemini)],
            'Mutation ctx.endpoints.gemini',
          );
          const geminiSnap = {};
          for (const gk of Object.keys(rawGemini)) {
            const gDesc = Object.getOwnPropertyDescriptor(rawGemini, gk);
            if (!gDesc || !('value' in gDesc) || !gDesc.enumerable) continue;
            const gVal = gDesc.value;
            if (gk === 'certDir') {
              if (gVal !== undefined && gVal !== null) {
                assertSandboxedPath(gVal, workRoot, 'Mutation ctx.endpoints.gemini.certDir');
              }
              setOwnDataProp(geminiSnap, gk, gVal);
            } else {
              setOwnDataProp(
                geminiSnap,
                gk,
                snapshotAndValidateNestedValue(gVal, workRoot, `Mutation ctx.endpoints.gemini.${gk}`),
              );
            }
          }
          setOwnDataProp(endpointsSnap, k, geminiSnap);
        } else {
          setOwnDataProp(
            endpointsSnap,
            k,
            snapshotAndValidateNestedValue(rawGemini, workRoot, 'Mutation ctx.endpoints.gemini'),
          );
        }
      } else {
        setOwnDataProp(
          endpointsSnap,
          k,
          snapshotAndValidateNestedValue(desc.value, workRoot, `Mutation ctx.endpoints.${k}`),
        );
      }
    }
    setOwnDataProp(snapshot, 'endpoints', endpointsSnap);
  }

  return snapshot;
}

async function discoverMutationPlugins() {
  const dir = path.join(__dirname, 'mutations');
  if (!fs.existsSync(dir)) return [];
  const files = fs.readdirSync(dir)
    .filter((f) => f.endsWith('_mutations.mjs'))
    .sort(compareCodePoints);

  const mutations = [];
  const seenIds = new Map();
  const seenDirNames = new Map();
  for (const f of files) {
    const fullPath = path.join(dir, f);
    const mod = await import(pathToFileURL(fullPath).href);
    if (typeof mod.getMutations !== 'function') {
      throw new Error(`Mutation plugin ${fullPath} must export getMutations()`);
    }
    const list = await mod.getMutations();
    mutations.push(...validateMutationEntries(list, fullPath, seenIds, seenDirNames));
  }
  return mutations;
}

// ---------------------------------------------------------------------------
// Main 4-Phase Self-Test Orchestrator
// ---------------------------------------------------------------------------

export async function runSelfTest({ timeoutMs = 30000 } = {}) {
  const startedAtIso = new Date().toISOString();
  const startTime = Date.now();
  const workRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'e2e-selftest-'));
  const fixtureRoot = path.join(workRoot, 'compliant-fixtures');
  fs.mkdirSync(fixtureRoot, { recursive: true });

  const sharedCtx = {
    repoRoot: null,
    fleetRoot: null,
    baseRef: 'main',
    headRef: 'HEAD',
    driveMode: 'local-dir',
    drivePath: null,
    endpoints: {},
    targets: {},
    timeoutMs,
    cleanups: [],
  };

  try {
    // Load and execute all *_fixtures.mjs plugins (base_fixtures.mjs always first)
    const fixturePlugins = await discoverFixturePlugins();
    for (const plugin of fixturePlugins) {
      await plugin.setupFixtures(fixtureRoot, sharedCtx);
    }

    const compliantCtxOptions = {
      repoRoot: sharedCtx.repoRoot,
      fleetRoot: sharedCtx.fleetRoot,
      baseRef: sharedCtx.baseRef,
      headRef: sharedCtx.headRef,
      driveMode: sharedCtx.driveMode,
      drivePath: sharedCtx.drivePath,
      endpoints: sharedCtx.endpoints,
      targets: sharedCtx.targets,
      timeoutMs,
    };

    // Phase 1: Core Probe Self-Tests
    const phase1 = await runPhase1CoreProbes(compliantCtxOptions, path.join(workRoot, 'phase1'));

    // Discover domain suites (0 in E2E-1; populated by E2E-2A/2B/2C/2D)
    const { suites, tests: discoveredTests } = await discoverSuites();

    // Phase 2: Compliant Fixture Suite Run (+ runner engine contract check)
    let phase2;
    if (discoveredTests.length > 0) {
      const report = await runTests(discoveredTests, compliantCtxOptions);
      const ok = report.summary.total === discoveredTests.length
        && report.summary.failed === 0
        && report.summary.errored === 0;
      phase2 = {
        phase: 2,
        name: 'Compliant Fixture Suite Run',
        ok,
        suiteCount: suites.length,
        summary: report.summary,
        failedTests: report.results.filter((r) => r.status !== 'PASS').map((r) => ({
          id: r.id,
          status: r.status,
          errorCode: r.errorCode,
          error: r.error,
        })),
      };
    } else {
      // Exercise runTests() engine directly with synthetic pass + MissingArtifactError fail
      const syntheticEngineTests = [
        {
          id: 'engine.selftest.pass',
          tier: 1,
          suite: 'platforms',
          features: [59],
          edgeCases: [],
          title: 'Runner executes passing test with uniform ctx (no isSelfTest flag)',
          tags: ['engine'],
          async run(ctx) {
            ctx.assert.assertEqual('isSelfTest' in ctx, false, 'ctx must NEVER expose isSelfTest');
            ctx.assert.assert(Boolean(ctx.probes.wasm && ctx.probes.git_drive), 'all probes mounted on ctx');
            ctx.note('uniform ctx verified');
          },
        },
        {
          id: 'engine.selftest.missing_artifact',
          tier: 1,
          suite: 'platforms',
          features: [59],
          edgeCases: [],
          title: 'Runner classifies MissingArtifactError as FAIL + MISSING_ARTIFACT',
          tags: ['engine'],
          async run() {
            throw new MissingArtifactError('nonexistent-binary', '/nonexistent/path');
          },
        },
      ];
      const engineReport = await runTests(syntheticEngineTests, compliantCtxOptions);
      const r0 = engineReport.results[0];
      const r1 = engineReport.results[1];
      const engineOk = r0.status === 'PASS'
        && r1.status === 'FAIL'
        && r1.errorCode === 'MISSING_ARTIFACT'
        && engineReport.summary.passed === 1
        && engineReport.summary.failed === 1
        && engineReport.summary.missingArtifacts === 1;
      phase2 = {
        phase: 2,
        name: 'Compliant Fixture Suite Run',
        ok: engineOk,
        suiteCount: 0,
        note: '0 domain *.suite.mjs installed yet (E2E-2A..2D drop-in dirs ready); verified runTests() engine directly.',
        summary: engineReport.summary,
        failedTests: engineOk ? [] : engineReport.results,
      };
    }

    // Phase 3: Empty-Target Zero-False-Pass Audit
    let phase3;
    const emptyRepoDir = path.join(workRoot, 'empty-repo');
    const emptyFleetDir = path.join(workRoot, 'empty-fleet');
    fs.mkdirSync(emptyRepoDir, { recursive: true });
    fs.mkdirSync(emptyFleetDir, { recursive: true });

    const emptyCtxOptions = {
      repoRoot: emptyRepoDir,
      fleetRoot: emptyFleetDir,
      baseRef: 'main',
      headRef: 'HEAD',
      driveMode: 'local-dir',
      drivePath: path.join(workRoot, 'nonexistent-drive-dir'),
      endpoints: {},
      targets: {},
      timeoutMs,
    };

    if (discoveredTests.length > 0) {
      const emptyReport = await runTests(discoveredTests, emptyCtxOptions);
      const falsePasses = emptyReport.results.filter((r) => r.status === 'PASS');
      phase3 = {
        phase: 3,
        name: 'Empty-Target Zero-False-Pass Audit',
        ok: falsePasses.length === 0 && emptyReport.summary.total === discoveredTests.length,
        summary: emptyReport.summary,
        falsePasses: falsePasses.map((r) => ({ id: r.id, suite: r.suite, title: r.title })),
      };
    } else {
      // Verify empty context produces null targets & throws MissingArtifactError cleanly
      const emptyCheck = await runTests(
        [{
          id: 'engine.selftest.empty_target_fails',
          tier: 1,
          suite: 'platforms',
          features: [59],
          edgeCases: [],
          title: 'Empty target repo has zero discovered artifacts and fails honestly',
          tags: ['engine'],
          async run(ctx) {
            ctx.assert.assertFileExists(ctx.targets.conformYaml, '.conform.yaml');
          },
        }],
        emptyCtxOptions,
      );
      const ok = emptyCheck.summary.passed === 0
        && emptyCheck.summary.failed === 1
        && emptyCheck.results[0].errorCode === 'MISSING_ARTIFACT';
      phase3 = {
        phase: 3,
        name: 'Empty-Target Zero-False-Pass Audit',
        ok,
        note: '0 domain *.suite.mjs installed yet; verified empty-repo context produces MISSING_ARTIFACT with 0 false passes.',
        summary: emptyCheck.summary,
        falsePasses: [],
      };
    }

    // Phase 4: Targeted Mutation Fault-Injection Run
    const mutations = await discoverMutationPlugins();
    const testById = new Map(discoveredTests.map((t) => [t.id, t]));
    const mutationResults = [];

    for (const mut of mutations) {
      const mutDir = path.join(workRoot, 'mutations', mut.id.replace(/[^a-zA-Z0-9_-]/g, '_'));
      fs.mkdirSync(mutDir, { recursive: true });
      const targetTests = mut.targetTestIds.map((id) => testById.get(id)).filter(Boolean);
      const missingIds = mut.targetTestIds.filter((id) => !testById.has(id));

      if (missingIds.length > 0 || targetTests.length === 0) {
        mutationResults.push({
          id: mut.id,
          suite: mut.suite,
          description: mut.description,
          ok: false,
          targetedCount: targetTests.length,
          caughtCount: 0,
          error: missingIds.length > 0
            ? `Mutation targets unknown test ID(s): ${missingIds.join(', ')}`
            : 'Mutation resolved to 0 target tests (vacuous mutation forbidden)',
          escapedTestIds: [],
        });
        continue;
      }

      let mutCleanup = null;
      try {
        const applied = await mut.apply(compliantCtxOptions, mutDir);
        if (isPlainObject(applied)) {
          const cleanupDesc = Object.getOwnPropertyDescriptor(applied, 'cleanup');
          if (cleanupDesc && 'value' in cleanupDesc && cleanupDesc.enumerable && typeof cleanupDesc.value === 'function') {
            mutCleanup = cleanupDesc.value;
          }
        }
        const mutCtx = resolveAndValidateMutationContext(applied, workRoot);
        const mutReport = await runTests(targetTests, mutCtx);
        const escaped = mutReport.results.filter((r) => r.status === 'PASS').map((r) => r.id);
        mutationResults.push({
          id: mut.id,
          suite: mut.suite,
          description: mut.description,
          ok: targetTests.length > 0 && escaped.length === 0 && mutReport.summary.total === targetTests.length,
          targetedCount: targetTests.length,
          caughtCount: targetTests.length - escaped.length,
          escapedTestIds: escaped,
          error: escaped.length > 0 ? `Mutation escaped! Tests unexpectedly passed: ${escaped.join(', ')}` : null,
        });
      } catch (err) {
        mutationResults.push({
          id: mut.id,
          suite: mut.suite,
          description: mut.description,
          ok: false,
          targetedCount: targetTests.length,
          caughtCount: 0,
          error: `Mutation apply/run error: ${err?.message ?? String(err)}`,
          escapedTestIds: [],
        });
      } finally {
        if (typeof mutCleanup === 'function') {
          try { await mutCleanup(); } catch { /* ignore */ }
        }
      }
    }

    const phase4 = {
      phase: 4,
      name: 'Targeted Mutation Fault-Injection Run',
      ok: mutationResults.every((m) => m.ok),
      mutationCount: mutationResults.length,
      passed: mutationResults.filter((m) => m.ok).length,
      failed: mutationResults.filter((m) => !m.ok).length,
      note: mutationResults.length === 0
        ? '0 domain *_mutations.mjs targets installed yet (Phase 1 verified 35+ probe-level negative mutations).'
        : null,
      mutations: mutationResults,
    };

    const allOk = phase1.ok && phase2.ok && phase3.ok && phase4.ok;

    return {
      schemaVersion: 1,
      mode: 'self-test',
      ok: allOk,
      startedAt: startedAtIso,
      finishedAt: new Date().toISOString(),
      durationMs: Date.now() - startTime,
      fixturePlugins: fixturePlugins.map((p) => p.name),
      discoveredSuites: suites.length,
      discoveredTests: discoveredTests.length,
      phases: [phase1, phase2, phase3, phase4],
    };
  } finally {
    // Run fixture cleanups in reverse order
    for (let i = sharedCtx.cleanups.length - 1; i >= 0; i--) {
      try {
        await sharedCtx.cleanups[i]();
      } catch {
        // ignore cleanup errors
      }
    }
    fs.rmSync(workRoot, { recursive: true, force: true });
  }
}

export function formatSelfTestSummary(report) {
  const lines = [];
  lines.push('=== E2E Multi-Platform Harness Self-Test Oracle ===');
  lines.push(`Overall : ${report.ok ? 'PASS' : 'FAIL'} (${report.durationMs}ms)`);
  lines.push(`Plugins : fixtures=${report.fixturePlugins.join(', ')} | suites=${report.discoveredSuites} (${report.discoveredTests} tests)`);
  lines.push('');

  for (const p of report.phases) {
    lines.push(`[${p.ok ? 'PASS' : 'FAIL'}] Phase ${p.phase}: ${p.name}`);
    if (p.note) lines.push(`       Note: ${p.note}`);
    if (p.checks) {
      for (const c of p.checks) {
        lines.push(`       [${c.status}] ${c.id} (${c.durationMs}ms)${c.error ? ` -> ${c.error}` : ''}`);
      }
    }
    if (p.failedTests && p.failedTests.length > 0) {
      for (const ft of p.failedTests) {
        lines.push(`       [FAIL] ${ft.id} (${ft.errorCode}): ${ft.error}`);
      }
    }
    if (p.falsePasses && p.falsePasses.length > 0) {
      for (const fp of p.falsePasses) {
        lines.push(`       [FALSE-PASS] ${fp.id} (${fp.suite}): ${fp.title}`);
      }
    }
    if (p.mutations && p.mutations.length > 0) {
      for (const m of p.mutations) {
        lines.push(`       [${m.ok ? 'CAUGHT' : 'ESCAPED'}] ${m.id}: ${m.description}${m.error ? ` -> ${m.error}` : ''}`);
      }
    }
  }
  return lines.join('\n');
}
