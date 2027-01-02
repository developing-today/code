import fs from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import {
  MissingArtifactError,
} from '../../lib/assertions.mjs';
import {
  requireWasmTarget,
} from '../../lib/targets.mjs';

export const suiteMeta = {
  suite: 'platforms',
  name: 'Multi-Platform Runtime, Protocol & Transport Contracts',
  tier: [1, 2],
  description:
    'Verifies roc-stdio, roc-web-wasm, renderer.mjs Chrome CDP spans, zero-WASM semantic HTML5, semantic safety (#13) via real id-render, Plaza ABI v1 across Roc/Rust/Zig, platform-pure, Gopher/Gemini/Telnet/SSH platforms, bidirectional compat, real shell-contract.v1.json & WorldSurface, and real S1/S2 fleet-transport routing (#47/#14).',
  features: [47, 55, 57, 58, 59, 60, 61, 62, 63, 64, 65],
  edgeCases: ['#1', '#2', '#13', '#14'],
};

function requireCoreEndpoint(ctx, primaryKey, fallbackKey) {
  const val = ctx.endpoints?.[primaryKey] ?? ctx.endpoints?.[fallbackKey];
  if (!val) {
    throw new MissingArtifactError(
      `endpoint:${primaryKey}`,
      `Configure ctx.endpoints.${primaryKey} or ctx.endpoints.${fallbackKey}`,
    );
  }
  return val;
}

function resolveDemoAppId(ctx) {
  for (const candidate of ['core-platform-demo', 'tic-tac-toe', 'chess', 'checkers', 'space-invaders', 'demo']) {
    if (ctx.targets?.wasmModules?.[`${candidate}:web`] || ctx.targets?.apps?.[candidate]) {
      return candidate;
    }
  }
  return 'core-platform-demo';
}

function resolveNativeSemanticAppId(ctx) {
  for (const candidate of ['core-platform-demo', 'phpbb', 'sheets', 'docs-viewer']) {
    if (ctx.targets?.apps?.[candidate]) {
      return candidate;
    }
  }
  return 'core-platform-demo';
}

function resolveDemoWebWasm(ctx) {
  const appId = resolveDemoAppId(ctx);
  return requireWasmTarget(ctx, appId, 'web');
}

async function importFreshEsm(filePath) {
  const url = `${pathToFileURL(filePath).href}?v=${Date.now()}_${Math.random().toString(36).slice(2)}`;
  return import(url);
}

function stripRocComments(source) {
  return source
    .split('\n')
    .map((line) => line.replace(/#.*$/, ''))
    .join('\n');
}

const VALID_TRANSPORT_LEVELS = new Set(['none', 'read', 'bidirectional', 'write-capable', 'sync-equivalent']);
const VALID_TRANSPORT_SHAPES = new Set(['transport', 'proxy']);
const VALID_IDENTITY_BINDINGS = new Set(['cryptographic', 'mapped', 'none']);

function validateS1TransportRegistry(doc) {
  const errors = [];
  if (!doc || typeof doc !== 'object') {
    return { ok: false, errors: ['registry must be a JSON object'] };
  }
  if (doc.schema_version !== 1) {
    errors.push(`schema_version must be 1, got ${JSON.stringify(doc.schema_version)}`);
  }
  if (!Array.isArray(doc.adapters) || doc.adapters.length === 0) {
    errors.push('adapters must be a non-empty array');
    return { ok: false, errors };
  }
  const seen = new Set();
  for (const a of doc.adapters) {
    if (!a || typeof a !== 'object') {
      errors.push('adapter entry must be an object');
      continue;
    }
    if (!a.name || !/^[a-z][a-z0-9-]*$/.test(a.name)) errors.push(`invalid adapter name: ${a.name}`);
    if (seen.has(a.name)) errors.push(`duplicate adapter: ${a.name}`);
    seen.add(a.name);
    if (!Number.isInteger(a.version) || a.version < 1) errors.push(`invalid version on ${a.name}`);
    if (!VALID_TRANSPORT_SHAPES.has(a.shape)) errors.push(`invalid shape on ${a.name}`);
    if (!a.levels || !VALID_TRANSPORT_LEVELS.has(a.levels.send) || !VALID_TRANSPORT_LEVELS.has(a.levels.receive)) {
      errors.push(`invalid levels on ${a.name}`);
    }
    if (!VALID_IDENTITY_BINDINGS.has(a.identity_binding)) {
      errors.push(`invalid identity_binding on ${a.name}`);
    }
    if (!a.capability_gating || !a.capability_gating.send || !a.capability_gating.receive || !a.capability_gating.revocation) {
      errors.push(`missing capability_gating on ${a.name}`);
    }
    if (a.levels?.send === 'write-capable' && !String(a.capability_gating?.send || '').trim()) {
      errors.push(`write-capable adapter ${a.name} requires non-empty capability_gating.send`);
    }
    if (a.shape === 'proxy') {
      const c = a.custody;
      if (!c || !c.credential_holder || !c.translation_boundary || !c.trust_statement || !c.authority_ceiling) {
        errors.push(`proxy adapter ${a.name} missing required custody declaration`);
      }
    } else if (a.shape === 'transport' && a.custody !== undefined) {
      errors.push(`transport adapter ${a.name} must not declare custody`);
    }
  }
  return { ok: errors.length === 0, errors };
}

export function getTests() {
  return [
    // =========================================================================
    // TIER 1 (6 tests)
    // =========================================================================
    {
      id: 'platforms.stdio.line_protocol_zero_esc_and_display_mode',
      tier: 1,
      suite: 'platforms',
      features: [58, 63],
      edgeCases: ['#1'],
      title: 'Line-oriented stdio & PTY under ID_DISPLAY=text emit zero ESC bytes and reject unknown ID_DISPLAY',
      tags: ['stdio', 'pty', 'display-mode', 'edge-case-1'],
      async run(ctx) {
        ctx.assert.assertDirExists(ctx.repoRoot, 'target repoRoot');
        const stdioPlatformPath = path.join(ctx.repoRoot, 'pkgs', 'id', 'examples', 'roc-stdio', 'platform.roc');
        ctx.assert.assertFileExists(stdioPlatformPath, 'roc-stdio platform.roc');

        const cmdSpec = ctx.targets?.stdioCommands?.core_stdio;
        if (!cmdSpec || !cmdSpec.command) {
          throw new MissingArtifactError('stdioCommands.core_stdio', 'Missing core_stdio command target');
        }

        // 1. Clean line-oriented stdio with ID_DISPLAY=text and 256-color TERM (UTF-8 preserved, 0 ESC bytes)
        const textRes = await ctx.probes.stdio.runStdioSession({
          command: cmdSpec.command,
          args: cmdSpec.args ?? [],
          cwd: cmdSpec.cwd ?? ctx.repoRoot,
          env: { ID_DISPLAY: 'text', TERM: 'xterm-256color' },
          steps: [
            { expectLine: /READY mode=text/ },
            { send: 'hello world ♛┛🚀', expectLine: /ACK: hello world ♛┛🚀/ },
            { send: 'quit', expectLine: /^BYE$/ },
          ],
          timeoutMs: Math.min(ctx.timeoutMs, 10000),
        });
        ctx.probes.stdio.assertCleanLineProtocol(textRes, { expectExitCode: 0, minLines: 3, label: 'ID_DISPLAY=text stdio' });
        const scan = ctx.probes.stdio.scanAnsiEscapes(textRes.stdoutBytes);
        ctx.assert.assertEqual(scan.clean, true, 'ID_DISPLAY=text must produce zero ANSI ESC bytes');
        ctx.assert.assertEqual(scan.escapeCount, 0, 'Escape count must be 0 under ID_DISPLAY=text');

        // 2. Real Linux PTY under Kitty/256-color terminal with ID_DISPLAY=text still emits zero 0x1B bytes
        const ptyRes = await ctx.probes.ssh.runPtyCommand({
          command: cmdSpec.command,
          args: (cmdSpec.args ?? []).map((a) => (a.startsWith('./') && cmdSpec.cwd ? path.resolve(cmdSpec.cwd, a) : a)),
          cols: 100,
          rows: 30,
          env: { ID_DISPLAY: 'text', TERM: 'xterm-kitty' },
          stdinLines: ['ping', 'quit'],
          stdinDelayMs: 80,
          timeoutMs: Math.min(ctx.timeoutMs, 10000),
        });
        ctx.assert.assertEqual(ptyRes.ok, true, `PTY ID_DISPLAY=text exited cleanly (code=${ptyRes.exitCode})`);
        ctx.assert.assertEqual(ptyRes.hasEscByte, false, 'PTY under ID_DISPLAY=text must emit zero ESC bytes');
        ctx.assert.assertEqual(ptyRes.hasAltScreenEnter, false, 'ID_DISPLAY=text must never enter alt-screen');

        // 3. Unknown ID_DISPLAY=bogus fails closed without echoing client input
        const bogusRes = await ctx.probes.stdio.runStdioSession({
          command: cmdSpec.command,
          args: cmdSpec.args ?? [],
          cwd: cmdSpec.cwd ?? ctx.repoRoot,
          env: { ID_DISPLAY: 'bogus_mode_xyz' },
          lines: ['quit'],
          timeoutMs: Math.min(ctx.timeoutMs, 8000),
        });
        ctx.assert.assertNotEqual(bogusRes.exitCode, 0, 'Unknown ID_DISPLAY must exit non-zero');
        const combinedErr = `${bogusRes.stderrText}\n${bogusRes.stdoutText}`;
        ctx.assert.assertIncludes(
          combinedErr,
          'ID_DISPLAY must be one of: auto, alternate, primary, text',
          'Unknown ID_DISPLAY must emit canonical refusal message',
        );
        ctx.assert.assertNotIncludes(combinedErr, 'bogus_mode_xyz', 'Refusal message must not echo unknown client input');

        // 4. OP_LAYOUT == 8 contract in id-worlds/src/world_native.rs
        const worldNativePath = path.join(ctx.repoRoot, 'pkgs', 'id', 'crates', 'id-worlds', 'src', 'world_native.rs');
        ctx.assert.assertFileExists(worldNativePath, 'id-worlds world_native.rs');
        ctx.assert.assertMatch(
          fs.readFileSync(worldNativePath, 'utf8'),
          /const\s+OP_LAYOUT\s*:\s*u8\s*=\s*8\s*;/,
          'world_native.rs must define OP_LAYOUT: u8 = 8',
        );

        // 5. Real Rust contract probe on id_worlds::world_terminal (DisplayMode + zero-ESC TierPresenter)
        const rustProbe = await ctx.probes.rust.runRustContractProbe({
          id: 'platforms-id-worlds-display-mode',
          repoRoot: ctx.repoRoot,
          deps: ['id-worlds', 'id-core'],
          timeoutMs: Math.min(ctx.timeoutMs, 180000),
          mainRs: `
use id_core::world_presentation::{ScreenCell, ScreenSurface};
use id_worlds::world_terminal::{DisplayMode, PresentationTier, TerminalProfile, TierPresenter};

fn make_screen(line: &str) -> ScreenSurface {
    let cells: Vec<ScreenCell> = line
        .chars()
        .map(|c| ScreenCell {
            symbol: c.to_string(),
            fg: 0,
            bg: 0,
            bold: false,
            italic: false,
            strike: false,
            dim: false,
            opacity: None,
            columns: 1,
            token: None,
        })
        .collect();
    ScreenSurface::from_cells(cells.len(), 1, cells).expect("valid ScreenSurface")
}

fn main() {
    assert_eq!(DisplayMode::ENV_NAME, "ID_DISPLAY");
    assert_eq!(DisplayMode::parse("auto"), Some(DisplayMode::Auto));
    assert_eq!(DisplayMode::parse("alternate"), Some(DisplayMode::Alternate));
    assert_eq!(DisplayMode::parse("primary"), Some(DisplayMode::Primary));
    assert_eq!(DisplayMode::parse("text"), Some(DisplayMode::Text));
    assert_eq!(DisplayMode::parse("bogus"), None);
    assert_eq!(DisplayMode::parse("TEXT"), None);
    assert!(!DisplayMode::Text.uses_alt_screen());
    assert!(!DisplayMode::Primary.uses_alt_screen());
    assert!(DisplayMode::Alternate.uses_alt_screen());
    assert!(DisplayMode::Auto.uses_alt_screen());

    let mut presenter = TierPresenter::for_mode(TerminalProfile::default(), DisplayMode::Text);
    assert_eq!(presenter.tier(), PresentationTier::Tier3);
    let rendered = presenter.render_screen(&make_screen("hello world"));
    assert!(!rendered.contains('\\x1b'), "DisplayMode::Text presenter must emit zero ESC bytes");
    assert!(rendered.contains("hello world"));

    println!("__PROBE_RESULT__:{{\\"text_esc_free\\":true,\\"tier3\\":true}}");
}
`,
        });
        ctx.assert.assertEqual(rustProbe.ok, true, `id-worlds DisplayMode Rust probe failed: ${rustProbe.error ?? rustProbe.stderr}`);
        ctx.assert.assertEqual(rustProbe.result?.text_esc_free, true);
      },
    },

    {
      id: 'platforms.wasm.web_abi_zero_imports_and_lifecycle',
      tier: 1,
      suite: 'platforms',
      features: [59],
      edgeCases: ['#2'],
      title: 'roc-web-wasm compiles import-free with all 15 Web ABI v1 exports and clean snapshot/restore lifecycle',
      tags: ['wasm', 'web-abi-v1', 'zero-imports', 'edge-case-2'],
      async run(ctx) {
        const wasmPath = resolveDemoWebWasm(ctx);
        ctx.assert.assertFileExists(wasmPath, 'web WASM artifact');

        const validation = await ctx.probes.wasm.validateWasm(wasmPath, {
          prefix: 'web',
          requireDiagnostics: true,
          runWasmTools: true,
          timeoutMs: Math.min(ctx.timeoutMs, 15000),
        });
        ctx.assert.assertEqual(validation.ok, true, `validateWasm failed: ${validation.errors.join('; ')}`);
        ctx.assert.assertEqual(validation.wasmToolsValidated, true, 'wasm-tools validate must succeed');

        const zeroImports = await ctx.probes.wasm.checkZeroImports(wasmPath, {
          runWasmTools: true,
          timeoutMs: Math.min(ctx.timeoutMs, 15000),
        });
        ctx.assert.assertEqual(zeroImports.ok, true, `Zero-import check failed: ${zeroImports.error}`);
        ctx.assert.assertEqual(zeroImports.importCount, 0, 'Web WASM must have strictly zero imports');
        ctx.assert.assertEqual(zeroImports.watHasImport, false, 'WAT disassembly must contain zero (import ...) declarations');
        ctx.assert.assertEqual(zeroImports.instantiated, true, 'WebAssembly.instantiate(mod, {}) must succeed');

        const exportCheck = await ctx.probes.wasm.inspectExports(wasmPath, {
          prefix: 'web',
          requireDiagnostics: true,
        });
        ctx.assert.assertEqual(exportCheck.ok, true, `Missing Web ABI v1 exports: ${exportCheck.missing.join(', ')}`);
        ctx.assert.assertEqual(exportCheck.hasAllWebAbiV1, true, 'All 15 WEB_REQUIRED_EXPORTS must be present');

        const lifecycle = await ctx.probes.wasm.runWebWasmLifecycle(
          wasmPath,
          [{ participant: 1, input: 'step' }, { hostEvent: { type: 'tick', n: 1 } }],
          {
            prefix: 'web',
            layoutWidth: 80,
            layoutHeight: 24,
            runWasmTools: true,
            verifyRestore: true,
            verifyMalformedRestore: true,
            strictScreenLengthKey: true,
          },
        );
        ctx.assert.assertEqual(lifecycle.ok, true, `Web WASM lifecycle failed: ${(lifecycle.errors ?? []).join('; ')}`);
        ctx.assert.assertEqual(lifecycle.abiVersion, 1, 'web_abi_version() must return 1');
        ctx.assert.assertEqual(lifecycle.snapshotRoundTrip?.ok, true, 'Snapshot/restore round-trip must be exact');
        ctx.assert.assertEqual(lifecycle.malformedRestore?.ok, true, 'Malformed restore must remain total without trapping');
      },
    },

    {
      id: 'platforms.web.renderer_screen_spans_chrome_cdp',
      tier: 1,
      suite: 'platforms',
      features: [59, 61],
      edgeCases: ['#2'],
      title: 'renderer.mjs renders canonical Screen JSON v1 length spans in real Chrome CDP and embed slot has noscript fallback',
      tags: ['dom', 'chrome-cdp', 'renderer', 'wasm-embed', 'edge-case-2'],
      async run(ctx) {
        const rendererPath = ctx.targets?.rendererPath
          ?? path.join(ctx.repoRoot, 'pkgs', 'id', 'examples', 'roc-web-wasm', 'web', 'renderer.mjs');
        ctx.assert.assertFileExists(rendererPath, 'roc-web-wasm renderer.mjs');

        const screenDoc = {
          kind: 'screen',
          version: 1,
          width: 10,
          height: 1,
          rows: ['Hi E2E OK!'],
          styles: [[
            { x: 0, length: 2, fg: 196, bg: 21, bold: true },
            { x: 3, length: 3, fg: 46, bg: 21, bold: false },
          ]],
        };
        const domRes = await ctx.probes.dom.verifyRendererScreenSpans(rendererPath, screenDoc, {
          timeoutMs: Math.min(ctx.timeoutMs, 15000),
        });
        ctx.assert.assertEqual(domRes.ok, true, `renderer.mjs failed Chrome CDP span verification: ${JSON.stringify(domRes)}`);
        ctx.assert.assertEqual(domRes.spanCount, 2, 'Expected 2 styled spans rendered from canonical span.length');
        ctx.assert.assertEqual(domRes.spans[0].text, 'Hi', 'First styled span text must match');
        ctx.assert.assertEqual(domRes.spans[1].text, 'E2E', 'Second styled span text must match');
        ctx.assert.assertEqual(domRes.pageErrors.length, 0, 'Chrome CDP must report zero page errors');

        // Verify WASM-in-HTML <roc-wasm-app> embed + <noscript> fallback over HTTP
        const httpBase = requireCoreEndpoint(ctx, 'coreHttp', 'http');
        const embedAppId = resolveDemoAppId(ctx);
        const embedRes = await ctx.probes.http.httpRequest(`${httpBase}/embed/${embedAppId}`, {
          timeoutMs: Math.min(ctx.timeoutMs, 10000),
        });
        ctx.assert.assertEqual(embedRes.status, 200, 'WASM-in-HTML embed route must return 200');
        const embedCheck = ctx.probes.http.assertWasmInHtmlEmbed(embedRes.bytes, embedAppId);
        ctx.assert.assertEqual(embedCheck.ok, true, 'Embed page must contain valid <roc-wasm-app> and <noscript> fallback');
      },
    },

    {
      id: 'platforms.html.native_zero_wasm_semantic_surface',
      tier: 1,
      suite: 'platforms',
      features: [60, 62],
      edgeCases: ['#13'],
      title: 'Native semantic HTML5 platform serves accessible landmarks/forms with zero WASM, zero canvas, and zero ESC',
      tags: ['html', 'zero-wasm', 'semantic', 'chrome-cdp', 'edge-case-13'],
      async run(ctx) {
        ctx.assert.assertFileExists(
          path.join(ctx.repoRoot, 'pkgs', 'id', 'crates', 'id-platform-html', 'Cargo.toml'),
          'id-platform-html Cargo.toml',
        );
        const httpBase = requireCoreEndpoint(ctx, 'coreHttp', 'http');
        const nativeAppId = resolveNativeSemanticAppId(ctx);
        const url = `${httpBase}/native/${nativeAppId}`;
        const res = await ctx.probes.http.httpRequest(url, { timeoutMs: Math.min(ctx.timeoutMs, 10000) });
        ctx.assert.assertEqual(res.status, 200, `Expected 200 on ${url}`);

        const missingRes = await ctx.probes.http.httpRequest(`${httpBase}/native/nonexistent-app-v36`, {
          timeoutMs: Math.min(ctx.timeoutMs, 10000),
        });
        ctx.assert.assertEqual(missingRes.status, 404, 'Unknown app on /native/* must fail closed with 404');

        const semantic = ctx.probes.http.assertNativeSemanticHtmlNoWasm(res.bytes, {
          allowEmbedSlot: false,
          requireLandmarks: true,
        });
        ctx.assert.assertEqual(semantic.ok, true, 'Zero-WASM semantic HTML check must pass');
        ctx.assert.assertEqual(semantic.hasForm, true, 'Native semantic page must render real HTML <form>');
        ctx.assert.assertEqual(semantic.hasTable, true, 'Native semantic page must render real HTML <table>');
        ctx.assert.assertEqual(semantic.hasCanvas, false, 'Native semantic page must never use <canvas>');
        ctx.assert.assertEqual(semantic.hasWebAssemblyRef, false, 'Native semantic page must not reference WebAssembly');
        ctx.assert.assertEqual(semantic.hasWasmFileRef, false, 'Native semantic page must not reference .wasm files');

        // Verify accessible DOM landmarks and named interactive controls inside real headless Chrome
        const browser = await ctx.probes.dom.launchBrowser({ timeoutMs: Math.min(ctx.timeoutMs, 15000) });
        try {
          const page = await browser.openPage(url, { width: 1024, height: 768 });
          const audit = await page.evaluate(`(() => {
            const buttons = [...document.querySelectorAll('button')];
            const unnamedButtons = buttons.filter(b => !(b.textContent || b.getAttribute('aria-label') || '').trim()).length;
            const inputs = [...document.querySelectorAll('input')];
            const unlabeledInputs = inputs.filter(i => {
              const id = i.getAttribute('id');
              const hasLabel = id && document.querySelector('label[for="' + id + '"]');
              return !hasLabel && !i.getAttribute('aria-label');
            }).length;
            const hasMain = Boolean(document.querySelector('main'));
            const hasNav = Boolean(document.querySelector('nav'));
            return { unnamedButtons, unlabeledInputs, hasMain, hasNav, buttonCount: buttons.length };
          })()`);
          ctx.assert.assertEqual(audit.hasMain, true, 'Chrome DOM must contain <main> landmark');
          ctx.assert.assertEqual(audit.hasNav, true, 'Chrome DOM must contain <nav> landmark');
          ctx.assert.assert(audit.buttonCount >= 1, 'Chrome DOM must expose at least one interactive button');
          ctx.assert.assertEqual(audit.unnamedButtons, 0, 'Every interactive button must have an accessible name');
          ctx.assert.assertEqual(audit.unlabeledInputs, 0, 'Every input control must have an associated label');
          ctx.assert.assertEqual(page.getPageErrors().length, 0, 'Native semantic page must have zero JS exceptions');
        } finally {
          await browser.close();
        }
      },
    },

    {
      id: 'platforms.plaza.abi_v1_and_rust_zig_sdk_parity',
      tier: 1,
      suite: 'platforms',
      features: [57, 58],
      edgeCases: ['#2'],
      title: 'Plaza ABI v1 achieves import-free export and lifecycle parity across Roc, Rust, and Zig WASM guests',
      tags: ['plaza-abi', 'rust-world', 'zig-sdk', 'wasm'],
      async run(ctx) {
        const appId = resolveDemoAppId(ctx);
        const appTomlPath = path.join(ctx.repoRoot, 'pkgs', 'id', 'apps', appId, 'app.toml');
        ctx.assert.assertFileExists(appTomlPath, `${appId} app.toml`);
        const parsedToml = ctx.probes.rust.parseAppToml(fs.readFileSync(appTomlPath, 'utf8'));
        ctx.assert.assertEqual(parsedToml.app?.id, appId, 'app.toml id must match');
        if (parsedToml.app?.abi !== undefined) {
          ctx.assert.assertEqual(parsedToml.app.abi, 1, 'app.toml abi must be 1');
        }

        const rocPlazaWasm = requireWasmTarget(ctx, appId, 'plaza');
        const rustGuestCandidates = [
          path.join(ctx.repoRoot, 'pkgs', 'id', 'examples', 'rust-counter', 'counter.wasm'),
          path.join(ctx.repoRoot, 'pkgs', 'id', 'examples', 'rust-sketch', 'sketch.wasm'),
          path.join(ctx.repoRoot, 'pkgs', 'id', 'examples', 'roc-world', 'core-rust-guest.wasm'),
        ];
        const zigGuestCandidates = [
          path.join(ctx.repoRoot, 'pkgs', 'id', 'examples', 'zig-counter', 'counter.wasm'),
          path.join(ctx.repoRoot, 'pkgs', 'id', 'examples', 'roc-world', 'core-zig-guest.wasm'),
        ];
        const rustGuestWasm = rustGuestCandidates.find((p) => fs.existsSync(p)) ?? rustGuestCandidates[0];
        const zigGuestWasm = zigGuestCandidates.find((p) => fs.existsSync(p)) ?? zigGuestCandidates[0];

        for (const [label, wasmPath] of [
          ['roc-world', rocPlazaWasm],
          ['rust-world', rustGuestWasm],
          ['zig-sdk', zigGuestWasm],
        ]) {
          ctx.assert.assertFileExists(wasmPath, `${label} Plaza WASM guest`);
          const z = await ctx.probes.wasm.checkZeroImports(wasmPath, { runWasmTools: true });
          ctx.assert.assertEqual(z.ok, true, `${label} guest must have zero imports: ${z.error}`);
          const exp = await ctx.probes.wasm.inspectExports(wasmPath, { prefix: 'plaza' });
          ctx.assert.assertEqual(exp.ok, true, `${label} guest missing Plaza exports: ${exp.missing.join(', ')}`);
          const life = await ctx.probes.wasm.runWebWasmLifecycle(
            wasmPath,
            [{ participant: 1, input: 'move' }],
            {
              prefix: 'plaza',
              layoutWidth: 80,
              layoutHeight: 24,
              runWasmTools: true,
              verifyRestore: true,
              verifyMalformedRestore: true,
            },
          );
          ctx.assert.assertEqual(life.ok, true, `${label} Plaza lifecycle failed: ${(life.errors ?? []).join('; ')}`);
          ctx.assert.assertEqual(life.abiVersion, 1, `${label} plaza_abi_version() must equal 1`);
          ctx.assert.assertEqual(life.snapshotRoundTrip?.ok, true, `${label} snapshot/restore round-trip must match`);
        }
      },
    },

    {
      id: 'platforms.profiles.pure_platform_and_shared_packages',
      tier: 1,
      suite: 'platforms',
      features: [55, 64],
      edgeCases: [],
      title: 'roc-world shared packages (Ui, Line, id-layout) and platform-pure omit RocCap and plaza_wants by construction',
      tags: ['roc-world', 'platform-pure', 'capability-omission'],
      async run(ctx) {
        const rocWorldDir = path.join(ctx.repoRoot, 'pkgs', 'id', 'examples', 'roc-world');
        const pkgRocPath = path.join(rocWorldDir, 'package.roc');
        const purePlatPath = path.join(rocWorldDir, 'platform-pure.roc');
        const uiRocPath = path.join(rocWorldDir, 'Ui.roc');
        const lineRocPath = path.join(rocWorldDir, 'Line.roc');
        const idLayoutPkgPath = path.join(ctx.repoRoot, 'pkgs', 'id', 'packages', 'id-layout', 'package.roc');

        for (const p of [pkgRocPath, purePlatPath, uiRocPath, lineRocPath, idLayoutPkgPath]) {
          ctx.assert.assertFileExists(p, path.basename(p));
        }

        const pkgText = fs.readFileSync(pkgRocPath, 'utf8');
        for (const modName of ['Screen', 'Key', 'RocJson', 'RocGrid', 'RocCap', 'RocText', 'Term', 'Ui', 'Line']) {
          ctx.assert.assertIncludes(pkgText, modName, `roc-world package.roc must expose ${modName}`);
        }

        const uiText = fs.readFileSync(uiRocPath, 'utf8');
        ctx.assert.assertIncludes(uiText, 'render_json', 'Ui.roc must define render_json');
        ctx.assert.assertIncludes(uiText, 'text_projection', 'Ui.roc must define text_projection');
        ctx.assert.assertIncludes(uiText, 'embed-slot', 'Ui.roc must support embed-slot');

        const lineText = fs.readFileSync(lineRocPath, 'utf8');
        ctx.assert.assertIncludes(lineText, 'sanitize', 'Line.roc must define sanitize');
        ctx.assert.assertIncludes(lineText, 'default_width', 'Line.roc must define default_width');

        // platform-pure.roc code (comments stripped) MUST strictly omit RocCap and plaza_wants
        const pureCode = stripRocComments(fs.readFileSync(purePlatPath, 'utf8'));
        ctx.assert.assertNotIncludes(pureCode, 'RocCap', 'platform-pure.roc code must strictly omit RocCap');
        ctx.assert.assertNotIncludes(pureCode, 'plaza_wants', 'platform-pure.roc code must strictly omit plaza_wants');
        ctx.assert.assertIncludes(pureCode, 'Ui', 'platform-pure.roc must expose pure Ui module');
        ctx.assert.assertIncludes(pureCode, 'Line', 'platform-pure.roc must expose pure Line module');

        // Compiled pure guest WASM must also omit plaza_wants export while passing Plaza validation
        const pureGuestCandidates = [
          path.join(ctx.repoRoot, 'pkgs', 'id', 'apps', 'default-view', 'program', 'default-view.wasm'),
          path.join(ctx.repoRoot, 'pkgs', 'id', 'apps', 'layout', 'program', 'layout.wasm'),
          path.join(rocWorldDir, 'core-pure-guest.wasm'),
        ];
        const pureGuestPath = pureGuestCandidates.find((p) => fs.existsSync(p)) ?? pureGuestCandidates[0];
        ctx.assert.assertFileExists(
          pureGuestPath,
          'pure Plaza WASM guest (default-view.wasm / layout.wasm / core-pure-guest.wasm)',
        );
        const z = await ctx.probes.wasm.checkZeroImports(pureGuestPath, { runWasmTools: true });
        ctx.assert.assertEqual(z.ok, true, 'Pure guest WASM must have zero imports');
        const exp = await ctx.probes.wasm.inspectExports(pureGuestPath, { prefix: 'plaza' });
        ctx.assert.assertEqual(exp.ok, true, 'Pure guest WASM must pass Plaza required exports');
        const exportNames = exp.exports.map((e) => e.name);
        ctx.assert.assertNotIncludes(exportNames, 'plaza_wants', 'Pure guest WASM must NOT export plaza_wants');
      },
    },

    // =========================================================================
    // TIER 2 (6 tests)
    // =========================================================================
    {
      id: 'platforms.html.semantic_markup_safety_and_nothing_silent',
      tier: 2,
      suite: 'platforms',
      features: [62],
      edgeCases: ['#13'],
      title: 'Semantic markup compiler (id-render) rejects forbidden presentation attrs/unnamed controls/raw assert values/ties, never drops overrides silently, and embed.mjs rejects unsafe URLs',
      tags: ['id-render', 'semantic-safety', 'rust-probe', 'edge-case-13'],
      async run(ctx) {
        // 1. Real id-render 5-stage compiler Rust probe (#5849/#5850/#5854/#5855)
        const probe = await ctx.probes.rust.runRustContractProbe({
          id: 'platforms-id-render-safety-ec13',
          repoRoot: ctx.repoRoot,
          deps: ['id-render'],
          timeoutMs: Math.min(ctx.timeoutMs, 180000),
          mainRs: `
use std::collections::BTreeSet;
use id_render::compose::{AssertionInput, ComposeData, Specificity, TargetSpec, WinningLayer};
use id_render::tooling::{RULE_RAW_CSS_OVERRIDE, Severity, TargetPlan, lint};
use id_render::{compose_document, lower_document, parse_and_validate};

fn main() {
    // 1. Reject unknown raw HTML elements (never silently passed through)
    assert!(parse_and_validate(r#"<document version="1"><page title="Home"><div>bad</div></page></document>"#).is_err());

    // 2. Reject forbidden presentation attributes (#5849 §2.1: style/class/color/width/align)
    for attr in [r#"style="color:red""#, r#"class="btn""#, r#"color="red""#, r#"width="100""#, r#"align="left""#] {
        let bad = format!(r#"<document version="1"><page title="Home"><text {attr}>Hi</text></page></document>"#);
        assert!(parse_and_validate(&bad).is_err(), "presentation attr {attr} must fail validation");
    }

    // 3. Reject raw values in assert slot (#5850 invariant 1)
    assert!(
        parse_and_validate(r#"<document version="1"><page title="Home"><text assert="tone #ff0000">Hi</text></page></document>"#).is_err(),
        "raw hex colour in assert slot must fail validation"
    );

    // 4. Reject unnamed/incomplete interactive controls & expression bindings (#5849 §4/§8)
    assert!(
        parse_and_validate(r#"<document version="1"><page title="Home"><button>NoAction</button></page></document>"#).is_err(),
        "button without action must fail validation"
    );
    assert!(
        parse_and_validate(r#"<document version="1"><page title="Home"><form action="save"><field kind="text"/></form></page></document>"#).is_err(),
        "field without label must fail validation"
    );
    assert!(
        parse_and_validate(r#"<document version="1"><page title="Home"><text bind="len(name) > 3">Expr</text></page></document>"#).is_err(),
        "expression in bind slot must fail validation"
    );
    assert!(
        parse_and_validate(r#"<document version="2"><page title="Home"><text>v2</text></page></document>"#).is_err(),
        "unsupported document version must fail validation"
    );

    // 5. Valid semantic document with raw CSS override + conditional block: nothing is silent (#5854/#5855)
    let src = r#"<document version="1"><page title="Demo"><section title="Main" assert="tone accent"><text>Hello</text><raw kind="css">.t { tone: #112233; }</raw><button action="save">Save</button><conditional target="native"><text>Native note</text></conditional></section></page></document>"#;
    let doc = parse_and_validate(src).expect("valid semantic doc");

    let web_target = TargetSpec { name: "web".into(), form_factor: "desktop".into(), capabilities: BTreeSet::new() };
    let composed_web = compose_document(&doc, &web_target, &ComposeData::default()).expect("compose web");
    assert_eq!(composed_web.report.reported_overrides.len(), 1, "raw CSS override on web must be reported, never silent");
    assert_eq!(composed_web.report.conditional_exclusions.len(), 1, "excluded conditional block must be recorded, never silent");

    let (artefact, lower_report) = lower_document(&doc, &composed_web).expect("lower web");
    assert_eq!(artefact.target, "web");
    assert_eq!(lower_report.reported_overrides.len(), 1, "lower report must carry reported overrides");
    assert_eq!(artefact.root.role, "document");

    // Off-web raw CSS is ignored with explicit warning (never silently translated or dropped)
    let native_target = TargetSpec { name: "mac".into(), form_factor: "desktop".into(), capabilities: BTreeSet::new() };
    let composed_mac = compose_document(&doc, &native_target, &ComposeData::default()).expect("compose mac");
    assert!(!composed_mac.report.warnings.is_empty(), "off-web raw CSS must emit warning");
    assert!(composed_mac.report.reported_overrides.is_empty());

    // Same-specificity tie is a build error (never resolved by declaration order)
    let mut tie_data = ComposeData::default();
    tie_data.assertions.push(AssertionInput {
        element_path: "document/page[0]/section[0]/button[0]".into(),
        property: "emphasis".into(),
        token: "primary".into(),
        specificity: Specificity::KindDefault,
    });
    tie_data.assertions.push(AssertionInput {
        element_path: "document/page[0]/section[0]/button[0]".into(),
        property: "emphasis".into(),
        token: "destructive".into(),
        specificity: Specificity::KindDefault,
    });
    assert!(compose_document(&doc, &web_target, &tie_data).is_err(), "same-specificity tie must fail build");

    // Author tooling linter surfaces raw-css-override warning cleanly
    let lint_report = lint(src, &[TargetPlan::new("web"), TargetPlan::new("native")]);
    assert!(
        lint_report.diagnostics.iter().any(|d| d.rule == RULE_RAW_CSS_OVERRIDE && d.severity == Severity::Warning),
        "linter must flag raw-css-override warning"
    );
    let _ = WinningLayer::RawCss;

    println!(
        "__PROBE_RESULT__:{{\\"reported_overrides\\":{},\\"conditional_exclusions\\":{}}}",
        lower_report.reported_overrides.len(),
        composed_web.report.conditional_exclusions.len()
    );
}
`,
        });
        ctx.assert.assertEqual(probe.ok, true, `id-render #13 safety probe failed: ${probe.error ?? probe.stderr}`);
        ctx.assert.assertEqual(probe.result?.reported_overrides, 1, 'Raw CSS override must be explicitly reported');
        ctx.assert.assertEqual(probe.result?.conditional_exclusions, 1, 'Conditional exclusion must be explicitly reported');

        // 2. Unsafe URL scheme rejection on real roc-web-wasm embed.mjs WasmSessionPool (and renderer.mjs when exported)
        const embedPath = path.join(ctx.repoRoot, 'pkgs', 'id', 'examples', 'roc-web-wasm', 'web', 'embed.mjs');
        ctx.assert.assertFileExists(embedPath, 'roc-web-wasm embed.mjs');
        const { WasmSessionPool } = await importFreshEsm(embedPath);
        const pool = new WasmSessionPool();
        for (const badUrl of [
          'javascript:alert(1)',
          '  JaVaScRiPt:alert(1)',
          'vbscript:msgbox(1)',
          'data:text/html,<script>alert(1)</script>',
          '//evil.invalid/payload.wasm',
          '/bad\x1burl.wasm',
        ]) {
          let rejected = false;
          try {
            await pool.mount({ sessionId: 'url-check', src: badUrl });
          } catch (err) {
            rejected = /unsafe WASM module URL rejected/i.test(String(err?.message || ''));
          }
          ctx.assert.assertEqual(rejected, true, `Unsafe URL ${JSON.stringify(badUrl)} must be rejected by WasmSessionPool.mount`);
        }

        const rendererPath = ctx.targets?.rendererPath
          ?? path.join(ctx.repoRoot, 'pkgs', 'id', 'examples', 'roc-web-wasm', 'web', 'renderer.mjs');
        if (fs.existsSync(rendererPath)) {
          const rendererMod = await importFreshEsm(rendererPath);
          if (typeof rendererMod.isSafeUrl === 'function') {
            ctx.assert.assertEqual(rendererMod.isSafeUrl('javascript:alert(1)'), false);
            ctx.assert.assertEqual(rendererMod.isSafeUrl('vbscript:msgbox(1)'), false);
            ctx.assert.assertEqual(rendererMod.isSafeUrl('data:text/html,x'), false);
            ctx.assert.assertEqual(rendererMod.isSafeUrl('https://example.invalid/ok'), true);
            ctx.assert.assertEqual(rendererMod.isSafeUrl('/native/demo'), true);
          }
        }
      },
    },

    {
      id: 'platforms.gopher.rfc1436_menu_search_and_dot_unstuffing',
      tier: 2,
      suite: 'platforms',
      features: [60],
      edgeCases: [],
      title: 'Gopher platform conforms to RFC 1436 CRLF menus, item types, search queries, and dot-unstuffing',
      tags: ['gopher', 'rfc1436'],
      async run(ctx) {
        ctx.assert.assertFileExists(
          path.join(ctx.repoRoot, 'pkgs', 'id', 'crates', 'id-platform-gopher', 'Cargo.toml'),
          'id-platform-gopher Cargo.toml',
        );
        ctx.assert.assertFileExists(
          path.join(ctx.repoRoot, 'pkgs', 'id', 'examples', 'roc-gopher', 'README.md'),
          'roc-gopher README.md',
        );

        const ep = requireCoreEndpoint(ctx, 'coreGopher', 'gopher');
        const rootRes = await ctx.probes.gopher.fetchGopher({
          host: ep.host,
          port: ep.port,
          selector: '',
          timeoutMs: Math.min(ctx.timeoutMs, 5000),
        });
        ctx.assert.assertEqual(rootRes.ok, true, `Gopher root fetch failed: ${rootRes.error}`);
        ctx.assert.assertEqual(rootRes.hasAnsiEscape, false, 'Gopher menu must contain zero ANSI ESC bytes');
        ctx.assert.assertEqual(rootRes.menu.ok, true, `RFC 1436 menu invalid: ${JSON.stringify(rootRes.menu)}`);
        ctx.assert.assertEqual(rootRes.menu.terminatedByDotCrlf, true, 'Gopher menu must terminate with .\\r\\n');
        ctx.assert.assertEqual(rootRes.menu.crlfViolations, 0, 'Gopher menu must have zero bare LF/CR violations');
        ctx.assert.assertEqual(rootRes.menu.trailingAfterTerminator, '', 'No trailing bytes allowed after .\\r\\n');
        for (const itemType of ['i', '0', '1', '7', 'h']) {
          ctx.assert.assertIncludes(rootRes.menu.typesPresent, itemType, `Gopher menu must include item type '${itemType}'`);
        }

        const searchRes = await ctx.probes.gopher.fetchGopher({
          host: ep.host,
          port: ep.port,
          selector: '/search',
          query: 'chess',
          timeoutMs: Math.min(ctx.timeoutMs, 5000),
        });
        ctx.assert.assertEqual(searchRes.ok, true, 'Gopher search must succeed');
        ctx.assert.assertEqual(searchRes.menu.ok, true, 'Gopher search menu must be RFC 1436 valid');
        ctx.assert.assertIncludes(searchRes.rawText, 'chess', 'Gopher search response must include query term');

        const docRes = await ctx.probes.gopher.fetchGopher({
          host: ep.host,
          port: ep.port,
          selector: '/doc/1',
          timeoutMs: Math.min(ctx.timeoutMs, 5000),
        });
        ctx.assert.assertEqual(docRes.ok, true, 'Gopher text doc fetch must succeed');
        const unstuffed = ctx.probes.gopher.unstuffGopherText(docRes.rawText);
        ctx.assert.assertIncludes(unstuffed, '\n.leading-dot', 'RFC 1436 §3.6 dot-unstuffing must turn .. into .');
      },
    },

    {
      id: 'platforms.gemini.tls_tofu_status_codes_and_gemtext',
      tier: 2,
      suite: 'platforms',
      features: [60],
      edgeCases: [],
      title: 'Gemini platform serves TLSv1.2+ with SHA-256 TOFU pinning, status families 1x-6x, redirect cap, and escape-free Gemtext',
      tags: ['gemini', 'tls', 'tofu', 'gemtext'],
      async run(ctx) {
        ctx.assert.assertFileExists(
          path.join(ctx.repoRoot, 'pkgs', 'id', 'crates', 'id-platform-gemini', 'Cargo.toml'),
          'id-platform-gemini Cargo.toml',
        );
        ctx.assert.assertFileExists(
          path.join(ctx.repoRoot, 'pkgs', 'id', 'examples', 'roc-gemini', 'README.md'),
          'roc-gemini README.md',
        );

        const ep = requireCoreEndpoint(ctx, 'coreGemini', 'gemini');
        const base = `gemini://${ep.host}:${ep.port}`;
        const tofuStore = new Map();

        // First use -> pins cert fingerprint
        const first = await ctx.probes.gemini.fetchGemini({
          host: ep.host,
          port: ep.port,
          url: `${base}/`,
          tofuStore,
          timeoutMs: Math.min(ctx.timeoutMs, 5000),
        });
        ctx.assert.assertEqual(first.ok, true, `Gemini root fetch failed: ${first.error}`);
        ctx.assert.assertEqual(first.status, 20, 'Gemini root must return status 20');
        ctx.assert.assertEqual(first.tofuStatus, 'first_use', 'First Gemini connection must record first_use TOFU status');
        ctx.assert.assertEqual(first.hasAnsiEscape, false, 'Gemini body must contain zero ANSI ESC bytes');
        ctx.assert.assert(first.gemtext && first.gemtext.headings.length >= 1, 'Gemtext must parse headings');
        ctx.assert.assert(first.gemtext.links.length >= 1, 'Gemtext must parse => links');
        ctx.assert.assert(first.gemtext.listItems.length >= 1, 'Gemtext must parse * list items');
        ctx.assert.assert(first.gemtext.quotes.length >= 1, 'Gemtext must parse > quotes');
        ctx.assert.assert(first.gemtext.preformattedBlocks.length >= 1, 'Gemtext must parse ``` preformatted blocks');

        // Second use -> matches TOFU store
        const second = await ctx.probes.gemini.fetchGemini({
          host: ep.host,
          port: ep.port,
          url: `${base}/`,
          tofuStore,
          timeoutMs: Math.min(ctx.timeoutMs, 5000),
        });
        ctx.assert.assertEqual(second.ok, true, 'Second Gemini fetch must succeed');
        ctx.assert.assertEqual(second.tofuStatus, 'matched', 'Second Gemini connection must match pinned TOFU fingerprint');

        // Mismatched fingerprint -> fails closed
        const badPin = await ctx.probes.gemini.fetchGemini({
          host: ep.host,
          port: ep.port,
          url: `${base}/`,
          expectedSha256: '0'.repeat(64),
          timeoutMs: Math.min(ctx.timeoutMs, 5000),
        });
        ctx.assert.assertEqual(badPin.ok, false, 'Mismatched TOFU SHA-256 must fail closed');
        ctx.assert.assertEqual(badPin.error, 'tofu_mismatch', 'Expected tofu_mismatch error code');

        // Status families 10, 11, 30 (follow), 30 loop cap, 40, 51, 60
        for (const [route, expectedStatus] of [
          ['/input', 10],
          ['/secret', 11],
          ['/temp-fail', 40],
          ['/missing', 51],
          ['/cert-required', 60],
        ]) {
          const r = await ctx.probes.gemini.fetchGemini({
            host: ep.host,
            port: ep.port,
            url: `${base}${route}`,
            tofuStore,
            timeoutMs: Math.min(ctx.timeoutMs, 5000),
          });
          ctx.assert.assertEqual(r.ok, true, `Gemini ${route} fetch failed: ${r.error}`);
          ctx.assert.assertEqual(r.status, expectedStatus, `Gemini ${route} must return status ${expectedStatus}`);
        }

        const redir = await ctx.probes.gemini.fetchGemini({
          host: ep.host,
          port: ep.port,
          url: `${base}/redirect`,
          tofuStore,
          followRedirects: true,
          timeoutMs: Math.min(ctx.timeoutMs, 5000),
        });
        ctx.assert.assertEqual(redir.ok, true, 'Redirect follow must succeed');
        ctx.assert.assertEqual(redir.status, 20, 'Followed redirect must resolve to status 20');

        const loop = await ctx.probes.gemini.fetchGemini({
          host: ep.host,
          port: ep.port,
          url: `${base}/loop`,
          tofuStore,
          followRedirects: true,
          maxRedirects: 3,
          timeoutMs: Math.min(ctx.timeoutMs, 5000),
        });
        ctx.assert.assertEqual(loop.ok, false, 'Redirect loop must fail closed');
        ctx.assert.assertEqual(loop.error, 'too_many_redirects', 'Redirect loop must enforce maxRedirects');
      },
    },

    {
      id: 'platforms.telnet_ssh.iac_plaintext_gate_and_banner_kexinit',
      tier: 2,
      suite: 'platforms',
      features: [60],
      edgeCases: ['#1'],
      title: 'Telnet enforces #13929 plaintext gate & IAC NAWS/TTYPE live resize; SSH validates RFC 4253 banner & KEXINIT',
      tags: ['telnet', 'ssh', 'iac', 'naws', 'plaintext-gate'],
      async run(ctx) {
        ctx.assert.assertFileExists(
          path.join(ctx.repoRoot, 'pkgs', 'id', 'examples', 'roc-telnet', 'README.md'),
          'roc-telnet README.md',
        );
        ctx.assert.assertFileExists(
          path.join(ctx.repoRoot, 'pkgs', 'id', 'examples', 'roc-ssh', 'README.md'),
          'roc-ssh README.md',
        );

        // 1. #13929 Q4 plaintext gate
        const loopbackGate = ctx.probes.telnet.checkPlaintextGate('127.0.0.1');
        ctx.assert.assertEqual(loopbackGate.allowed, true, 'Loopback telnet must be allowed');
        const remoteGate = ctx.probes.telnet.checkPlaintextGate('198.51.100.10');
        ctx.assert.assertEqual(remoteGate.allowed, false, 'Non-loopback plaintext telnet must be refused by default');
        ctx.assert.assertEqual(remoteGate.reason, 'plaintext_non_loopback_refused', 'Expected plaintext_non_loopback_refused');
        const refusedConn = await ctx.probes.telnet.connectTelnet({
          host: '198.51.100.10',
          port: 2323,
          inputs: [],
        });
        ctx.assert.assertEqual(refusedConn.ok, false, 'connectTelnet must refuse remote plaintext host before opening socket');
        ctx.assert.assertEqual(refusedConn.error, 'plaintext_gate_refused', 'Expected plaintext_gate_refused error');
        ctx.assert.assertEqual(ctx.probes.telnet.checkPlaintextGate('198.51.100.10', { overlayTunnel: true }).allowed, true);

        // 2. Live Telnet IAC NAWS/TTYPE negotiation + resize
        const telnetEp = requireCoreEndpoint(ctx, 'coreTelnet', 'telnet');
        const session = await ctx.probes.telnet.connectTelnet({
          host: telnetEp.host,
          port: telnetEp.port,
          cols: 100,
          rows: 32,
          termType: 'xterm-256color',
          inputs: null,
          timeoutMs: Math.min(ctx.timeoutMs, 5000),
        });
        try {
          ctx.assert.assertEqual(session.ok, true, `Telnet live connect failed: ${session.error}`);
          await session.waitFor(/NAWS=100x32/, 3000);
          await session.waitFor(/TTYPE=xterm-256color/, 3000);
          session.sendResize(120, 40);
          await session.waitFor(/NAWS=120x40/, 3000);
          session.sendLine('status');
          await session.waitFor(/ECHO:status/, 3000);
          ctx.assert.assertEqual(session.getMalformed().length, 0, 'Telnet stream must have zero malformed IAC frames');
        } finally {
          await session.close();
        }

        // 3. SSH RFC 4253 banner + KEXINIT
        const sshEp = requireCoreEndpoint(ctx, 'coreSsh', 'ssh');
        const sshRes = await ctx.probes.ssh.probeSshBanner({
          host: sshEp.host,
          port: sshEp.port,
          sendClientBanner: true,
          timeoutMs: Math.min(ctx.timeoutMs, 4000),
        });
        ctx.assert.assertEqual(sshRes.ok, true, `SSH banner probe failed: ${sshRes.error}`);
        ctx.assert.assertEqual(sshRes.protocolVersion, '2.0', 'SSH protocol version must be 2.0');
        ctx.assert.assertEqual(sshRes.kexInitSeen, true, 'SSH server must send valid SSH_MSG_KEXINIT');
      },
    },

    {
      id: 'platforms.compat.bidirectional_web_terminal_and_shell_contract',
      tier: 2,
      suite: 'platforms',
      features: [61, 65],
      edgeCases: [],
      title: 'Shell contract v1, real id-core WorldSurface text_projection, and /compat/{gopher,gemini} gateways maintain full parity',
      tags: ['compat', 'shell-contract', 'world-surface', 'rust-probe'],
      async run(ctx) {
        const contractPath = path.join(ctx.repoRoot, 'pkgs', 'id', 'contract', 'shell-contract.v1.json');
        ctx.assert.assertFileExists(contractPath, 'shell-contract.v1.json');
        const contract = JSON.parse(fs.readFileSync(contractPath, 'utf8'));
        ctx.assert.assertEqual(contract.contract, 'id-shell', 'Shell contract identifier must be id-shell');
        ctx.assert.assertEqual(contract.version, 1, 'Shell contract version must be 1');
        ctx.assert.assertEqual(contract.max_frame_bytes, 1048576, 'Shell contract max_frame_bytes must be 1 MiB');
        ctx.assert.assertEqual(contract.transports?.iroh?.alpn, '/id-world/1', 'Shell contract iroh ALPN must be /id-world/1');
        ctx.assert.assert(contract.phases && typeof contract.phases === 'object', 'Shell contract phases must be an object');
        for (const phase of ['opening', 'query', 'install', 'joined']) {
          ctx.assert.assert(Object.hasOwn(contract.phases, phase), `Shell contract phases must define '${phase}'`);
        }
        ctx.assert.assert(contract.classes && typeof contract.classes === 'object', 'Shell contract classes must be an object');
        for (const fc of ['event', 'ephemeral', 'query', 'control', 'admin', 'delegation']) {
          ctx.assert.assert(Object.hasOwn(contract.classes, fc), `Shell contract classes must define '${fc}'`);
        }
        const serverClasses = new Set(Object.values(contract.server_frames ?? {}).map((f) => f?.class).filter(Boolean));
        ctx.assert.assert(serverClasses.has('durable'), 'server_frames must include durable class');
        ctx.assert.assert(serverClasses.has('reply'), 'server_frames must include reply class');
        ctx.assert.assertIncludes(contract.projection?.redacted_keys ?? [], 'seed', 'Shell contract must redact seed');

        // Real Rust id_core::world_presentation probe (TextSurface, ScreenSurface, parse_surface, escape-free text_projection)
        const rustProbe = await ctx.probes.rust.runRustContractProbe({
          id: 'platforms-id-core-world-surface',
          repoRoot: ctx.repoRoot,
          deps: ['id-core'],
          timeoutMs: Math.min(ctx.timeoutMs, 180000),
          mainRs: `
use id_core::world_presentation::{ScreenCell, ScreenSurface, TextSurface, WorldSurface, parse_surface};

fn main() {
    // 1. TextSurface rejects control/ESC characters and projects cleanly
    assert!(TextSurface::new(vec!["Bad\\x1b[31m".into()]).is_err(), "TextSurface must reject ESC");
    let txt = TextSurface::new(vec!["Turn 1".into(), "[1] Move".into()]).expect("valid TextSurface");
    let txt_proj = WorldSurface::Text(txt).text_projection();
    assert!(!txt_proj.contains('\\x1b'));
    assert!(txt_proj.contains("[1] Move"));

    // 2. ScreenSurface validates cells and emits escape-free text_projection
    let cells: Vec<ScreenCell> = "Row1"
        .chars()
        .map(|c| ScreenCell { symbol: c.to_string(), fg: 196, bg: 0, bold: true, italic: false, strike: false, dim: false, opacity: None, columns: 1, token: None })
        .collect();
    let scr = ScreenSurface::from_cells(4, 1, cells).expect("valid ScreenSurface");
    let scr_proj = WorldSurface::Screen(scr).text_projection();
    assert!(!scr_proj.contains('\\x1b'));
    assert_eq!(scr_proj.trim(), "Row1");

    // 3. parse_surface validates text/1 JSON and rejects duplicate object keys (#6520)
    let parsed = parse_surface(r#"{"kind":"text","version":1,"lines":["Board","[1] Move","[2] Pass"]}"#)
        .expect("parse text/1")
        .expect("Some(WorldSurface)");
    let proj = parsed.text_projection();
    assert!(!proj.contains('\\x1b'));
    assert!(proj.contains("[1] Move") && proj.contains("[2] Pass"));

    assert!(
        parse_surface(r#"{"kind":"text","version":1,"version":2,"lines":["dup"]}"#).is_err(),
        "duplicate JSON key in surface document must fail closed (#6520)"
    );
    assert!(
        parse_surface(r#"{"kind":"text","version":1,"lines":["\\u001b[31mred"]}"#).is_err(),
        "ESC inside text/1 line must fail closed"
    );

    println!("__PROBE_RESULT__:{{\\"ok\\":true,\\"lines\\":{}}}", proj.lines().count());
}
`,
        });
        ctx.assert.assertEqual(rustProbe.ok, true, `id-core WorldSurface probe failed: ${rustProbe.error ?? rustProbe.stderr}`);

        // Bidirectional web compat gateways for Gopher & Gemini
        const httpBase = requireCoreEndpoint(ctx, 'coreHttp', 'http');
        const compatAppId = resolveNativeSemanticAppId(ctx);
        for (const route of [`/compat/gopher/${compatAppId}/`, `/compat/gemini/${compatAppId}/`]) {
          const res = await ctx.probes.http.httpRequest(`${httpBase}${route}`, {
            timeoutMs: Math.min(ctx.timeoutMs, 10000),
          });
          ctx.assert.assertEqual(res.status, 200, `Compat gateway ${route} must return 200`);
          const sem = ctx.probes.http.assertNativeSemanticHtmlNoWasm(res.bytes, {
            allowEmbedSlot: false,
            requireLandmarks: true,
          });
          ctx.assert.assertEqual(sem.ok, true, `Compat gateway ${route} must serve clean zero-WASM semantic HTML`);
          ctx.assert.assertIncludes(res.text, '[1]', `Compat gateway ${route} must provide numbered links`);
        }
        for (const missing of ['/compat/gopher/nonexistent-app-v36/', '/compat/gemini/nonexistent-app-v36/']) {
          const res = await ctx.probes.http.httpRequest(`${httpBase}${missing}`, {
            timeoutMs: Math.min(ctx.timeoutMs, 10000),
          });
          ctx.assert.assertEqual(res.status, 404, `Unknown app compat gateway ${missing} must fail closed with 404`);
        }
      },
    },

    {
      id: 'platforms.transport.asymmetric_routing_downgrade_and_revocation',
      tier: 2,
      suite: 'platforms',
      features: [47],
      edgeCases: ['#14'],
      title: 'Multi-transport S1/S2 (config/transport-adapters + fleet-transport) enforces custody, asymmetric routing, downgrade rejection, and receipt revocation',
      tags: ['transport', 'asymmetric-routing', 'fleet-transport', 'security', 'edge-case-14'],
      async run(ctx) {
        const schemaPath = path.join(ctx.repoRoot, 'config', 'transport-adapters', 'schema.json');
        const registryPath = path.join(ctx.repoRoot, 'config', 'transport-adapters', 'registry.json');
        ctx.assert.assertFileExists(schemaPath, 'config/transport-adapters/schema.json');
        ctx.assert.assertFileExists(registryPath, 'config/transport-adapters/registry.json');

        const schema = JSON.parse(fs.readFileSync(schemaPath, 'utf8'));
        ctx.assert.assertIncludes(String(schema.$id || ''), 'transport-adapters-v1', 'S1 schema $id must match v1');

        const registryRaw = fs.readFileSync(registryPath, 'utf8');
        const registryDoc = JSON.parse(registryRaw);
        const regCheck = validateS1TransportRegistry(registryDoc);
        ctx.assert.assertEqual(regCheck.ok, true, `S1 transport registry validation failed: ${regCheck.errors.join('; ')}`);

        const byName = new Map(registryDoc.adapters.map((a) => [a.name, a]));
        for (const expected of ['bridge-http', 'mcpx-door', 'email-bootstrap', 'sneakernet-bundle']) {
          ctx.assert.assert(byName.has(expected), `Registry must declare S1 adapter '${expected}'`);
        }

        // Verify #14 carrier anti-spoofing & receipt-time revocation contracts in S1 declarations
        const email = byName.get('email-bootstrap');
        ctx.assert.assertEqual(email.identity_binding, 'cryptographic', 'email-bootstrap must bind identity cryptographically');
        ctx.assert.assertMatch(email.capability_gating.receive, /signature|not trust sender/i);
        ctx.assert.assertMatch(email.capability_gating.revocation, /receipt/i);

        const sneaker = byName.get('sneakernet-bundle');
        ctx.assert.assertEqual(sneaker.identity_binding, 'cryptographic', 'sneakernet-bundle must bind identity cryptographically');
        ctx.assert.assertMatch(sneaker.capability_gating.revocation, /revocation|import/i);

        // Verify real Rust S2 multi-transport router in pkgs/fleet/crates/fleet-transport (#47/#14)
        const fleetTransportDir = path.join(ctx.repoRoot, 'pkgs', 'fleet', 'crates', 'fleet-transport');
        ctx.assert.assertFileExists(path.join(fleetTransportDir, 'Cargo.toml'), 'fleet-transport Cargo.toml');

        const rustProbe = await ctx.probes.rust.runRustContractProbe({
          id: 'platforms-fleet-transport-s2-ec14',
          repoRoot: ctx.repoRoot,
          deps: { 'fleet-transport': fleetTransportDir },
          timeoutMs: Math.min(ctx.timeoutMs, 180000),
          mainRs: `
use fleet_transport::{
    AdapterDeclaration, AdapterRef, CapabilityGating, Direction, Envelope, Level, Levels,
    Registry, ReplyRoute, RouteError, RouteTarget, supports,
};

fn target(name: &str, version: u32, address: &str) -> RouteTarget {
    RouteTarget {
        adapter: AdapterRef { name: name.to_owned(), version },
        address: address.to_owned(),
    }
}

fn main() {
    // 1. Load real language-neutral S1 registry JSON
    let json = include_str!(${JSON.stringify(registryPath)});
    let registry = Registry::from_json(json).expect("S1 registry.json must deserialize cleanly");
    assert_eq!(registry.adapters().count(), 4);

    // 2. Asymmetric routing succeeds: WriteCapable send on mcpx-door + Read reply on bridge-http
    let envelope = Envelope {
        payload: "mutation",
        reply_route: ReplyRoute {
            target: target("bridge-http", 1, "agent/reply-box"),
            required_level: Level::Read,
        },
    };
    let plan = registry
        .resolve(target("mcpx-door", 1, "server/tool"), Level::WriteCapable, &envelope)
        .expect("asymmetric route must resolve");
    assert_eq!(plan.send.adapter.name, "mcpx-door");
    assert_eq!(plan.receive.adapter.name, "bridge-http");

    // 3. Downgrade rejection (#14): requesting WriteCapable over Bidirectional email-bootstrap MUST fail closed
    assert!(!supports(Direction::Send, Level::Bidirectional, Level::WriteCapable));
    assert!(!supports(Direction::Send, Level::WriteCapable, Level::SyncEquivalent));
    assert!(!supports(Direction::Receive, Level::WriteCapable, Level::Read));
    assert!(supports(Direction::Send, Level::SyncEquivalent, Level::WriteCapable));
    assert!(supports(Direction::Receive, Level::Bidirectional, Level::Read));

    let downgrade = registry.resolve(
        target("email-bootstrap", 1, "peer@example.invalid"),
        Level::WriteCapable,
        &envelope,
    );
    assert!(
        matches!(downgrade, Err(RouteError::InsufficientLevel { direction: Direction::Send, .. })),
        "downgrade must fail closed with InsufficientLevel"
    );

    // 4. WriteCapable adapter without declared send gate fails closed at registry construction
    let missing_gate = Registry::new(vec![AdapterDeclaration {
        name: "ungated-write".into(),
        version: 1,
        levels: Levels { send: Level::WriteCapable, receive: Level::Read },
        capability_gating: CapabilityGating {
            send: "   ".into(),
            receive: "ok".into(),
            revocation: "ok".into(),
        },
    }]);
    assert!(matches!(missing_gate, Err(RouteError::MissingSendGate { .. })));

    // 5. Unknown adapter, version mismatch, and empty address fail closed
    assert!(matches!(
        registry.resolve(target("unknown-carrier", 1, "addr"), Level::Bidirectional, &envelope),
        Err(RouteError::UnknownAdapter { .. })
    ));
    assert!(matches!(
        registry.resolve(target("bridge-http", 99, "addr"), Level::Bidirectional, &envelope),
        Err(RouteError::VersionMismatch { .. })
    ));
    assert!(matches!(
        registry.resolve(target("bridge-http", 1, "  "), Level::Bidirectional, &envelope),
        Err(RouteError::EmptyAddress { direction: Direction::Send })
    ));

    println!("__PROBE_RESULT__:{{\\"asymmetric_ok\\":true,\\"downgrade_rejected\\":true}}");
}
`,
        });
        ctx.assert.assertEqual(rustProbe.ok, true, `Multi-transport fleet-transport Rust probe failed: ${rustProbe.error ?? rustProbe.stderr}`);
        ctx.assert.assertEqual(rustProbe.result?.asymmetric_ok, true);
        ctx.assert.assertEqual(rustProbe.result?.downgrade_rejected, true);
      },
    },
  ];
}
