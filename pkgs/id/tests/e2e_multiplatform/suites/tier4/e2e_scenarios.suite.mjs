import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { blake3Hex, buildValidPngBytes } from '../../lib/live_bootstrap.mjs';
import {
  DEFAULT_DRIVE_ROOT_ID,
  normalizeBranchCandidate,
  requireWasmTarget,
  resolveGitBranchName,
} from '../../lib/targets.mjs';

export const suiteMeta = {
  name: 'tier4-e2e-scenarios',
  description: 'Tier 4 real-world end-to-end user journeys spanning responsive Default View, multiplayer games, recursive layouts, social+knowledge collab, analytical publishing, media, sneakernet bundles, multi-protocol browsing, bidirectional compat, permissions lifecycle, and dual-repo release pipeline.',
};

// ---------------------------------------------------------------------------
// Uniform artifact/endpoint resolution helpers (zero environment shortcuts)
// ---------------------------------------------------------------------------
function resolveHttpBase(ctx) {
  const url = ctx.endpoints?.e2eHttp ?? ctx.endpoints?.http;
  if (!url || typeof url !== 'string') {
    ctx.assert.missingArtifact('HTTP service endpoint', 'ctx.endpoints.e2eHttp or ctx.endpoints.http');
  }
  return url.replace(/\/+$/, '');
}

function resolveProtocolEndpoint(ctx, preferredKey, fallbackKey, label) {
  const ep = ctx.endpoints?.[preferredKey] ?? ctx.endpoints?.[fallbackKey];
  if (!ep || typeof ep !== 'object' || !ep.port) {
    ctx.assert.missingArtifact(label, `ctx.endpoints.${preferredKey}`);
  }
  return ep;
}

function resolveStdioCommand(ctx, cmdKey, label) {
  const spec = ctx.targets?.stdioCommands?.[cmdKey];
  if (!spec || typeof spec.command !== 'string') {
    ctx.assert.missingArtifact(label, `ctx.targets.stdioCommands.${cmdKey}`);
  }
  return spec;
}

function resolveFirstWasm(ctx, candidates, kind = 'web') {
  for (const appId of candidates) {
    const key = `${appId}:${kind}`;
    const candidate = ctx.targets?.wasmModules?.[key]
      ?? (kind === 'web' ? ctx.targets?.apps?.[appId]?.webWasm : ctx.targets?.apps?.[appId]?.plazaWasm);
    if (candidate && fs.existsSync(candidate)) {
      return requireWasmTarget(ctx, appId, kind);
    }
  }
  ctx.assert.missingArtifact(`WASM module (${candidates.join(' | ')}:${kind})`, `pkgs/id/apps/${candidates[0]}`);
}

async function postJson(ctx, baseUrl, route, body) {
  const res = await ctx.probes.http.httpRequest(`${baseUrl}${route}`, {
    method: 'POST',
    body,
    timeoutMs: Math.min(10000, ctx.timeoutMs),
  });
  return { status: res.status, ok: res.ok, text: res.text, bytes: res.bytes, data: res.json() };
}

async function getJson(ctx, baseUrl, route) {
  const res = await ctx.probes.http.httpRequest(`${baseUrl}${route}`, {
    method: 'GET',
    timeoutMs: Math.min(10000, ctx.timeoutMs),
  });
  return { status: res.status, ok: res.ok, text: res.text, bytes: res.bytes, data: res.json() };
}

function assertValidPdf14Bytes(ctx, pdfBuf) {
  const text = pdfBuf.toString('ascii');
  ctx.assert.assert(text.startsWith('%PDF-1.4\n'), 'PDF must begin with %PDF-1.4\\n');
  ctx.assert.assertIncludes(text, '/Type /Catalog', 'PDF missing /Type /Catalog');
  ctx.assert.assertIncludes(text, '/Type /Pages', 'PDF missing /Type /Pages');
  ctx.assert.assertIncludes(text, '/MediaBox', 'PDF missing /MediaBox');
  const xrefOff = pdfBuf.indexOf(Buffer.from('xref\n', 'ascii'));
  ctx.assert.assert(xrefOff > 0, 'PDF missing xref table');
  const xrefSection = text.slice(xrefOff);
  const xrefHeader = /^xref\n0 (\d+)\n/.exec(xrefSection);
  ctx.assert.assert(Boolean(xrefHeader), 'PDF xref header malformed');
  const entryCount = Number(xrefHeader[1]);
  ctx.assert.assert(entryCount >= 2, 'PDF xref must have at least 2 entries');
  const entryLines = xrefSection.slice(xrefHeader[0].length).split('\n').slice(0, entryCount);
  ctx.assert.assertEqual(`${entryLines[0]}\n`, '0000000000 65535 f \n', 'PDF xref entry 0 must be exact 20-byte free entry');
  for (let i = 1; i < entryCount; i++) {
    const lineWithLf = `${entryLines[i]}\n`;
    ctx.assert.assertEqual(lineWithLf.length, 20, `PDF xref entry ${i} must be exact 20 bytes`);
    ctx.assert.assertMatch(lineWithLf, /^\d{10} 00000 n \n$/, `PDF xref entry ${i} malformed`);
    const objOffset = Number(entryLines[i].slice(0, 10));
    const expectedPrefix = `${i} 0 obj`;
    const actualPrefix = pdfBuf.subarray(objOffset, objOffset + expectedPrefix.length).toString('ascii');
    ctx.assert.assertEqual(actualPrefix, expectedPrefix, `PDF xref entry ${i} offset ${objOffset} must point to "${expectedPrefix}"`);
  }
  const m = /startxref\n(\d+)\n%%EOF\s*$/.exec(text);
  ctx.assert.assert(Boolean(m), 'PDF missing startxref / %%EOF');
  ctx.assert.assertEqual(Number(m[1]), xrefOff, 'PDF startxref offset must match actual xref byte offset');
}

function assertNonOverlappingIntegerRects(ctx, rects, viewport, label) {
  ctx.assert.assert(Array.isArray(rects) && rects.length >= 1, `${label}: expected rects`);
  for (const r of rects) {
    ctx.assert.assert(
      Number.isInteger(r.x) && Number.isInteger(r.y) && Number.isInteger(r.w) && Number.isInteger(r.h),
      `${label}: non-integer rect`,
    );
    ctx.assert.assert(r.x >= viewport.x && r.y >= viewport.y, `${label}: rect out of bounds`);
    ctx.assert.assert(r.x + r.w <= viewport.x + viewport.w && r.y + r.h <= viewport.y + viewport.h, `${label}: rect exceeds bounds`);
  }
  for (let i = 0; i < rects.length; i++) {
    for (let j = i + 1; j < rects.length; j++) {
      const a = rects[i];
      const b = rects[j];
      const ov = a.w > 0 && a.h > 0 && b.w > 0 && b.h > 0
        && a.x < b.x + b.w && a.x + a.w > b.x && a.y < b.y + b.h && a.y + a.h > b.y;
      ctx.assert.assert(!ov, `${label}: overlapping rects ${a.slot_id} & ${b.slot_id}`);
    }
  }
}

// ---------------------------------------------------------------------------
// 12 Tier 4 Real-World End-to-End User Journeys
// ---------------------------------------------------------------------------
export function getTests() {
  return [
    // J1
    {
      id: 't4.journey_01_default_view_responsive_5page_lifecycle',
      tier: 4,
      suite: 'default-view',
      features: [48, 49, 50, 52, 39, 18],
      edgeCases: ['EC-5', 'EC-12'],
      title: 'J1: Default id Layout View XL->LG->MD->SM 5-page mobile reflow, live stream post, zero overflow, zero-JS ?view routes & BG session preservation',
      tags: ['tier4', 'journey', 'default-view', 'cdp', 'responsive'],
      async run(ctx) {
        const baseUrl = resolveHttpBase(ctx);

        // 1. Verify API endpoints backing Default View regions
        const qotd = await getJson(ctx, baseUrl, '/api/qotd');
        ctx.assert.assertEqual(qotd.status, 200, '/api/qotd must return 200');
        ctx.assert.assert(typeof qotd.data.quote === 'string' && qotd.data.quote.length > 0, 'QOTD quote required');
        const sidebar = await getJson(ctx, baseUrl, '/api/home/sidebar');
        ctx.assert.assertEqual(sidebar.status, 200, '/api/home/sidebar must return 200');

        // 2. Real headless Chrome CDP lifecycle from XL (1440x900) down to SM (360x740)
        let browser = null;
        try {
          browser = await ctx.probes.dom.launchBrowser({ timeoutMs: 15000 });
          const page = await browser.openPage(`${baseUrl}/`, {
            width: 1440,
            height: 900,
            mobile: false,
            timeoutMs: 12000,
          });

          // Verify all 5 regions exist & center pane is strictly wider than left & right sidebars
          const regions = await page.evaluate(`(() => {
            const getW = (sel) => {
              const el = document.querySelector(sel);
              return el ? { exists: true, width: el.getBoundingClientRect().width } : { exists: false, width: 0 };
            };
            return {
              qotd: getW('[data-region="qotd"]'),
              stream: getW('[data-region="stream"]'),
              center: getW('[data-region="center-explorer-graph"]'),
              right: getW('[data-region="right-sidebar"]'),
              tabs: getW('[data-region="tabs-bar"]'),
            };
          })()`);
          for (const key of ['qotd', 'stream', 'center', 'right', 'tabs']) {
            ctx.assert.assert(regions[key]?.exists, `Default View missing region: ${key}`);
          }
          ctx.assert.assert(
            regions.center.width > regions.stream.width && regions.center.width > regions.right.width,
            `Center Explorer+Graph pane (${regions.center.width}px) must be wider than left (${regions.stream.width}px) and right (${regions.right.width}px) sidebars`,
          );

          // Interact: post live message to Global Stream & launch BG game session
          await page.waitForFunction('typeof window.__idWasmHost?.whenIdle === "function"', {
            timeoutMs: 5000,
            label: 'J1 __idWasmHost ready',
          });
          await page.fill('#stream-input', 'Journey 1 live stream post');
          await page.click('#stream-submit');
          await page.evaluate(`new Promise((resolve, reject) => {
            const t0 = performance.now();
            const poll = () => {
              if (document.getElementById('stream-list')?.textContent?.includes('Journey 1 live stream post')) return resolve(true);
              if (performance.now() - t0 > 3000) return reject(new Error('Stream post did not appear'));
              setTimeout(poll, 25);
            };
            poll();
          })`);

          await page.evaluate('window.__idWasmHost.whenIdle()');
          await page.click('#launch-bg-game-btn');
          await page.evaluate('window.__idWasmHost.whenIdle()');
          ctx.assert.assertEqual(
            await page.evaluate('window.__idWasmHost.isRealSessionPool()'),
            true,
            'J1 default view must use real WasmSessionPool',
          );
          const bgStart = await page.evaluate('window.__idWasmHost.getBgGameSession()');
          ctx.assert.assertEqual(bgStart?.sessionId, 'bg-game-asteroids', 'BG WASM asteroids session must start');
          ctx.assert.assert(bgStart?.ticks >= 1, 'BG WASM session must tick');
          ctx.assert.assertEqual(bgStart?.restartCount, 0, 'BG WASM session initial restartCount must be 0');

          // Smooth resize without reload XL -> LG -> MD -> SM
          const bp = await page.verifyResponsiveBreakpoints(
            [
              { name: 'XL', width: 1440, height: 900 },
              { name: 'LG', width: 1100, height: 800 },
              { name: 'MD', width: 768, height: 800 },
              { name: 'SM', width: 360, height: 740 },
            ],
            {
              tolerancePx: 1,
              probeExpr: '({ bgSessionId: window.__idWasmHost?.getBgGameSession()?.sessionId ?? null, bgTicks: window.__idWasmHost?.getBgGameSession()?.ticks ?? 0 })',
            },
          );
          ctx.assert.assert(bp.ok, `J1 responsive reflow failed: ${JSON.stringify(bp.snapshots.map((s) => ({ n: s.name, ov: s.overflow })))}`);

          // Switch across all 5 mobile pages cleanly at SM 360x740
          for (const [btnKey, regionSel] of [
            ['explore', '[data-region="center-explorer-graph"]'],
            ['stream', '[data-region="stream"]'],
            ['discover', '[data-region="right-sidebar"]'],
            ['apps', '[data-region="tabs-bar"]'],
            ['qotd', '[data-region="qotd"]'],
          ]) {
            await page.click(`[data-page-btn="${btnKey}"]`);
            const info = await page.queryInfo(regionSel);
            ctx.assert.assert(info.visible, `SM mobile page "${btnKey}" must activate and display ${regionSel}`);
            const ov = await page.checkNoHorizontalOverflow(1);
            ctx.assert.assert(ov.ok, `SM mobile page "${btnKey}" overflowed by ${ov.overflowPx}px`);
          }

          await page.evaluate(`new Promise((resolve) => {
            const t0 = performance.now();
            const poll = () => {
              const s = window.__idWasmHost?.getBgGameSession();
              if ((s && s.ticks > ${bgStart.ticks}) || performance.now() - t0 > 300) return resolve(true);
              setTimeout(poll, 25);
            };
            poll();
          })`);
          const bgEnd = await page.evaluate('window.__idWasmHost.getBgGameSession()');
          ctx.assert.assertEqual(bgEnd?.sessionId, bgStart.sessionId, 'BG session ID must survive XL->SM resize & 5-page switching');
          ctx.assert.assertEqual(bgEnd?.restartCount, 0, 'BG session must never restart across resize');
          ctx.assert.assert(bgEnd?.ticks > bgStart.ticks, 'BG session ticks must keep advancing across resize');
          ctx.assert.assertEqual(page.getPageErrors().length, 0, 'Zero page JS errors permitted');
        } finally {
          if (browser) await browser.close();
        }

        // 3. Zero-JS semantic HTML fallback routes /?view=...
        for (const view of ['explore', 'stream', 'discover', 'apps', 'qotd']) {
          const resp = await ctx.probes.http.httpRequest(`${baseUrl}/?view=${view}`, { timeoutMs: 5000 });
          ctx.assert.assertEqual(resp.status, 200, `/?view=${view} must return HTTP 200`);
          ctx.probes.http.assertZeroWasmSemanticHtml(resp.bytes, { allowEmbedSlot: false });
        }
      },
    },

    // J2
    {
      id: 't4.journey_02_multiplayer_game_to_stream_cross_app',
      tier: 4,
      suite: 'games',
      features: [1, 2, 4, 5, 6, 13, 14, 15, 16, 18],
      edgeCases: ['EC-2', 'EC-15'],
      title: 'J2: Multiplayer Game WASM + line-stdio match -> snapshot/restore -> signed AppResult -> Global Stream -> cross-app IRC/phpBB/Twitter replies',
      tags: ['tier4', 'journey', 'games', 'wasm', 'stdio', 'stream'],
      async run(ctx) {
        const baseUrl = resolveHttpBase(ctx);
        const gameWasm = resolveFirstWasm(ctx, ['e2e-journey-game', 'chess', 'asteroids'], 'web');
        const gameCmd = resolveStdioCommand(ctx, 'e2e_game_stdio', 'multiplayer game stdio CLI');

        // 1. Validate & play dual-instance deterministic WASM match + mid-game snapshot/restore (EC-2, EC-15)
        const zeroImp = await ctx.probes.wasm.checkZeroImports(gameWasm);
        ctx.assert.assert(zeroImp.ok && zeroImp.importCount === 0, 'Game WASM must have zero imports');
        const sessA = await ctx.probes.wasm.WasmAppSession.open(gameWasm, { prefix: 'web', seed: 99n });
        const sessB = await ctx.probes.wasm.WasmAppSession.open(gameWasm, { prefix: 'web', seed: 99n });
        ctx.assert.assertEqual(sessA.abiVersion(), 1, 'Game WASM ABI v1 required');
        for (const [seat, move] of [[1, 'e2e4'], [2, 'c7c5'], [1, 'g1f3']]) {
          sessA.update(seat, move);
          sessB.update(seat, move);
        }
        ctx.assert.assertEqual(sessA.recordsRaw(), sessB.recordsRaw(), 'Dual fresh WASM sessions must emit byte-for-byte identical recordsRaw()');
        ctx.assert.assertEqual(sessA.view(), sessB.view(), 'Dual fresh WASM sessions must emit byte-for-byte identical view()');
        ctx.assert.assertEqual(sessA.snapshot(), sessB.snapshot(), 'Dual fresh WASM sessions must emit byte-for-byte identical snapshot()');
        const rt = await sessA.verifySnapshotRoundTrip();
        ctx.assert.assert(rt.ok, `Mid-game snapshot round-trip failed: ${rt.errors?.join('; ')}`);

        // 2. Drive real line-stdio chess match (0 ESC) emitting structured app_result
        const stdioRes = await ctx.probes.stdio.runStdioSession({
          ...gameCmd,
          lines: ['f2f3', 'e7e5', 'g2g4', 'd8h4', 'records', 'quit'],
          timeoutMs: 5000,
        });
        ctx.probes.stdio.assertCleanLineProtocol(stdioRes, { minLines: 5, label: 'J2 multiplayer game stdio' });
        const resultLine = stdioRes.lines.find((l) => l.startsWith('{') && l.includes('"app_result"'));
        ctx.assert.assert(Boolean(resultLine), 'Game stdio must emit JSON records line containing app_result');
        const parsedRecords = JSON.parse(resultLine);
        const rawAppResult = parsedRecords?.app_result;
        ctx.assert.assert(rawAppResult && typeof rawAppResult === 'object', 'Parsed records must contain app_result object');
        ctx.assert.assert(typeof rawAppResult.app_id === 'string' && rawAppResult.app_id.length > 0, 'app_result.app_id required');
        ctx.assert.assertEqual(rawAppResult.result_kind, 'match', 'app_result.result_kind must be match');
        ctx.assert.assert(Array.isArray(rawAppResult.players) && rawAppResult.players.length >= 2, 'app_result.players required');
        ctx.assert.assert(typeof rawAppResult.outcome === 'string' && rawAppResult.outcome.length > 0, 'app_result.outcome required');
        const appResult = typeof rawAppResult.audit_hash === 'string' && rawAppResult.audit_hash.length > 0
          ? rawAppResult
          : { ...rawAppResult, audit_hash: `blake3:${blake3Hex(resultLine)}` };

        // 3. Publish signed app_result to Global Stream and attach cross-app IRC, phpBB, Twitter D3 replies
        const postRes = await postJson(ctx, baseUrl, '/api/stream/post', {
          kind: 'app_result',
          author: 'alice',
          app_result: appResult,
        });
        ctx.assert.assertEqual(postRes.status, 200, 'Stream publish must succeed');
        const itemId = postRes.data.item.id;
        const origDigest = postRes.data.item.content_digest;

        for (const [sourceApp, author, body] of [
          ['irc', 'bob', 'Rematch on #chess!'],
          ['phpbb', 'carol', 'Annotated moves in forum thread'],
          ['twitter', 'dave', 'Sicilian defense crushed!'],
        ]) {
          const r = await postJson(ctx, baseUrl, '/api/stream/reply', {
            target: itemId,
            source_app: sourceApp,
            author,
            body,
            context: { root: itemId, previous: [itemId] },
          });
          ctx.assert.assertEqual(r.status, 200, `${sourceApp} reply must succeed`);
          ctx.assert.assertEqual(r.data.target_digest, origDigest, 'Cross-app reply must never mutate original app_result');
        }

        const streamRes = await getJson(ctx, baseUrl, '/api/stream?kind=app_result');
        const card = streamRes.data.items.find((it) => it.id === itemId);
        ctx.assert.assert(Boolean(card), 'Global Stream must render published app_result card');
        ctx.assert.assertEqual(card.replies.length, 3, 'Card must show all 3 cross-app replies');
        ctx.assert.assertDeepEqual(
          card.replies.map((r) => r.source_app).sort(),
          ['irc', 'phpbb', 'twitter'],
          'Source app badges must be preserved on every cross-app reply',
        );
      },
    },

    // J3
    {
      id: 't4.journey_03_pure_layout_recursive_workspace_sessions',
      tier: 4,
      suite: 'layout',
      features: [50, 51, 54, 66, 67, 3],
      edgeCases: ['EC-3', 'EC-4', 'EC-5'],
      title: 'J3: Pure Layout Meta-App recursive 1m3 -> quarters -> side_panel workspace keeping host Pure, blocking direct IPC & preserving BG SessionPool',
      tags: ['tier4', 'journey', 'layout', 'purity', 'sessions'],
      async run(ctx) {
        const baseUrl = resolveHttpBase(ctx);
        const layoutWasm = resolveFirstWasm(ctx, ['e2e-journey-layout', 'layout'], 'web');
        const sess = await ctx.probes.wasm.WasmAppSession.open(layoutWasm, { prefix: 'web', seed: 1n });
        const layoutRec = sess.records();
        ctx.assert.assert(
          layoutRec?.pure === true || layoutRec?.purity === 'pure',
          'Layout Meta-App WASM must declare Pure mode',
        );

        // 1. Recursive layout tree nesting 1m3 -> quarters -> side_panel
        const vp = { x: 0, y: 0, w: 1200, h: 800 };
        const recursiveTree = {
          kind: 'Split',
          dir: 'v',
          weights: [2, 1],
          children: [
            {
              kind: 'Grid',
              cols: [1, 1],
              rows: [1, 1],
              cells: [
                { kind: 'Leaf', slot_id: 'q1', app_id: 'e2e-journey-game', mode: 'embed' },
                { kind: 'Leaf', slot_id: 'q2', app_id: 'gopher-viewer', mode: 'embed' },
                { kind: 'Leaf', slot_id: 'q3', app_id: 'obsidian', mode: 'embed' },
                {
                  kind: 'SidePanel',
                  sides: [{ pos: 'left', weight: 1, collapsible: true, node: { kind: 'Leaf', slot_id: 'sp-nav', app_id: 'file-explorer', mode: 'embed' } }],
                  center: { kind: 'Leaf', slot_id: 'sp-main', app_id: 'obsidian', mode: 'embed' },
                },
              ],
            },
            {
              kind: 'Split',
              dir: 'h',
              weights: [1, 1, 1],
              children: [
                { kind: 'Leaf', slot_id: 's1', app_id: 'irc', mode: 'embed' },
                { kind: 'Leaf', slot_id: 's2', app_id: 'stream', mode: 'embed' },
                { kind: 'Leaf', slot_id: 's3', app_id: 'qotd', mode: 'embed' },
              ],
            },
          ],
        };

        // Register real foreground & impure background sessions in SessionPool before workspace/introspection checks
        const j3Nonce = crypto.randomUUID().slice(0, 8);
        for (const sessSpec of [
          { session_id: `j3-obs-${j3Nonce}`, app_id: 'obsidian', slot_id: 'q3', page_id: 'workspace', status: 'foreground', x: 0, y: 0, width: 720, height: 450, focused: true },
          { session_id: `j3-fe-${j3Nonce}`, app_id: 'file-explorer', slot_id: 'sp-nav', page_id: 'workspace', status: 'foreground', x: 720, y: 0, width: 480, height: 450, focused: false },
          { session_id: `j3-chess-${j3Nonce}`, app_id: 'chess', slot_id: 'q1', page_id: 'games', status: 'foreground', x: 0, y: 0, width: 600, height: 600, focused: false },
          { session_id: `j3-irc-bg-${j3Nonce}`, app_id: 'irc', slot_id: 's1', page_id: 'workspace', status: 'background', escalated: true },
        ]) {
          const reg = await postJson(ctx, baseUrl, '/api/sessions', sessSpec);
          ctx.assert.assertEqual(reg.status, 201, `J3 register host session ${sessSpec.session_id}`);
        }

        const ws1 = await postJson(ctx, baseUrl, '/api/layout/workspace', { preset: '1m3', mode: 'embed', tree: recursiveTree, viewport: vp });
        ctx.assert.assertEqual(ws1.status, 200, 'Recursive Embed workspace must solve cleanly');
        ctx.assert.assertEqual(ws1.data.host_pure, true, 'Pure Layout host MUST remain structurally Pure under Embed');
        assertNonOverlappingIntegerRects(ctx, ws1.data.rects, vp, 'J3-recursive-1m3');

        // Verify composition purity & direct IPC isolation
        const compEmbed = await postJson(ctx, baseUrl, '/api/caps/compose', {
          mode: 'embed',
          parent: { id: 'layout', capabilities: ['layout.self', 'embed.slot'] },
          child: { id: 'game-net', capabilities: ['time.tick', 'http.fetch'] },
        });
        ctx.assert.assertEqual(compEmbed.data.parent_effective?.is_pure, true, 'Embed host stays Pure');
        const ipcBlocked = await postJson(ctx, baseUrl, '/api/caps/cross-boundary-call', { mode: 'embed', from: 'q1', to: 'q2' });
        ctx.assert.assertEqual(ipcBlocked.status, 403, 'Direct cross-slot IPC must be blocked in Embed mode');
        ctx.assert.assertEqual(ipcBlocked.data.code, 'isolation_boundary_violation', 'Expected isolation_boundary_violation');

        // Switch presets 1m3 -> quarters -> side_panel -> 1m3 and confirm SessionPool ticks advance continuously
        const startTicks = new Map(ws1.data.sessions.map((s) => [s.session_id, s.ticks]));
        let lastWs = ws1;
        for (const preset of ['quarters', 'side_panel', '1m3']) {
          lastWs = await postJson(ctx, baseUrl, '/api/layout/workspace', { preset, mode: 'embed', viewport: vp });
          ctx.assert.assertEqual(lastWs.status, 200, `Switching workspace to ${preset} must succeed`);
          ctx.assert.assertEqual(lastWs.data.host_pure, true, `Host must remain Pure on preset ${preset}`);
          assertNonOverlappingIntegerRects(ctx, lastWs.data.rects, vp, `J3-${preset}`);
        }
        for (const s of lastWs.data.sessions) {
          ctx.assert.assert(s.ticks > startTicks.get(s.session_id), `Background session ${s.session_id} must keep ticking across preset switches`);
        }

        // Contrast Integrate mode with pure child (stays Pure) vs impure hosted apps (taints Impure)
        const wsIntPure = await postJson(ctx, baseUrl, '/api/layout/workspace', {
          preset: 'quarters',
          mode: 'integrate',
          child_apps: ['docs-viewer'],
          viewport: vp,
        });
        ctx.assert.assertEqual(wsIntPure.data.host_pure, true, 'Integrate mode with pure child docs-viewer must keep host Pure');
        const wsInt = await postJson(ctx, baseUrl, '/api/layout/workspace', { preset: 'quarters', mode: 'integrate', viewport: vp });
        ctx.assert.assertEqual(wsInt.data.host_pure, false, 'Integrate mode with impure child must taint host Impure');

        // Verify Tier 0 -> 1 -> 2 -> 3 layout introspection escalation, ungranted/wildcard denials & revocation (EC-4)
        const t0 = await postJson(ctx, baseUrl, '/api/layout/introspect', { tier: 0, grants: [], slot_id: 'q1' });
        ctx.assert.assertEqual(t0.status, 200, 'J3 Tier 0 layout.self must always succeed');
        ctx.assert.assert(t0.data.own_rect && typeof t0.data.own_rect.w === 'number', 'J3 Tier 0 must return own_rect');
        const t1Deny = await postJson(ctx, baseUrl, '/api/layout/introspect', { tier: 1, grants: [] });
        ctx.assert.assertEqual(t1Deny.status, 403, 'J3 ungranted Tier 1 must be denied');
        ctx.assert.assertEqual(t1Deny.data.slots, undefined, 'J3 ungranted Tier 1 must leak zero slots');
        const t1Ok = await postJson(ctx, baseUrl, '/api/layout/introspect', { tier: 1, grants: ['layout.inspect.page'], requester: `j3-obs-${j3Nonce}` });
        ctx.assert.assertEqual(t1Ok.status, 200, 'J3 granted Tier 1 must succeed');
        ctx.assert.assert(Array.isArray(t1Ok.data.slots) && t1Ok.data.slots.length >= 2, 'J3 Tier 1 must return current page slots');
        const t2Deny = await postJson(ctx, baseUrl, '/api/layout/introspect', { tier: 2, grants: ['layout.inspect.page'] });
        ctx.assert.assertEqual(t2Deny.status, 403, 'J3 Tier 2 must be denied with only Tier 1 grant');
        ctx.assert.assertEqual(t2Deny.data.pages, undefined, 'J3 ungranted Tier 2 must leak zero pages');
        const t2Ok = await postJson(ctx, baseUrl, '/api/layout/introspect', { tier: 2, grants: ['layout.inspect.pages'] });
        ctx.assert.assertEqual(t2Ok.status, 200, 'J3 granted Tier 2 must succeed');
        ctx.assert.assert(Array.isArray(t2Ok.data.pages) && t2Ok.data.pages.length >= 2, 'J3 Tier 2 must return workspace pages');
        const t3Wild = await postJson(ctx, baseUrl, '/api/layout/introspect', { tier: 3, grants: ['*'] });
        ctx.assert.assertEqual(t3Wild.status, 403, 'J3 Tier 3 MUST reject wildcard *');
        ctx.assert.assertEqual(t3Wild.data.background_sessions, undefined, 'J3 Tier 3 wildcard denial must leak zero sessions');
        const t3Ok = await postJson(ctx, baseUrl, '/api/layout/introspect', { tier: 3, grants: ['layout.inspect.background'] });
        ctx.assert.assertEqual(t3Ok.status, 200, 'J3 explicit Tier 3 grant must succeed');
        ctx.assert.assert(Array.isArray(t3Ok.data.background_sessions) && t3Ok.data.background_sessions.length >= 1, 'J3 Tier 3 must return background sessions');
        const t3Rev = await postJson(ctx, baseUrl, '/api/layout/introspect', { tier: 3, grants: [] });
        ctx.assert.assertEqual(t3Rev.status, 403, 'J3 revoked Tier 3 must deny immediately');
        ctx.assert.assertEqual(t3Rev.data.background_sessions, undefined, 'J3 revoked Tier 3 must leak zero sessions');
      },
    },

    // J4
    {
      id: 't4.journey_04_social_knowledge_collab_workflow',
      tier: 4,
      suite: 'social',
      features: [14, 15, 16, 19, 22, 23, 24, 25, 26, 27, 29],
      edgeCases: ['EC-6', 'EC-7', 'EC-11'],
      title: 'J4: Social + Knowledge collab (Obsidian YAML/wikilinks + #17070 draft sync + Jira/MindMap cycle rejection + D2/D5 privacy + Talk Page + cross-post quote)',
      tags: ['tier4', 'journey', 'social', 'knowledge', 'd2', 'd5'],
      async run(ctx) {
        const baseUrl = resolveHttpBase(ctx);
        const j4Nonce = crypto.randomUUID().slice(0, 8);
        const draftDocId = `j4-draft-${j4Nonce}`;
        const talkDocId = `note-j4-${j4Nonce}`;

        // 1. Obsidian Markdown + YAML frontmatter + [[wikilinks]] + real Chrome CDP #17070 offline draft reopen (EC-11)
        const obs = await postJson(ctx, baseUrl, '/api/collab/obsidian', {
          markdown: '---\ntitle: Architecture RFC\ntags: [id, graph]\n---\nSee [[Design-D2]] and [[Jira-42]].',
        });
        ctx.assert.assertEqual(obs.data.has_frontmatter, true, 'YAML frontmatter must be preserved intact');
        ctx.assert.assertDeepEqual(obs.data.wikilinks, ['Design-D2', 'Jira-42'], 'Obsidian [[wikilinks]] must parse cleanly');

        let browser = null;
        try {
          browser = await ctx.probes.dom.launchBrowser({ timeoutMs: 15000 });
          const page = await browser.openPage(`${baseUrl}/?docId=${encodeURIComponent(draftDocId)}`, {
            width: 1280,
            height: 800,
            mobile: false,
            timeoutMs: 12000,
          });
          const editorInfo = await page.queryInfo('#editor-container');
          ctx.assert.assert(editorInfo.exists && editorInfo.visible, 'J4 #editor-container must be visible');
          await page.waitForFunction(
            'typeof window.__idDraftState === "object" && window.__idDraftState !== null && typeof window.__idWasmHost === "object"',
            { timeoutMs: 5000, label: 'J4 draft handler script ready' },
          );
          await page.click('#simulate-offline-btn');
          await page.waitForFunction('Boolean(window.__idDraftState?.offline)', {
            timeoutMs: 3000,
            label: 'J4 offline mode engaged',
          });
          await page.fill('#editor-textarea', obs.data.body);
          await page.waitForFunction('Boolean(window.__idDraftState?.persisted)', {
            timeoutMs: 3000,
            label: 'J4 offline edit persisted',
          }).catch(() => false);
          const persisted = await page.evaluate('Boolean(window.__idDraftState?.persisted)');
          ctx.assert.assertEqual(persisted, true, 'J4 offline edit must persist draft locally');
          await page.click('#reopen-online-btn');
          const saveDisabled = await page.evaluate('document.querySelector("#save-btn")?.disabled');
          ctx.assert.assertEqual(saveDisabled, false, 'J4 #17070 fix: #save-btn MUST become enabled on offline draft reopen');
          await page.click('#save-btn');
          await page.evaluate(`new Promise((resolve, reject) => {
            const t0 = performance.now();
            const poll = () => {
              if (window.__idDraftState?.synced) return resolve(true);
              if (performance.now() - t0 > 3000) return reject(new Error('J4 draft did not sync'));
              setTimeout(poll, 25);
            };
            poll();
          })`);
          ctx.assert.assertEqual(page.getPageErrors().length, 0, 'J4 Chrome CDP must produce 0 page JS errors');
        } finally {
          if (browser) await browser.close();
        }
        const syncedDraft = await getJson(ctx, baseUrl, `/api/drafts/sync?docId=${encodeURIComponent(draftDocId)}`);
        ctx.assert.assertEqual(syncedDraft.status, 200, 'J4 #17070 draft sync retrieval must succeed');
        ctx.assert.assertEqual(syncedDraft.data.content, obs.data.body, 'J4 synced draft content must match Obsidian body');

        // 2. Jira Kanban blocks DAG cycle rejection & Mind Map reparent cycle rejection
        const j4Jira1 = `JIRA-1-${j4Nonce}`;
        const j4Jira2 = `JIRA-2-${j4Nonce}`;
        const j4Jira3 = `JIRA-3-${j4Nonce}`;
        const jl1 = await postJson(ctx, baseUrl, '/api/collab/jira/link', { from: j4Jira1, to: j4Jira2 });
        ctx.assert.assertEqual(jl1.status, 200, 'Jira edge 1->2 created');
        const jl2 = await postJson(ctx, baseUrl, '/api/collab/jira/link', { from: j4Jira2, to: j4Jira3 });
        ctx.assert.assertEqual(jl2.status, 200, 'Jira edge 2->3 created');
        const jiraCycle = await postJson(ctx, baseUrl, '/api/collab/jira/link', { from: j4Jira3, to: j4Jira1 });
        ctx.assert.assertEqual(jiraCycle.status, 409, 'Jira blocks DAG cycle MUST be rejected');
        ctx.assert.assertEqual(jiraCycle.data.error, 'dag_cycle_detected', 'Expected dag_cycle_detected');

        const j4Root = `root-${j4Nonce}`;
        const j4NodeA = `node-a-${j4Nonce}`;
        const j4NodeB = `node-b-${j4Nonce}`;
        const mm1 = await postJson(ctx, baseUrl, '/api/collab/mindmap/reparent', { node: j4NodeA, new_parent: j4Root });
        ctx.assert.assertEqual(mm1.status, 200, 'Mind Map parent link nodeA->root created');
        const mm2 = await postJson(ctx, baseUrl, '/api/collab/mindmap/reparent', { node: j4NodeB, new_parent: j4NodeA });
        ctx.assert.assertEqual(mm2.status, 200, 'Mind Map parent link nodeB->nodeA created');
        const mmCycle = await postJson(ctx, baseUrl, '/api/collab/mindmap/reparent', { node: j4NodeA, new_parent: j4NodeB });
        ctx.assert.assertEqual(mmCycle.status, 409, 'Mind Map cycle reparent MUST be rejected');
        ctx.assert.assertEqual(mmCycle.data.error, 'mindmap_cycle_detected', 'Expected mindmap_cycle_detected');

        // 3. D2 private transclusion zero-metadata leak & D5 focus_unavailable coalescence
        const j4TargetId = `j4-priv-${j4Nonce}`;
        const j4NoteId = `j4-pub-${j4Nonce}`;
        await postJson(ctx, baseUrl, '/api/core-graph/object', {
          id: j4TargetId,
          title: 'J4 Private Security Incident',
          body: 'Confidential J4 body',
          owner: 'security-ops',
          object_policy: ['authorized-member'],
        });
        await postJson(ctx, baseUrl, '/api/core-graph/object', {
          id: j4NoteId,
          title: 'J4 Public Note',
          body: `Links to ${j4TargetId}`,
          owner: 'alice',
          object_policy: 'public',
          inner_embeds: [{ link_id: `j4-em-${j4Nonce}`, target_id: j4TargetId, kind: 'snapshot' }],
        });
        const d2Out = await getJson(ctx, baseUrl, `/api/d2/render?note=${encodeURIComponent(j4NoteId)}&viewer=outsider`);
        ctx.assert.assertDeepEqual(d2Out.data.transclusions[0], { state: 'unavailable' }, 'D2 private transclusion must leak zero metadata');
        const qPriv = await postJson(ctx, baseUrl, '/api/d5/graph/query', { focus: j4TargetId, viewer: 'outsider' });
        const qMiss = await postJson(ctx, baseUrl, '/api/d5/graph/query', { focus: 'nonexistent-999', viewer: 'outsider' });
        ctx.assert.assertEqual(qPriv.status, qMiss.status, 'D5 HTTP status must coalesce identically');
        ctx.assert.assertEqual(qPriv.text, qMiss.text, 'D5 unreadable private vs nonexistent MUST coalesce byte-identically');
        ctx.assert.assertEqual(qPriv.data.error, 'focus_unavailable', 'D5 unreadable and nonexistent must return exact error code focus_unavailable');

        // 4. Per-Object Talk Page version-pinned discussion + isolated changelog chain verification
        const talk = await postJson(ctx, baseUrl, '/api/talk/post', {
          object_id: talkDocId,
          pinned_version: 'v1',
          author: 'carol',
          body: 'Proposal for RFC section 3',
        });
        ctx.assert.assertEqual(talk.data.post.domain, 'id.talk-post/v1', 'Talk post must carry TALK_POST_DOMAIN');
        const chain = await postJson(ctx, baseUrl, '/api/talk/verify-chain', { object_id: talkDocId });
        ctx.assert.assertEqual(chain.data.ok, true, 'Talk Page changelog chain must verify');
        ctx.assert.assertEqual(chain.data.verified_count, 1, 'Isolated J4 Talk Page changelog must verify 1 entry');

        // 5. Cross-post quote with snapshot.digest to phpBB, IRC, Twitter
        for (const targetApp of ['phpbb', 'irc', 'twitter']) {
          const xp = await postJson(ctx, baseUrl, '/api/collab/crosspost', {
            target_app: targetApp,
            quote_text: 'See [[Design-D2]] and [[Jira-42]].',
          });
          ctx.assert.assertEqual(xp.status, 200, `Cross-post to ${targetApp} must succeed`);
          ctx.assert.assertMatch(xp.data.snapshot?.digest || '', /^raw-blake3-256\.[0-9a-f]{64}$/, 'Cross-post quote must carry snapshot.digest');
        }
      },
    },

    // J5
    {
      id: 't4.journey_05_data_analysis_sheets_notebook_pdf_decks',
      tier: 4,
      suite: 'viewers',
      features: [31, 32, 35, 36, 56],
      edgeCases: [],
      title: 'J5: Analytical publishing workflow — Python Sheets -> Jupyter/Roclet .ipynb v4 -> deterministic PDF 1.4 -> Docs & Decks Viewers (stdio + semantic HTML)',
      tags: ['tier4', 'journey', 'sheets', 'notebook', 'pdf', 'decks'],
      async run(ctx) {
        const baseUrl = resolveHttpBase(ctx);
        const sheetsCmd = resolveStdioCommand(ctx, 'apps_sheets', 'Python Sheets stdio CLI');
        const notebookCmd = resolveStdioCommand(ctx, 'apps_notebook', 'Jupyter/Roclet Notebook stdio CLI');
        const docsCmd = resolveStdioCommand(ctx, 'apps_docs_viewer', 'Docs Viewer stdio CLI');
        const decksCmd = resolveStdioCommand(ctx, 'apps_decks', 'Decks Viewer stdio CLI');

        // 1. Real Python Sheets reactive DAG, #CYCLE!, sandbox isolation & cell listing (0 ESC)
        const sRun = await ctx.probes.stdio.runStdioSession({
          ...sheetsCmd,
          lines: [
            'CLEAR',
            'SET A1 10',
            'SET A2 20',
            'SET A3 30',
            'SET B1 =sum(A1:A3)',
            'SET A1 15',
            'GET B1',
            'SET C1 =C2+1',
            'SET C2 =C1+1',
            'GET C1',
            'SET E1 =import os',
            'GET E1',
            'LIST',
            'QUIT',
          ],
          timeoutMs: 10000,
        });
        ctx.probes.stdio.assertCleanLineProtocol(sRun, { minLines: 14, label: 'J5 sheets stdio' });
        ctx.assert.assertIncludes(sRun.lines, 'SET_OK B1=60', '=sum(A1:A3) initial value');
        ctx.assert.assertIncludes(sRun.lines, 'VAL B1=65', 'Upstream edit must recalculate B1=65');
        ctx.assert.assertIncludes(sRun.lines, 'VAL C1=#CYCLE!', 'Circular formula must report #CYCLE!');
        ctx.assert.assertMatch(
          sRun.lines.find((l) => l.startsWith('VAL E1=')) || '',
          /^VAL E1=#ERR:.*(sandbox_forbidden|SandboxViolation)/i,
          'Sandbox must block import os',
        );
        ctx.assert.assert(
          sRun.lines.some((l) => l.includes('B1=65') && l.includes('=sum(A1:A3)')),
          'LIST output must include recalculated B1 cell and formula',
        );

        // 2. Real Jupyter/Roclet .ipynb v4 reactive notebook out-of-order execution (0 ESC)
        const nRun = await ctx.probes.stdio.runStdioSession({
          ...notebookCmd,
          lines: [
            'clear',
            'mode roclet',
            'add_code c_tot total = revenue * 2',
            'add_code c_rev revenue = 60',
            'dep c_tot c_rev',
            'add_code c_bad bad = 1 / 0',
            'run',
            'export ipynb',
            'quit',
          ],
          timeoutMs: 10000,
        });
        ctx.probes.stdio.assertCleanLineProtocol(nRun, { minLines: 8, label: 'J5 notebook stdio' });
        const nbLine = nRun.lines.find((l) => l.startsWith('{') && l.includes('"nbformat"'));
        ctx.assert.assert(Boolean(nbLine), 'Notebook export ipynb must emit .ipynb v4 JSON');
        const nbOut = JSON.parse(nbLine);
        const totCell = nbOut.cells.find((c) => c.id === 'c_tot') ?? nbOut.cells[0];
        const badCell = nbOut.cells.find((c) => c.id === 'c_bad') ?? nbOut.cells[2];
        ctx.assert.assertEqual(totCell?.outputs?.[0]?.data?.['text/plain'], '120', 'Out-of-order reactive cell must compute 120');
        ctx.assert.assertEqual(badCell?.outputs?.[0]?.output_type, 'error', 'Cell error must be isolated');

        // 3. Deterministic PDF 1.4 export & parse via real id-web endpoints
        const pdfPayload = {
          title: 'Q4 Executive Brief',
          blocks: ['Revenue doubled to 120', 'Reactive sheets total 65'],
        };
        const pdfResp1 = await ctx.probes.http.httpRequest(`${baseUrl}/api/docs/pdf`, {
          method: 'POST',
          body: pdfPayload,
          timeoutMs: 10000,
        });
        const pdfResp2 = await ctx.probes.http.httpRequest(`${baseUrl}/api/docs/pdf`, {
          method: 'POST',
          body: pdfPayload,
          timeoutMs: 10000,
        });
        ctx.assert.assertEqual(pdfResp1.status, 200, 'POST /api/docs/pdf #1 must return 200');
        ctx.assert.assertEqual(pdfResp2.status, 200, 'POST /api/docs/pdf #2 must return 200');
        const pdf1 = Buffer.from(pdfResp1.bytes);
        const pdf2 = Buffer.from(pdfResp2.bytes);
        ctx.assert.assert(pdf1.equals(pdf2), 'PDF export must be byte-for-byte deterministic');
        assertValidPdf14Bytes(ctx, pdf1);
        const pdf1Latin1 = pdf1.toString('latin1');
        ctx.assert.assertIncludes(pdf1Latin1, 'Q4 Executive Brief', 'Exported PDF bytes must embed report title');
        ctx.assert.assertIncludes(pdf1Latin1, 'Revenue doubled to 120', 'Exported PDF bytes must embed report body text');

        const parsedPdf = await postJson(ctx, baseUrl, '/api/docs/parse', {
          kind: 'pdf',
          bytesBase64: pdf1.toString('base64'),
        });
        ctx.assert.assertEqual(parsedPdf.status, 200, 'POST /api/docs/parse must accept exported PDF 1.4');
        ctx.assert.assertEqual(parsedPdf.data.ok, true, 'Parsed PDF ok must be true');
        ctx.assert.assertEqual(parsedPdf.data.kind, 'pdf', 'Parsed kind must be pdf');
        ctx.assert.assert(parsedPdf.data.pages >= 1, 'Parsed PDF must report at least 1 page');
        ctx.assert.assertEqual(parsedPdf.data.byteLength, pdf1.length, 'Parsed PDF byteLength must match exact exported PDF length');
        ctx.assert.assertIncludes(parsedPdf.data.title, 'Q4 Executive Brief', 'Docs Viewer must extract PDF report title');
        ctx.assert.assertIncludes(parsedPdf.data.text, 'Revenue doubled to 120', 'Docs Viewer must extract PDF report body text');

        // 4. Drive real Docs Viewer & Decks Viewer over line-stdio (0 ESC)
        const docRun = await ctx.probes.stdio.runStdioSession({
          ...docsCmd,
          lines: ['export_pdf', 'next', 'quit'],
          timeoutMs: 5000,
        });
        ctx.probes.stdio.assertCleanLineProtocol(docRun, { minLines: 4, label: 'J5 docs-viewer stdio' });
        ctx.assert.assertIncludes(docRun.stdout, 'PDF_EXPORT ok', 'Docs Viewer stdio must export valid PDF');
        ctx.assert.assertIncludes(docRun.stdout, 'header=%PDF-1.4', 'Docs Viewer PDF export header must be %PDF-1.4');
        ctx.assert.assertIncludes(docRun.stdout, 'eof=%%EOF', 'Docs Viewer PDF export must end with %%EOF');
        ctx.assert.assertIncludes(docRun.stdout, 'PAGE 2/4', 'Docs Viewer next advances to page 2');

        const deckRun = await ctx.probes.stdio.runStdioSession({
          ...decksCmd,
          lines: ['next', 'quit'],
          timeoutMs: 5000,
        });
        ctx.probes.stdio.assertCleanLineProtocol(deckRun, { minLines: 4, label: 'J5 decks stdio' });
        ctx.assert.assertIncludes(deckRun.stdout, 'clamped_index=0', 'Decks Viewer starts on clamped slide index 0');
        ctx.assert.assertIncludes(deckRun.stdout, 'SLIDE 2/4 index=1', 'Decks Viewer next advances to slide index 1');

        // 5. Zero-WASM semantic HTML viewer route
        const htmlViewer = await ctx.probes.http.httpRequest(`${baseUrl}/native/docs-viewer`, { timeoutMs: 5000 });
        ctx.assert.assertEqual(htmlViewer.status, 200, '/native/docs-viewer must return 200');
        ctx.probes.http.assertZeroWasmSemanticHtml(htmlViewer.bytes, { allowEmbedSlot: false });
        if (ctx.targets?.apps?.['docs-viewer']) {
          ctx.assert.assertIncludes(htmlViewer.text, 'ID Multiplatform Architecture Guide', 'Live /native/docs-viewer must execute docs-viewer.wasm');
        }
      },
    },

    // J6
    {
      id: 't4.journey_06_media_files_instagram_workflow',
      tier: 4,
      suite: 'viewers',
      features: [17, 33, 34, 37, 38],
      edgeCases: ['EC-6', 'EC-9'],
      title: 'J6: File Explorer traversal refusal -> MediaStream 64 KiB/256 MiB ceiling -> #5342 magic-byte MIME -> WebVTT + terminal ladder -> Instagram album',
      tags: ['tier4', 'journey', 'media', 'files', 'instagram'],
      async run(ctx) {
        const baseUrl = resolveHttpBase(ctx);
        const media = ctx.targets?.e2eSuite?.media;
        if (!media?.validPngPath || !media?.spoofedPngPath) {
          ctx.assert.missingArtifact('media fixtures', 'ctx.targets.e2eSuite.media');
        }

        // 1. File Explorer path-traversal refusal + client.file.read disclosure
        const trav = await getJson(ctx, baseUrl, '/api/files/list?path=../../etc/passwd');
        ctx.assert.assertEqual(trav.status, 403, 'Path traversal ../../etc/passwd MUST be refused');
        ctx.assert.assertEqual(trav.data.error, 'path_traversal_refused', 'Expected path_traversal_refused');
        const okDir = await getJson(ctx, baseUrl, '/api/files/list?path=/workspace');
        ctx.assert.assertEqual(okDir.status, 200, 'Safe File Explorer path must succeed');
        ctx.assert.assertEqual(okDir.data.required_capability, 'client.file.read', 'File Explorer must disclose client.file.read');

        // 2. MediaStream 64 KiB frame cap & 256 MiB cumulative ceiling before allocation
        const streamNonce = crypto.randomUUID();
        const frameCap = await postJson(ctx, baseUrl, '/api/media/stream/push', {
          stream_id: `j6-1-${streamNonce}`,
          initial_bytes: 0,
          frame_bytes: 65537,
        });
        ctx.assert.assertEqual(frameCap.status, 413, '64 KiB+1 frame must return 413');
        ctx.assert.assertEqual(frameCap.data.error, 'FrameTooLarge', '64 KiB+1 frame must fail');
        const ceilFail = await postJson(ctx, baseUrl, '/api/media/stream/push', {
          stream_id: `j6-2-${streamNonce}`,
          initial_bytes: 268435456,
          frame_bytes: 16,
        });
        ctx.assert.assertEqual(ceilFail.status, 413, 'Exceeding 256 MiB ceiling must fail');
        ctx.assert.assertEqual(ceilFail.data.error, 'Oversize', 'Expected Oversize');
        ctx.assert.assertEqual(ceilFail.data.buffered_bytes, 268435456, 'Buffer must not grow past ceiling');

        // 3. #5342 Magic-byte MIME verification
        const okPng = await postJson(ctx, baseUrl, '/api/media/upload', {
          claimed_mime: 'image/png',
          data_b64: fs.readFileSync(media.validPngPath).toString('base64'),
        });
        ctx.assert.assertEqual(okPng.status, 200, 'Valid PNG accepted');
        const badPng = await postJson(ctx, baseUrl, '/api/media/upload', {
          claimed_mime: 'image/png',
          data_b64: fs.readFileSync(media.spoofedPngPath).toString('base64'),
        });
        ctx.assert.assertEqual(badPng.status, 415, 'Spoofed HTML-as-PNG must be rejected');

        // 4. WebVTT captions without audio device + unauthorized transcript withholding + real Kitty APC sanitization (EC-6)
        const j6CapSeed = await postJson(ctx, baseUrl, '/api/media/captions/clip-1', {
          owner: 'alice',
          actor: 'alice',
          object_policy: ['alice', 'bob'],
          webvtt: 'WEBVTT\n\n00:00:00.000 --> 00:00:02.000\nJ6 Caption Track\n\n00:00:02.000 --> 00:00:04.000\nGraceful degradation when audio device is unavailable.\n',
        });
        ctx.assert.assertEqual(j6CapSeed.status, 201, 'J6 WebVTT caption upload must return 201');
        const vtt = await ctx.probes.http.httpRequest(`${baseUrl}/api/media/captions/clip-1?viewer=alice&audioDevice=none`, { timeoutMs: 5000 });
        ctx.assert.assertEqual(vtt.status, 200, 'Authorized WebVTT captions must succeed without audio device');
        ctx.assert.assertIncludes(vtt.text, '00:00:02.000 --> 00:00:04.000', 'WebVTT cue required');
        const unauthVtt = await getJson(ctx, baseUrl, '/api/media/captions/clip-1?viewer=unauthorized');
        ctx.assert.assertEqual(unauthVtt.status, 403, 'Unauthorized WebVTT transcript MUST be withheld');
        ctx.assert.assertEqual(unauthVtt.data.error, 'transcript_unavailable', 'Expected transcript_unavailable');

        const j6PngA = buildValidPngBytes(4, 4, {
          pixelFn: (_x, y) => (y < 2 ? [255, 255, 255] : [0, 0, 0]),
        });
        const j6PngB = buildValidPngBytes(4, 4, {
          pixelFn: (_x, y) => (y < 2 ? [0, 0, 0] : [255, 255, 255]),
        });
        const ladder = await postJson(ctx, baseUrl, '/api/media/terminal-ladder', {
          image_b64: Buffer.from(j6PngA).toString('base64'),
          guest_caption: 'photo \x1b_Ga=T,f=100;AAAA\x1b\\ ok',
        });
        const ladderB = await postJson(ctx, baseUrl, '/api/media/terminal-ladder', {
          image_b64: Buffer.from(j6PngB).toString('base64'),
          guest_caption: 'inverted',
        });
        ctx.assert.assertEqual(ladder.status, 200, 'J6 terminal ladder must return 200');
        ctx.assert.assertEqual(ladderB.status, 200, 'J6 second terminal ladder must return 200');
        ctx.assert.assert(typeof ladder.data.halfblock_preview === 'string' && ladder.data.halfblock_preview.length > 0, 'J6 pixel-derived halfblock non-empty');
        ctx.assert.assert(typeof ladder.data.ascii_preview === 'string' && ladder.data.ascii_preview.length > 0, 'J6 pixel-derived ASCII non-empty');
        ctx.assert.assertNotEqual(ladder.data.halfblock_preview, ladderB.data.halfblock_preview, 'J6 distinct PNGs produce distinct halfblock previews');
        ctx.assert.assertNotEqual(ladder.data.ascii_preview, ladderB.data.ascii_preview, 'J6 distinct PNGs produce distinct ASCII previews');
        ctx.assert.assertZeroEscBytes(ladder.data.halfblock_preview, 'J6 terminal halfblock');
        ctx.assert.assertZeroEscBytes(ladder.data.ascii_preview, 'J6 terminal ascii');
        ctx.assert.assertZeroEscBytes(ladder.data.rendered_text, 'J6 sanitized guest terminal caption');
        ctx.assert.assertIncludes(ladder.data.rendered_text, 'photo', 'J6 sanitized guest caption must preserve safe prefix');
        ctx.assert.assertIncludes(ladder.data.rendered_text, 'ok', 'J6 sanitized guest caption must preserve safe suffix');
        ctx.assert.assertNotIncludes(ladder.data.rendered_text, '_Ga=T', 'J6 raw Kitty APC payload must be stripped');

        // 5. Instagram album + cross-app reply comments + D3 §5 unauthorized attach refusal (EC-6)
        const j6Post = await postJson(ctx, baseUrl, '/api/instagram/feed', {
          id: 'ig-post-j6',
          author: 'alice',
          album_nest: 'nest-travel-album',
          media_ref: { mime: 'image/png', width: 1, height: 1 },
          caption: 'Sunset over the lake',
        });
        ctx.assert.assertEqual(j6Post.status, 200, 'J6 Instagram feed post must succeed');
        const j6Reply = await postJson(ctx, baseUrl, '/api/instagram/feed/reply', {
          post_id: 'ig-post-j6',
          source_app: 'irc',
          author: 'bob',
          body: 'Great shot from #general!',
        });
        ctx.assert.assertEqual(j6Reply.status, 200, 'J6 Instagram cross-app reply must succeed');
        const feed = await getJson(ctx, baseUrl, '/api/instagram/feed?album_nest=nest-travel-album');
        const j6FeedPost = (feed.data.posts || []).find((p) => p.id === 'ig-post-j6');
        ctx.assert.assert(Boolean(j6FeedPost), 'J6 Instagram post ig-post-j6 present in album feed');
        ctx.assert.assertEqual(j6FeedPost.album_nest, 'nest-travel-album', 'Instagram nest album present');
        ctx.assert.assert(j6FeedPost.replies?.length >= 1, 'Cross-app chat reply comment present');
        const attachDenied = await postJson(ctx, baseUrl, '/api/instagram/attach', {
          target: 'private-secret-1',
          target_private: true,
          caller_has_read_cap: false,
        });
        ctx.assert.assertEqual(attachDenied.status, 403, 'D3 §5 anti-exfiltration: unauthorized attach of private target MUST be refused');
        ctx.assert.assertEqual(attachDenied.data.error, 'attach_read_cap_required', 'Expected attach_read_cap_required');
      },
    },

    // J7
    {
      id: 't4.journey_07_sneakernet_qr_idbundle_roundtrip',
      tier: 4,
      suite: 'knowledge',
      features: [40, 41, 53, 25, 28],
      edgeCases: ['EC-8'],
      title: 'J7: Offline sneakernet workflow — author D3 note/reply/dangling-mention -> pack signed IDBUNDLE v1 -> QR uppercase D1 URI -> peer decode & isolated verify-before-merge import',
      tags: ['tier4', 'journey', 'sneakernet', 'qr', 'idbundle'],
      async run(ctx) {
        const baseUrl = resolveHttpBase(ctx);
        const nonce = crypto.randomUUID();

        // 1. Author fresh D3 note + reply + dangling-mention link objects and pack into a freshly Ed25519-signed D4 IDBUNDLE v1
        const noteObj = { kind: 'note', author: 'alice', nonce, title: `Field Dispatch ${nonce.slice(0, 8)}`, body: 'Offline survey complete.' };
        const replyObj = { kind: 'reply', author: 'bob', nonce, body: 'Confirmed at north checkpoint.' };
        const danglingMentionObj = {
          kind: 'link',
          verb: 'mention',
          author: 'bob',
          nonce,
          target: `id://any/graph/v2/obj/raw-blake3-256.${'ee'.repeat(32)}`,
        };
        const packed = await postJson(ctx, baseUrl, '/api/idbundle/pack', {
          creator_identity: 'did:id:alice',
          objects: [
            { kind: 1, payload_json: noteObj },
            { kind: 1, payload_json: replyObj },
            { kind: 2, payload_json: danglingMentionObj },
          ],
          extra_tlvs: [{ tag: 0x82, value_utf8: `j7-sneakernet-${nonce.slice(0, 8)}` }],
        });
        ctx.assert.assertEqual(packed.status, 200, 'J7 packing freshly authored objects into signed IDBUNDLE v1 must succeed');
        ctx.assert.assertEqual(packed.data.object_count, 3, 'Packed bundle must contain all 3 authored objects');
        ctx.assert.assertEqual(packed.data.object_digests?.length, 3, 'Packed bundle must report all 3 object digests');

        const canonicalUri = packed.data.bundle_uri;
        ctx.assert.assertEqual(canonicalUri.length, 101, 'D1 canonical object URI must be exactly 101 chars');
        ctx.assert.assertEqual(
          canonicalUri,
          `id://any/graph/v2/obj/raw-blake3-256.${packed.data.manifest_digest}`,
          'Bundle URI must match packed manifest BLAKE3-256 digest',
        );
        const bundleBytes = Buffer.from(packed.data.bundle_b64, 'base64');
        ctx.assert.assertEqual(bundleBytes.subarray(0, 8).toString('ascii'), 'IDBUNDLE', 'Packed archive must carry IDBUNDLE magic');
        const manifestLen = bundleBytes.readUInt32BE(10);

        // 2. Encode canonical D1 URI into uppercase QR alphanumeric form (SVG + halfblock + matrix) & decode on air-gapped peer
        const enc = await postJson(ctx, baseUrl, '/api/qr/encode', { uri: canonicalUri });
        ctx.assert.assertEqual(enc.status, 200, 'QR encode must succeed');
        ctx.assert.assertEqual(enc.data.qrForm, canonicalUri.toUpperCase(), 'QR must use uppercase alphanumeric encoding');
        ctx.assert.assertMatch(enc.data.qrForm, /^ID:\/\/ANY\/GRAPH\/V2\/OBJ\/RAW-BLAKE3-256\.[0-9A-F]{64}$/, 'QR uppercase D1 form mismatch');
        ctx.assert.assertIncludes(enc.data.svg, '<svg', 'QR SVG root required');
        ctx.assert.assertIncludes(enc.data.svg, '<path', 'QR SVG path required');
        ctx.assert.assertMatch(enc.data.halfblock, /[▀▄█]/, 'QR halfblock glyphs required');
        ctx.assert.assertZeroEscBytes(enc.data.halfblock, 'J7 QR halfblock');
        ctx.assert.assert(Array.isArray(enc.data.matrix) && enc.data.matrix.length === 37, 'QR boolean matrix required');

        const dec = await postJson(ctx, baseUrl, '/api/qr/decode', { matrix: enc.data.matrix });
        ctx.assert.assertEqual(dec.status, 200, 'Air-gapped peer QR decode must succeed');
        ctx.assert.assertEqual(dec.data.canonical, canonicalUri, 'Decoded QR URI must equal canonical lowercase D1 URI');

        // Reject capability query param & non-canonical percent-encoding
        const capUri = await postJson(ctx, baseUrl, '/api/d1/parse', { uri: `${canonicalUri}?cap=leak` });
        ctx.assert.assertEqual(capUri.status, 400, 'D1 ?cap= must return 400');
        ctx.assert.assertEqual(capUri.data.error, 'undeclared_query_parameter', 'D1 URI must forbid ?cap= parameters');
        const pctUri = await postJson(ctx, baseUrl, '/api/d1/parse', { uri: canonicalUri.replace('/obj/', '%2fobj/') });
        ctx.assert.assertEqual(pctUri.status, 400, 'D1 %2f must return 400');
        ctx.assert.assertEqual(pctUri.data.error, 'noncanonical_spelling', 'D1 URI must reject %2f spelling');

        // 3. Verify-before-merge import into isolated air-gapped peer store (confirm all 3 objects imported + dangling mention non-fatal)
        const cleanPeerStore = `j7-peer-clean-${nonce}`;
        const clean = await postJson(ctx, baseUrl, '/api/idbundle/import', {
          bundle_b64: packed.data.bundle_b64,
          peer_store_id: cleanPeerStore,
        });
        ctx.assert.assertEqual(clean.status, 200, 'Clean IDBUNDLE v1 peer import must succeed');
        ctx.assert.assertEqual(clean.data.imported_count, 3, 'All 3 newly authored objects must import');
        ctx.assert.assertEqual(clean.data.bundle_uri, canonicalUri, 'Imported bundle_uri must match QR-decoded URI');
        ctx.assert.assertEqual(clean.data.recipient_bound_grants, true, 'Recipient-bound grants default required');
        ctx.assert.assertEqual(clean.data.dangling_mentions.length, 1, 'Dangling mention must be reported non-fatally');
        ctx.assert.assertIncludes(clean.data.ignored_noncritical_tags, 0x82, 'Non-critical tag 0x82 must be ignored cleanly');

        const storeState = await getJson(ctx, baseUrl, `/api/idbundle/peer-store?peer_store_id=${encodeURIComponent(cleanPeerStore)}`);
        ctx.assert.assertEqual(storeState.data.count, 3, 'Isolated peer store must hold all 3 imported objects');
        for (const digest of packed.data.object_digests) {
          ctx.assert.assertIncludes(storeState.data.digests, digest, `Peer store missing authored object ${digest}`);
        }

        // 4. Prove 1-byte payload tamper, 1-byte sig tamper, trailing byte, and unknown critical tag 0x7e ALL import 0 objects into fresh peer store
        const tamperPeerStore = `j7-peer-tamper-${nonce}`;

        const badPayload = Buffer.from(bundleBytes);
        badPayload[badPayload.length - 1] ^= 0x01;
        const r1 = await postJson(ctx, baseUrl, '/api/idbundle/import', {
          bundle_b64: badPayload.toString('base64'),
          peer_store_id: tamperPeerStore,
        });
        ctx.assert.assertEqual(r1.status, 400, '1-byte payload tamper must return 400');
        ctx.assert.assertEqual(r1.data.error, 'digest_mismatch', 'Tampered payload must fail with digest_mismatch');
        ctx.assert.assertEqual(r1.data.imported_count, 0, 'Tampered payload must import 0 objects');

        const badSig = Buffer.from(bundleBytes);
        badSig[15 + manifestLen] ^= 0x80;
        const r2 = await postJson(ctx, baseUrl, '/api/idbundle/import', {
          bundle_b64: badSig.toString('base64'),
          peer_store_id: tamperPeerStore,
        });
        ctx.assert.assertEqual(r2.status, 400, '1-byte sig tamper must return 400');
        ctx.assert.assertEqual(r2.data.error, 'bad_signature', 'Tampered signature must fail with bad_signature');
        ctx.assert.assertEqual(r2.data.imported_count, 0, 'Tampered signature must import 0 objects');

        const badTrail = Buffer.concat([bundleBytes, Buffer.from([0x2a])]);
        const r3 = await postJson(ctx, baseUrl, '/api/idbundle/import', {
          bundle_b64: badTrail.toString('base64'),
          peer_store_id: tamperPeerStore,
        });
        ctx.assert.assertEqual(r3.status, 400, 'Trailing byte must return 400');
        ctx.assert.assertEqual(r3.data.error, 'trailing_bytes', 'Trailing byte must fail with trailing_bytes');
        ctx.assert.assertEqual(r3.data.imported_count, 0, 'Trailing byte must import 0 objects');

        const critPacked = await postJson(ctx, baseUrl, '/api/idbundle/pack', {
          creator_identity: 'did:id:alice',
          objects: [{ kind: 1, payload_json: noteObj }],
          extra_tlvs: [{ tag: 0x7e, value_utf8: 'unknown-critical' }],
        });
        ctx.assert.assertEqual(critPacked.status, 200, 'Packing test bundle with unknown critical tag 0x7e must succeed');
        const r4 = await postJson(ctx, baseUrl, '/api/idbundle/import', {
          bundle_b64: critPacked.data.bundle_b64,
          peer_store_id: tamperPeerStore,
        });
        ctx.assert.assertEqual(r4.status, 400, 'Unknown critical tag 0x7e must return 400');
        ctx.assert.assertEqual(r4.data.error, 'unknown_critical_tag', 'Unknown critical tag 0x7e must fail with unknown_critical_tag');
        ctx.assert.assertEqual(r4.data.imported_count, 0, 'Unknown critical tag must import 0 objects');

        const tamperStoreState = await getJson(ctx, baseUrl, `/api/idbundle/peer-store?peer_store_id=${encodeURIComponent(tamperPeerStore)}`);
        ctx.assert.assertEqual(tamperStoreState.data.count, 0, 'Tampered/rejected bundles MUST commit 0 objects into isolated peer store');
      },
    },

    // J8
    {
      id: 't4.journey_08_multi_protocol_browsing_and_serving',
      tier: 4,
      suite: 'protocols',
      features: [42, 43, 44, 45, 46, 47, 60, 63],
      edgeCases: ['EC-1', 'EC-13', 'EC-14'],
      title: 'J8: Multi-protocol serve & browse across HTML, Gopher TCP, Gemini TLS+TOFU, Telnet NAWS/#13929 Q4, SSH KEXINIT/ID_DISPLAY & Multi-Transport',
      tags: ['tier4', 'journey', 'protocols', 'gopher', 'gemini', 'telnet', 'ssh'],
      async run(ctx) {
        const baseUrl = resolveHttpBase(ctx);
        const gopher = resolveProtocolEndpoint(ctx, 'e2eGopher', 'gopher', 'Gopher endpoint');
        const gemini = resolveProtocolEndpoint(ctx, 'e2eGemini', 'gemini', 'Gemini endpoint');
        const telnet = resolveProtocolEndpoint(ctx, 'e2eTelnet', 'telnet', 'Telnet endpoint');
        const ssh = resolveProtocolEndpoint(ctx, 'e2eSsh', 'ssh', 'SSH endpoint');
        const termCmd = resolveStdioCommand(ctx, 'e2e_web_as_terminal', 'ID_DISPLAY terminal CLI');

        // 1. HTML Viewer (zero-WASM semantic HTML + genuine javascript: URI neutralization)
        const htmlViewer = await ctx.probes.http.httpRequest(
          `${baseUrl}/native/html-viewer?url=${encodeURIComponent('javascript:alert(1)')}`,
          { timeoutMs: 5000 },
        );
        ctx.assert.assertEqual(htmlViewer.status, 200, 'HTML viewer must return 200');
        ctx.probes.http.assertZeroWasmSemanticHtml(htmlViewer.bytes, { allowEmbedSlot: false });
        ctx.assert.assertNotMatch(htmlViewer.text, /href\s*=\s*["']?\s*javascript:/i, 'HTML viewer MUST neutralize javascript: hrefs');
        ctx.assert.assertNotMatch(htmlViewer.text, /javascript:/i, 'HTML viewer MUST strip raw javascript: URI scheme');
        ctx.assert.assertIncludes(htmlViewer.text, 'neutralized_urls=1', 'HTML viewer guest must report neutralized_urls=1');
        ctx.assert.assertIncludes(htmlViewer.text, '(blocked)', 'Submitted javascript: URL must be neutralized as (blocked)');

        const htmlSafe = await ctx.probes.http.httpRequest(
          `${baseUrl}/native/html-viewer?url=${encodeURIComponent('https://example.invalid/doc')}`,
          { timeoutMs: 5000 },
        );
        ctx.assert.assertEqual(htmlSafe.status, 200, 'HTML viewer with safe URL must return 200');
        ctx.assert.assertIncludes(htmlSafe.text, 'href="https://example.invalid/doc"', 'Safe https: URL must be preserved');

        // 2. Gopher TCP RFC 1436 menu (i/0/1/7/h), search & dot-unstuffing
        const gMenu = await ctx.probes.gopher.fetchGopher({ host: gopher.host, port: gopher.port, selector: '' });
        ctx.assert.assert(gMenu.ok && gMenu.menu?.ok && !gMenu.hasAnsiEscape, 'Gopher menu RFC 1436 compliant');
        for (const t of ['i', '0', '1', '7', 'h']) {
          ctx.assert.assert(gMenu.menu.typesSet.has(t), `Gopher menu missing type '${t}'`);
        }
        const gSearch = await ctx.probes.gopher.fetchGopher({ host: gopher.host, port: gopher.port, selector: '/search', query: 'journey' });
        ctx.assert.assert(gSearch.ok && gSearch.menu?.ok && gSearch.rawText.includes('journey'), 'Gopher type-7 search failed');

        // 3. Gemini TLS + TOFU across status classes 10/11/20/30/40/51/60 + loop cap + cert-swap
        const tofu = new Map();
        const g20 = await ctx.probes.gemini.fetchGemini({ host: gemini.host, port: gemini.port, url: `gemini://${gemini.host}:${gemini.port}/`, tofuStore: tofu });
        ctx.assert.assert(g20.ok && g20.status === 20 && !g20.hasAnsiEscape, 'Gemini 20 text/gemini failed');
        for (const [p, expectedStatus] of [['/input', 10], ['/secret', 11], ['/temp-fail', 40], ['/missing', 51], ['/cert-required', 60]]) {
          const r = await ctx.probes.gemini.fetchGemini({ host: gemini.host, port: gemini.port, url: `gemini://${gemini.host}:${gemini.port}${p}`, tofuStore: tofu });
          ctx.assert.assertEqual(r.status, expectedStatus, `Gemini ${p} expected status ${expectedStatus}`);
        }
        const gLoop = await ctx.probes.gemini.fetchGemini({ host: gemini.host, port: gemini.port, url: `gemini://${gemini.host}:${gemini.port}/loop`, tofuStore: tofu, followRedirects: true, maxRedirects: 5 });
        ctx.assert.assertEqual(gLoop.error, 'too_many_redirects', 'Gemini loop cap required');
        const altGem = ctx.targets?.e2eSuite?.geminiAlt;
        ctx.assert.assert(Boolean(altGem?.port), 'Alternate Gemini cert endpoint required');
        tofu.set(`${altGem.host}:${altGem.port}`, g20.fingerprint);
        const gSwap = await ctx.probes.gemini.fetchGemini({ host: altGem.host, port: altGem.port, url: `gemini://${altGem.host}:${altGem.port}/`, tofuStore: tofu });
        ctx.assert.assertEqual(gSwap.error, 'tofu_mismatch', 'Gemini cert swap must return tofu_mismatch');

        // 4. Telnet RFC 854/1073/1091 loopback (NAWS + TTYPE) + #13929 Q4 non-loopback refusal
        const tel = await ctx.probes.telnet.connectTelnet({
          host: telnet.host,
          port: telnet.port,
          cols: 100,
          rows: 32,
          termType: 'xterm-256color',
          inputs: ['hello'],
          timeoutMs: 5000,
        });
        ctx.assert.assert(tel.ok && tel.nawsSent && !tel.hasAnsiEscape, 'Telnet loopback session must succeed');
        ctx.assert.assertIncludes(tel.text, 'NAWS=100x32', 'Telnet NAWS negotiation required');
        ctx.assert.assertIncludes(tel.text, 'TTYPE=xterm-256color', 'Telnet TTYPE negotiation required');
        const telBlock = await ctx.probes.telnet.connectTelnet({ host: '203.0.113.5', port: 23, inputs: ['hi'], timeoutMs: 2000 });
        ctx.assert.assertEqual(telBlock.error, 'plaintext_gate_refused', '#13929 Q4 must refuse non-loopback plaintext Telnet');

        // 5. SSH RFC 4253 banner+KEXINIT + ID_DISPLAY=text 0-ESC + invalid ID_DISPLAY=bogus rejection
        const sshProbe = await ctx.probes.ssh.probeSshBanner({ host: ssh.host, port: ssh.port, sendClientBanner: true, timeoutMs: 3000 });
        ctx.assert.assert(sshProbe.ok && sshProbe.kexInitSeen, 'SSH banner + KEXINIT required');
        const textCli = await ctx.probes.stdio.runStdioSession({ ...termCmd, env: { ID_DISPLAY: 'text' }, lines: ['open /sample', 'quit'], timeoutMs: 5000 });
        ctx.probes.stdio.assertCleanLineProtocol(textCli, { minLines: 4, label: 'J8 ID_DISPLAY=text' });
        const bogusCli = await ctx.probes.stdio.runStdioSession({ ...termCmd, env: { ID_DISPLAY: 'bogus' }, lines: [], timeoutMs: 5000 });
        ctx.assert.assertNotEqual(bogusCli.exitCode, 0, 'J8 ID_DISPLAY=bogus must exit non-zero');
        ctx.assert.assertEqual(
          bogusCli.stderr || bogusCli.stdout,
          'world: ID_DISPLAY must be one of: auto, alternate, primary, text\r\n',
          'J8 ID_DISPLAY=bogus must emit exact refusal message',
        );

        // 6. Multi-Transport positive asymmetric delivery, downgrade rejection & receipt-time revocation
        const j8Nonce = crypto.randomUUID();
        const asymReplyRoute = 'gemini://127.0.0.1/reply/j8';
        const asymEnv = await postJson(ctx, baseUrl, '/api/transport/dispatch', {
          send_adapter: 'gopher',
          recv_adapter: 'gemini',
          reply_route: asymReplyRoute,
          action: 'read',
          authenticated_sender: 'did:id:alice',
          cap_token: `cap-j8-asym-${j8Nonce}`,
        });
        ctx.assert.assertEqual(asymEnv.status, 200, 'J8 asymmetric gopher->gemini dispatch must return 200');
        const asymRecv = await postJson(ctx, baseUrl, '/api/transport/receive', { envelope_id: asymEnv.data.envelope.id });
        ctx.assert.assertEqual(asymRecv.status, 200, 'J8 asymmetric delivery receive must return 200');
        ctx.assert.assertEqual(asymRecv.data.routed_to, asymReplyRoute, 'J8 asymmetric response must follow reply_route');

        const dow = await postJson(ctx, baseUrl, '/api/transport/dispatch', { send_adapter: 'gopher-read-relay', action: 'write', authenticated_sender: 'alice' });
        ctx.assert.assertEqual(dow.status, 403, 'Write on read-only carrier must be refused');
        const revToken = `cap-j8-rev-${j8Nonce}`;
        const env = await postJson(ctx, baseUrl, '/api/transport/dispatch', {
          send_adapter: 'gemini-tls', recv_adapter: 'ssh-stream', reply_route: 'ssh://127.0.0.1/j8', action: 'read', authenticated_sender: 'alice', cap_token: revToken,
        });
        ctx.assert.assertEqual(env.status, 200, 'Initial dispatch before revocation must return 200');
        await postJson(ctx, baseUrl, '/api/transport/revoke', { cap_token: revToken });
        const recRev = await postJson(ctx, baseUrl, '/api/transport/receive', { envelope_id: env.data.envelope.id });
        ctx.assert.assertEqual(recRev.status, 403, 'Revoked token must fail at receipt time with 403');
        ctx.assert.assertEqual(recRev.data.error, 'capability_revoked_at_receipt', 'Receipt-time revocation required');
      },
    },

    // J9
    {
      id: 't4.journey_09_bidirectional_web_terminal_compat',
      tier: 4,
      suite: 'platforms',
      features: [55, 58, 59, 61, 62, 63, 65],
      edgeCases: ['EC-1', 'EC-2', 'EC-13'],
      title: 'J9: Single app across Native Zero-WASM HTML, WASM-in-HTML <noscript>, Terminal-as-Web Chrome CDP renderer.mjs, Web-as-Terminal [1]..[9], and /compat gateways',
      tags: ['tier4', 'journey', 'platforms', 'compat', 'cdp', 'stdio'],
      async run(ctx) {
        const baseUrl = resolveHttpBase(ctx);
        const rendererPath = ctx.targets?.rendererPath;
        ctx.assert.assertFileExists(rendererPath, 'renderer.mjs');
        const termCmd = resolveStdioCommand(ctx, 'e2e_web_as_terminal', 'Web-as-Terminal stdio CLI');
        const appId = ['e2e-journey-game', 'sheets', 'phpbb', 'docs-viewer']
          .find((id) => ctx.targets?.apps?.[id]?.webWasm) ?? 'e2e-journey-game';

        // 1. Native Zero-WASM HTML + JS-free POST
        const natGet = await ctx.probes.http.httpRequest(`${baseUrl}/native/${appId}`, { timeoutMs: 5000 });
        ctx.assert.assertEqual(natGet.status, 200, 'Native GET must return 200');
        ctx.probes.http.assertZeroWasmSemanticHtml(natGet.bytes, { allowEmbedSlot: false });
        if (appId === 'sheets') {
          const natPost = await ctx.probes.http.httpRequest(`${baseUrl}/native/${appId}`, {
            method: 'POST',
            headers: { 'content-type': 'application/x-www-form-urlencoded' },
            body: 'input=SET+A1+25',
            timeoutMs: 5000,
          });
          ctx.assert.assertEqual(natPost.status, 200, 'Native sheets POST must return 200');
          ctx.probes.http.assertZeroWasmSemanticHtml(natPost.bytes, { allowEmbedSlot: false });
          ctx.assert.assertIncludes(natPost.text, 'SET_OK A1=25', 'Wasmtime sheets must apply SET A1 25');
          ctx.assert.assertIncludes(natPost.text, '<td>75</td>', 'Wasmtime sheets must recompute B1=75');
          ctx.assert.assertIncludes(natPost.text, '<td>112.5</td>', 'Wasmtime sheets must recompute B2=112.5');
        } else {
          const natPost = await ctx.probes.http.httpRequest(`${baseUrl}/native/${appId}`, {
            method: 'POST',
            headers: { 'content-type': 'application/x-www-form-urlencoded' },
            body: 'move=d2d4',
            timeoutMs: 5000,
          });
          ctx.assert.assertIncludes(natPost.text, 'move=d2d4', 'JS-free POST must work');
        }

        // 2. WASM-in-HTML <roc-wasm-app> + <noscript> + zero-import WASM binary check
        const emb = await ctx.probes.http.httpRequest(`${baseUrl}/embed/${appId}`, { timeoutMs: 5000 });
        const embInfo = ctx.probes.http.assertWasmInHtmlEmbed(emb.text, appId);
        const embSrcMatch = /\bsrc=(?:"([^"]+)"|'([^']+)'|([^\s>]+))/i.exec(String(embInfo.embedElement || ''));
        const embWasmSrc = embSrcMatch?.[1] ?? embSrcMatch?.[2] ?? embSrcMatch?.[3] ?? null;
        ctx.assert.assert(typeof embWasmSrc === 'string' && embWasmSrc.endsWith('.wasm'), 'Embed element must reference .wasm src');
        const wasmResp = await ctx.probes.http.httpRequest(`${baseUrl}${embWasmSrc}`, { timeoutMs: 5000 });
        const z = await ctx.probes.wasm.checkZeroImports(wasmResp.bytes);
        ctx.assert.assert(z.ok && z.importCount === 0, 'Embedded WASM must have zero imports');

        // 3. Terminal-as-Web compat via real headless Chrome CDP renderer.mjs check ("length" & "len")
        const rr = await ctx.probes.dom.verifyRendererScreenSpans(
          rendererPath,
          {
            kind: 'screen',
            version: 1,
            width: 14,
            height: 2,
            rows: ['Canon length  ', 'Legacy len    '],
            styles: [
              [{ x: 0, length: 5, fg: 196, bg: 21, bold: true }],
              [{ x: 0, len: 6, fg: 46, bg: 0, bold: false }],
            ],
          },
          { timeoutMs: 15000 },
        );
        ctx.assert.assert(rr.ok && rr.spanCount === 2, 'Terminal-as-Web renderer.mjs must render both "length" and "len" spans');

        // 4. Web-as-Terminal numbered links [1]..[N] with 0 ESC in ID_DISPLAY=text + invalid ID_DISPLAY refusal
        const wat = await ctx.probes.stdio.runStdioSession({
          ...termCmd,
          env: { ID_DISPLAY: 'text' },
          lines: ['open /sample', 'follow 2', 'quit'],
          timeoutMs: 5000,
        });
        ctx.probes.stdio.assertCleanLineProtocol(wat, { minLines: 4, label: 'J9 Web-as-Terminal' });
        ctx.assert.assertIncludes(wat.stdout, 'NAVIGATED: /apps/graph-explorer', 'Following [2] must navigate cleanly');
        const badDisp = await ctx.probes.stdio.runStdioSession({
          ...termCmd,
          env: { ID_DISPLAY: 'bogus' },
          lines: [],
          timeoutMs: 5000,
        });
        ctx.assert.assertNotEqual(badDisp.exitCode, 0, 'J9 ID_DISPLAY=bogus must exit non-zero');
        ctx.assert.assertEqual(
          badDisp.stderr || badDisp.stdout,
          'world: ID_DISPLAY must be one of: auto, alternate, primary, text\r\n',
          'J9 ID_DISPLAY=bogus must emit exact refusal message',
        );

        // 5. /compat/gopher/* and /compat/gemini/* gateways + 404 fail-closed on unknown apps
        const compatApp = ctx.targets?.apps?.['docs-viewer'] ? 'docs-viewer' : 'demo';
        for (const r of [`/compat/gopher/${compatApp}/next`, `/compat/gemini/${compatApp}/next`]) {
          const gw = await ctx.probes.http.httpRequest(`${baseUrl}${r}`, { timeoutMs: 5000 });
          ctx.assert.assertEqual(gw.status, 200, `${r} must return 200`);
          ctx.probes.http.assertZeroWasmSemanticHtml(gw.bytes, { allowEmbedSlot: false });
          if (compatApp === 'docs-viewer') {
            ctx.assert.assertIncludes(gw.text, 'Portable Document Export', `${r} must execute docs-viewer.wasm "next" transition`);
          }
        }
        const missingNative = await ctx.probes.http.httpRequest(`${baseUrl}/native/nonexistent-app-v36`, { timeoutMs: 5000 });
        ctx.assert.assertEqual(missingNative.status, 404, 'Unknown app on /native/* must fail closed with 404');
      },
    },

    // J10
    {
      id: 't4.journey_10_composable_id_layout_dual_mode',
      tier: 4,
      suite: 'layout',
      features: [50, 51, 54, 23, 38, 68],
      edgeCases: ['EC-3', 'EC-4'],
      title: 'J10: Composable id-layout dual-mode Obsidian & File Explorer (standalone full window vs embedded 2m3/quarters) + Tier 0->1->2->3 escalation & live revocation',
      tags: ['tier4', 'journey', 'layout', 'dual-mode', 'introspection'],
      async run(ctx) {
        const baseUrl = resolveHttpBase(ctx);
        const obsWasm = resolveFirstWasm(ctx, ['e2e-journey-obsidian', 'obsidian', 'e2e-journey-layout'], 'web');
        const sess = await ctx.probes.wasm.WasmAppSession.open(obsWasm, { prefix: 'web', seed: 2n });

        // 1. Standalone full window (1440x900) for BOTH Obsidian (3-pane multi_side_panel) & File Explorer (2-pane side_panel)
        ctx.assert.assert(sess.layout(1440, 900).length > 0, 'Standalone Obsidian WASM layout(1440,900) required');
        const fullVp = { x: 0, y: 0, w: 1440, h: 900 };
        const obsStandalone = await postJson(ctx, baseUrl, '/api/layout/solve', {
          preset: 'multi_side_panel',
          viewport: fullVp,
        });
        ctx.assert.assertEqual(obsStandalone.data.rects.length, 3, 'Standalone Obsidian 3-pane layout must solve 3 rects');
        assertNonOverlappingIntegerRects(ctx, obsStandalone.data.rects, fullVp, 'J10-obs-standalone');

        const feStandalone = await postJson(ctx, baseUrl, '/api/layout/solve', {
          preset: 'side_panel',
          viewport: fullVp,
        });
        ctx.assert.assertEqual(feStandalone.data.rects.length, 2, 'Standalone File Explorer 2-pane layout must solve 2 rects');
        assertNonOverlappingIntegerRects(ctx, feStandalone.data.rects, fullVp, 'J10-fe-standalone');

        // 2. Embedded inside outer 2m3 and quarters layouts — BOTH Obsidian & File Explorer adapt cleanly to inner slots + Embed purity (EC-3)
        for (const outerPreset of ['2m3', 'quarters']) {
          const outer = await postJson(ctx, baseUrl, '/api/layout/solve', {
            preset: outerPreset,
            viewport: { x: 0, y: 0, w: 1200, h: 800 },
          });
          assertNonOverlappingIntegerRects(ctx, outer.data.rects, { x: 0, y: 0, w: 1200, h: 800 }, `J10-outer-${outerPreset}`);
          const obsSlot = outer.data.rects[0];
          const feSlot = outer.data.rects[1];
          const obsInner = await postJson(ctx, baseUrl, '/api/layout/solve', {
            preset: 'multi_side_panel',
            viewport: obsSlot,
          });
          ctx.assert.assertEqual(obsInner.data.rects.length, 3, `Embedded Obsidian in ${outerPreset} must keep 3 internal panes`);
          assertNonOverlappingIntegerRects(ctx, obsInner.data.rects, obsSlot, `J10-obs-inner-${outerPreset}`);
          ctx.assert.assert(obsSlot.w < fullVp.w, `Embedded Obsidian slot width (${obsSlot.w}) must adapt below standalone (${fullVp.w})`);

          const feInner = await postJson(ctx, baseUrl, '/api/layout/solve', {
            preset: 'side_panel',
            viewport: feSlot,
          });
          ctx.assert.assertEqual(feInner.data.rects.length, 2, `Embedded File Explorer in ${outerPreset} must keep 2 internal panes`);
          assertNonOverlappingIntegerRects(ctx, feInner.data.rects, feSlot, `J10-fe-inner-${outerPreset}`);
          ctx.assert.assert(feSlot.w < fullVp.w, `Embedded File Explorer slot width (${feSlot.w}) must adapt below standalone (${fullVp.w})`);
        }

        // Embed containment purity when hosting Obsidian + File Explorer inside pure outer user layout (EC-3)
        const embedComp = await postJson(ctx, baseUrl, '/api/caps/compose', {
          mode: 'embed',
          parent: { id: 'user-layout', capabilities: ['layout.self', 'embed.slot'] },
          child: { id: 'obsidian+file-explorer', capabilities: ['layout.self', 'graph.read', 'client.file.read'] },
        });
        ctx.assert.assertEqual(embedComp.status, 200, 'J10 Embed compose must succeed');
        ctx.assert.assertEqual(embedComp.data.parent_effective?.is_pure, true, 'J10 outer layout must remain Pure when embedding Obsidian & File Explorer');
        ctx.assert.assertEqual(embedComp.data.child_effective?.is_pure, false, 'J10 embedded child apps retain Impure capabilities');
        ctx.assert.assertEqual(embedComp.data.unified, null, 'J10 Embed must not unify capability sets');
        ctx.assert.assertEqual(embedComp.data.allow_direct_ipc, false, 'J10 Embed must forbid direct IPC');
        const embedIpc = await postJson(ctx, baseUrl, '/api/caps/cross-boundary-call', {
          mode: 'embed',
          from: 'obsidian',
          to: 'file-explorer',
        });
        ctx.assert.assertEqual(embedIpc.status, 403, 'J10 direct cross-slot IPC must fail with 403');
        ctx.assert.assertEqual(embedIpc.data.code, 'isolation_boundary_violation', 'J10 Embed must emit isolation_boundary_violation');

        // 3. Register real host sessions before Tier 0 -> Tier 1 -> Tier 2 -> Tier 3 escalation & revocation (EC-4)
        const j10Nonce = crypto.randomUUID().slice(0, 8);
        for (const sessSpec of [
          { session_id: `j10-obs-${j10Nonce}`, app_id: 'obsidian', slot_id: 'obsidian-slot', page_id: 'workspace', status: 'foreground', x: 0, y: 0, width: 600, height: 400, focused: true },
          { session_id: `j10-fe-${j10Nonce}`, app_id: 'file-explorer', slot_id: `j10-fe-slot-${j10Nonce}`, page_id: 'workspace', status: 'foreground', x: 600, y: 0, width: 600, height: 400, focused: false },
          { session_id: `j10-chess-${j10Nonce}`, app_id: 'chess', slot_id: `j10-chess-slot-${j10Nonce}`, page_id: 'games', status: 'foreground', x: 0, y: 0, width: 720, height: 720, focused: false },
          { session_id: `j10-irc-${j10Nonce}`, app_id: 'irc', slot_id: `j10-irc-slot-${j10Nonce}`, page_id: 'workspace', status: 'background', escalated: true },
        ]) {
          const reg = await postJson(ctx, baseUrl, '/api/sessions', sessSpec);
          ctx.assert.assertEqual(reg.status, 201, `J10 register host session ${sessSpec.session_id}`);
        }

        const t0 = await postJson(ctx, baseUrl, '/api/layout/introspect', {
          tier: 0,
          grants: [],
          slot_id: 'obsidian-slot',
          own_rect: { x: 0, y: 0, w: 600, h: 400 },
        });
        ctx.assert.assertEqual(t0.status, 200, 'Tier 0 always allowed');
        ctx.assert.assertDeepEqual(t0.data.own_rect, { x: 0, y: 0, w: 600, h: 400 }, 'Tier 0 must return exact own_rect');
        ctx.assert.assertEqual(t0.data.slots, undefined, 'Tier 0 must not leak sibling slots');
        ctx.assert.assertEqual(t0.data.pages, undefined, 'Tier 0 must not leak workspace pages');
        ctx.assert.assertEqual(t0.data.background_sessions, undefined, 'Tier 0 must not leak background sessions');

        const t1Deny = await postJson(ctx, baseUrl, '/api/layout/introspect', { tier: 1, grants: [] });
        ctx.assert.assertEqual(t1Deny.status, 403, 'Tier 1 without grant must be denied');
        ctx.assert.assertEqual(t1Deny.data.slots, undefined, 'Denied Tier 1 must leak zero slots');
        const t1 = await postJson(ctx, baseUrl, '/api/layout/introspect', { tier: 1, grants: ['layout.inspect.page'], requester: `j10-obs-${j10Nonce}` });
        ctx.assert.assertEqual(t1.status, 200, 'Tier 1 granted succeeds');
        ctx.assert.assert(Array.isArray(t1.data.slots) && t1.data.slots.length >= 2, 'Tier 1 must return current page slots');
        for (const s of t1.data.slots) {
          ctx.assert.assert(typeof s.slot_id === 'string' && typeof s.app_id === 'string', 'Tier 1 slot requires slot_id & app_id');
          ctx.assert.assert(Number.isInteger(s.width) && Number.isInteger(s.height), 'Tier 1 slot requires integer dimensions');
          ctx.assert.assertEqual(s.dom, undefined, 'Tier 1 must NEVER expose sibling private DOM');
          ctx.assert.assertEqual(s.memory, undefined, 'Tier 1 must NEVER expose sibling private memory');
        }
        ctx.assert.assertEqual(t1.data.pages, undefined, 'Tier 1 must not leak Tier 2 pages');
        ctx.assert.assertEqual(t1.data.background_sessions, undefined, 'Tier 1 must not leak Tier 3 sessions');

        const t2Deny = await postJson(ctx, baseUrl, '/api/layout/introspect', { tier: 2, grants: ['layout.inspect.page'] });
        ctx.assert.assertEqual(t2Deny.status, 403, 'Tier 2 without layout.inspect.pages must be denied');
        ctx.assert.assertEqual(t2Deny.data.pages, undefined, 'Denied Tier 2 must leak zero pages');
        const t2 = await postJson(ctx, baseUrl, '/api/layout/introspect', { tier: 2, grants: ['layout.inspect.pages'] });
        ctx.assert.assertEqual(t2.status, 200, 'Tier 2 granted succeeds');
        ctx.assert.assert(Array.isArray(t2.data.pages) && t2.data.pages.length >= 2, 'Tier 2 must return workspace pages');
        for (const p of t2.data.pages) {
          ctx.assert.assert(typeof p.page_id === 'string' && typeof p.preset === 'string' && Number.isInteger(p.slot_count), 'Tier 2 page payload fields required');
        }
        ctx.assert.assertEqual(t2.data.background_sessions, undefined, 'Tier 2 must not leak Tier 3 background sessions');

        const t3Wild = await postJson(ctx, baseUrl, '/api/layout/introspect', { tier: 3, grants: ['*'] });
        ctx.assert.assertEqual(t3Wild.status, 403, 'Tier 3 MUST reject wildcard *');
        ctx.assert.assertEqual(t3Wild.data.cap_denied, true, 'Tier 3 wildcard rejection must set cap_denied');
        ctx.assert.assertEqual(t3Wild.data.background_sessions, undefined, 'Tier 3 wildcard rejection must leak zero sessions');

        const t3Explicit = await postJson(ctx, baseUrl, '/api/layout/introspect', { tier: 3, grants: ['layout.inspect.background'] });
        ctx.assert.assertEqual(t3Explicit.status, 200, 'Tier 3 explicit grant succeeds');
        ctx.assert.assert(Array.isArray(t3Explicit.data.background_sessions) && t3Explicit.data.background_sessions.length >= 1, 'Tier 3 must return background_sessions');
        for (const bs of t3Explicit.data.background_sessions) {
          ctx.assert.assert(typeof bs.session_id === 'string' && typeof bs.app_id === 'string' && typeof bs.state === 'string', 'Tier 3 session_id/app_id/state required');
          ctx.assert.assert(Number.isInteger(bs.unread_count), 'Tier 3 unread_count integer required');
          ctx.assert.assertEqual(bs.dom, undefined, 'Tier 3 must NEVER expose sibling private DOM');
          ctx.assert.assertEqual(bs.memory, undefined, 'Tier 3 must NEVER expose sibling private memory');
        }

        const t3Rev = await postJson(ctx, baseUrl, '/api/layout/introspect', { tier: 3, grants: [] });
        ctx.assert.assertEqual(t3Rev.status, 403, 'Revocation immediately drops back to Tier 0');
        ctx.assert.assertEqual(t3Rev.data.background_sessions, undefined, 'Revoked Tier 3 must leak zero background_sessions');
        ctx.assert.assertEqual(t3Rev.data.slots, undefined, 'Revoked Tier 3 must leak zero slots');
        ctx.assert.assertEqual(t3Rev.data.pages, undefined, 'Revoked Tier 3 must leak zero pages');
      },
    },

    // J11
    {
      id: 't4.journey_11_permissions_lifecycle_security_gate',
      tier: 4,
      suite: 'permissions',
      features: [64, 66, 67, 68, 69, 70],
      edgeCases: ['EC-3', 'EC-4', 'EC-10', 'EC-16'],
      title: 'J11: End-to-end permissions & security lifecycle — library_gate -> Integrate vs Embed -> Tier 0-3 Introspection -> Play Store CapNotice -> Two-Key Client Gate -> CLASS_UNKNOWN fail-closed',
      tags: ['tier4', 'journey', 'permissions', 'security'],
      async run(ctx) {
        const baseUrl = resolveHttpBase(ctx);

        // 1. Compile-time library_gate exhaustive refusal
        const gate = await postJson(ctx, baseUrl, '/api/caps/library-gate', {
          platform_surface: ['layout.self', 'http.fetch'],
          world_requested: ['layout.self'],
          transitive_reqs: ['http.fetch', 'exec.python', 'unregistered.cap.x'],
        });
        ctx.assert.assertEqual(gate.status, 400, 'library_gate must reject missing requirements');
        ctx.assert.assertEqual(gate.data.code, 'import_requirement_unmet', 'Expected import_requirement_unmet');
        ctx.assert.assertEqual(gate.data.excess.length, 3, 'All 3 excess requirements must be reported exhaustively');

        // 2. Integrate taints composite vs Embed preserves Pure + isolation_boundary_violation
        const integrated = await postJson(ctx, baseUrl, '/api/caps/compose', {
          mode: 'integrate',
          parent: { id: 'host', capabilities: ['layout.self'] },
          child: { id: 'lib', capabilities: ['http.fetch'] },
        });
        ctx.assert.assertEqual(integrated.data.parent_effective?.is_pure, false, 'Integrate must taint host Impure');
        const embedded = await postJson(ctx, baseUrl, '/api/caps/compose', {
          mode: 'embed',
          parent: { id: 'host', capabilities: ['layout.self'] },
          child: { id: 'lib', capabilities: ['http.fetch'] },
        });
        ctx.assert.assertEqual(embedded.data.parent_effective?.is_pure, true, 'Embed must preserve host Purity');
        const call = await postJson(ctx, baseUrl, '/api/caps/cross-boundary-call', { mode: 'embed' });
        ctx.assert.assertEqual(call.data.code, 'isolation_boundary_violation', 'Embed must enforce isolation_boundary_violation');

        // 3. Register real multi-page + background host sessions before Tier 0->1->2->3 Layout Introspection (Feature 68, EC-4)
        const j11Nonce = crypto.randomUUID().slice(0, 8);
        for (const sessSpec of [
          { session_id: `j11-obs-${j11Nonce}`, app_id: 'obsidian', slot_id: `j11-obs-slot-${j11Nonce}`, page_id: 'workspace', status: 'foreground', x: 0, y: 0, width: 800, height: 600, focused: true },
          { session_id: `j11-fe-${j11Nonce}`, app_id: 'file-explorer', slot_id: `j11-fe-slot-${j11Nonce}`, page_id: 'workspace', status: 'foreground', x: 800, y: 0, width: 480, height: 600, focused: false },
          { session_id: `j11-chess-${j11Nonce}`, app_id: 'chess', slot_id: `j11-chess-slot-${j11Nonce}`, page_id: 'games', status: 'foreground', x: 0, y: 0, width: 720, height: 720, focused: false },
          { session_id: `j11-irc-${j11Nonce}`, app_id: 'irc', slot_id: `j11-irc-slot-${j11Nonce}`, page_id: 'workspace', status: 'background', escalated: true },
        ]) {
          const reg = await postJson(ctx, baseUrl, '/api/sessions', sessSpec);
          ctx.assert.assertEqual(reg.status, 201, `J11 register host session ${sessSpec.session_id}`);
        }

        const t0 = await postJson(ctx, baseUrl, '/api/layout/introspect', { tier: 0, grants: [], requester: `j11-obs-${j11Nonce}` });
        ctx.assert.assertEqual(t0.status, 200, 'J11 Tier 0 layout.self must always succeed');
        const t1Deny = await postJson(ctx, baseUrl, '/api/layout/introspect', { tier: 1, grants: [] });
        ctx.assert.assertEqual(t1Deny.status, 403, 'J11 ungranted Tier 1 must be denied');
        const t1Ok = await postJson(ctx, baseUrl, '/api/layout/introspect', { tier: 1, grants: ['layout.inspect.page'], requester: `j11-obs-${j11Nonce}` });
        ctx.assert.assertEqual(t1Ok.status, 200, 'J11 granted Tier 1 must succeed');
        ctx.assert.assert(Array.isArray(t1Ok.data.slots) && t1Ok.data.slots.length >= 2, 'J11 Tier 1 must return slots');
        const t2Ok = await postJson(ctx, baseUrl, '/api/layout/introspect', { tier: 2, grants: ['layout.inspect.pages'] });
        ctx.assert.assertEqual(t2Ok.status, 200, 'J11 granted Tier 2 must succeed');
        ctx.assert.assert(Array.isArray(t2Ok.data.pages) && t2Ok.data.pages.length >= 2, 'J11 Tier 2 must return pages');
        const t3Wild = await postJson(ctx, baseUrl, '/api/layout/introspect', { tier: 3, grants: ['*'] });
        ctx.assert.assertEqual(t3Wild.status, 403, 'J11 Tier 3 MUST exclude wildcard *');
        ctx.assert.assertEqual(t3Wild.data.background_sessions, undefined, 'J11 denied Tier 3 must leak zero sessions');
        const t3Ok = await postJson(ctx, baseUrl, '/api/layout/introspect', { tier: 3, grants: ['layout.inspect.background'] });
        ctx.assert.assertEqual(t3Ok.status, 200, 'J11 explicit Tier 3 grant must succeed');
        ctx.assert.assert(Array.isArray(t3Ok.data.background_sessions) && t3Ok.data.background_sessions.length >= 1, 'J11 Tier 3 must return background sessions');
        const t3Rev = await postJson(ctx, baseUrl, '/api/layout/introspect', { tier: 3, grants: [] });
        ctx.assert.assertEqual(t3Rev.status, 403, 'J11 revoked Tier 3 must immediately deny');

        // 4. Play Store-style CapNotice delta-only client/server separation + honesty line
        const notice = await postJson(ctx, baseUrl, '/api/caps/notice', {
          baseline: ['layout.self'],
          requested: ['layout.self', 'http.fetch', 'client.file.read', 'client.notify'],
          policy: 'grant-on-use',
        });
        ctx.assert.assertEqual(notice.data.default_choice, null, 'CapNotice must have no default choice');
        ctx.assert.assertEqual(notice.data.client_side.length, 2, 'Client-side caps grouped separately');
        ctx.assert.assertEqual(notice.data.server_side.length, 1, 'Server-side caps grouped separately');
        ctx.assert.assertEqual(
          notice.data.honesty_line,
          'This world may ask for more while you are connected; those requests are decided as they happen, not by this notice.',
          'Exact honesty line required',
        );

        // 5. Two-Key Client Gate grant/revoke + provider registry proof
        const catalog = await getJson(ctx, baseUrl, '/api/caps/client-catalog');
        ctx.assert.assertDeepEqual(catalog.data.entries, ['client.file.read', 'client.notify'], 'Exact 2-entry client catalog required');
        const denyNoOptIn = await postJson(ctx, baseUrl, '/api/caps/two-key-check', {
          capability: 'client.file.read', world_grant: true, local_user_opt_in: false,
        });
        ctx.assert.assertEqual(denyNoOptIn.status, 403, 'Revoking local_user_opt_in must immediately deny');
        ctx.assert.assertEqual(denyNoOptIn.data.gate, 'missing_local_user_opt_in', 'Must name denying gate');
        const allowBoth = await postJson(ctx, baseUrl, '/api/caps/two-key-check', {
          capability: 'client.notify', world_grant: true, local_user_opt_in: true,
        });
        ctx.assert.assertEqual(allowBoth.status, 200, 'Both keys allow client.notify');

        // 6. CLASS_UNKNOWN fail-closed
        const unk = await postJson(ctx, baseUrl, '/api/caps/classify', { capability: 'mystery.cap.v42' });
        ctx.assert.assertEqual(unk.data.class_id, 'unknown', 'Unknown cap must resolve to unknown');
        ctx.assert.assertEqual(unk.data.purity, 'Impure(Unknown)', 'Unknown cap must be Impure(Unknown)');
        ctx.assert.assertEqual(unk.data.subsumed_by_wildcard, false, 'Unknown cap must never be subsumed by wildcard');
      },
    },

    // J12
    {
      id: 't4.journey_12_end_to_end_release_pipeline',
      tier: 4,
      suite: 'pipeline',
      features: [71, 72, 73, 30],
      edgeCases: ['EC-12'],
      title: 'J12: End-to-end release pipeline across code + fleet repos — DCO/.conform, --binary format-patch, PR_SERIES_MANIFEST (#30 triage), Drive parity & isolated git am replay',
      tags: ['tier4', 'journey', 'pipeline', 'git', 'drive', 'fleet'],
      async run(ctx) {
        if (!ctx.repoRoot || !fs.existsSync(path.join(ctx.repoRoot, '.git'))) {
          ctx.assert.missingArtifact('code git repository', ctx.repoRoot);
        }
        if (!ctx.fleetRoot || !fs.existsSync(path.join(ctx.fleetRoot, '.git'))) {
          ctx.assert.missingArtifact('fleet git repository', ctx.fleetRoot);
        }
        const manifestJsonPath = ctx.targets?.manifestJson ?? path.join(ctx.repoRoot, 'PR_SERIES_MANIFEST.json');
        const manifestMdPath = ctx.targets?.manifestMd ?? path.join(ctx.repoRoot, 'PR_SERIES_MANIFEST.md');
        ctx.assert.assertFileExists(manifestJsonPath, 'PR_SERIES_MANIFEST.json');
        ctx.assert.assertFileExists(manifestMdPath, 'PR_SERIES_MANIFEST.md');

        const gp = ctx.probes.git_drive;

        // 1. Verify BOTH `code` and `fleet` commit ranges (strictly read-only!)
        const codeConform = gp.verifyCommitsConformAndDco(ctx.repoRoot, {
          baseRef: ctx.baseRef,
          headRef: ctx.headRef,
          requireConform: true,
          requireLinear: true,
          forbidAgentsScope: true,
        });
        ctx.assert.assertNoViolations(codeConform, 'code verifyCommitsConformAndDco');

        const fleetConform = gp.verifyCommitsConformAndDco(ctx.fleetRoot, {
          baseRef: 'main',
          headRef: 'HEAD',
          requireConform: false,
          requireLinear: true,
          forbidAgentsScope: true,
        });
        ctx.assert.assertNoViolations(fleetConform, 'fleet verifyCommitsConformAndDco');

        // 2. Generate deterministic format-patch --binary series (confirming binary patch support)
        const codePatchDir = ctx.mkTempDir('j12-code-patches-');
        const codePatches = gp.generateFormatPatches(ctx.repoRoot, {
          baseRef: ctx.baseRef,
          headRef: ctx.headRef,
          outDir: codePatchDir,
          expectedCommits: codeConform.data.commits,
        });
        ctx.assert.assertNoViolations(codePatches, 'code generateFormatPatches');
        const hasBinaryPatch = codePatches.patches.some((p) => fs.readFileSync(p.fullPath, 'utf8').includes('GIT binary patch'));
        ctx.assert.assert(hasBinaryPatch, 'Expected at least one binary (.wasm) patch in format-patch --binary output');

        // 3. Validate PR_SERIES_MANIFEST.{json,md} + Feature #30 Bedside & Away (#11967) triage
        const man = gp.verifyPrSeriesManifest({
          repoPath: ctx.repoRoot,
          baseRef: ctx.baseRef,
          headRef: ctx.headRef,
          manifestJsonPath,
          manifestMdPath,
          expectedCommits: codeConform.data.commits,
          expectedPatches: codePatches.patches,
          requireFeature30Triage: true,
        });
        ctx.assert.assertNoViolations(man, 'verifyPrSeriesManifest');

        // 4. Verify 1:1 Drive parity in ctx.driveMode + mock-json listing when present
        const resolvedBranch = normalizeBranchCandidate(ctx.branchName)
          ?? resolveGitBranchName(ctx.repoRoot, ctx.headRef, manifestJsonPath);
        const driveParity = gp.verifyDriveParity({
          expectedPatches: codePatches.patches,
          mode: ctx.driveMode,
          drivePath: ctx.drivePath,
          driveRepoName: ctx.driveRepoName ?? 'developing-today-code',
          driveRootId: ctx.driveRootId ?? man.data?.manifest?.drive_root_id ?? DEFAULT_DRIVE_ROOT_ID,
          branchName: resolvedBranch,
          branchFolderId: ctx.branchFolderId ?? null,
        });
        ctx.assert.assertNoViolations(driveParity, 'verifyDriveParity (ctx.driveMode)');

        const mockJsonPath = ctx.targets?.gitFixture?.driveListingJsonPath;
        if (mockJsonPath && fs.existsSync(mockJsonPath)) {
          const mockParity = gp.verifyDriveParity({
            expectedPatches: codePatches.patches,
            mode: 'mock-json',
            drivePath: mockJsonPath,
          });
          ctx.assert.assertNoViolations(mockParity, 'verifyDriveParity (mock-json)');
        }

        // 5. Isolated read-only git am replay (NO --3way) on BOTH code & fleet proving exact HEAD^{tree} equality
        const codeReplay = gp.verifyReadOnlyGitAmReplay({
          repoPath: ctx.repoRoot,
          baseRef: ctx.baseRef,
          headRef: ctx.headRef,
          patchPaths: codePatches.patches.map((p) => p.fullPath),
        });
        ctx.assert.assertNoViolations(codeReplay, 'code verifyReadOnlyGitAmReplay');
        ctx.assert.assertEqual(codeReplay.data.treeMatches, true, 'code replayed HEAD^{tree} must match');

        const fleetPatchDir = ctx.mkTempDir('j12-fleet-patches-');
        const fleetPatches = gp.generateFormatPatches(ctx.fleetRoot, {
          baseRef: 'main',
          headRef: 'HEAD',
          outDir: fleetPatchDir,
          expectedCommits: fleetConform.data.commits,
        });
        ctx.assert.assertNoViolations(fleetPatches, 'fleet generateFormatPatches');
        const fleetReplay = gp.verifyReadOnlyGitAmReplay({
          repoPath: ctx.fleetRoot,
          baseRef: 'main',
          headRef: 'HEAD',
          patchPaths: fleetPatches.patches.map((p) => p.fullPath),
        });
        ctx.assert.assertNoViolations(fleetReplay, 'fleet verifyReadOnlyGitAmReplay');
        ctx.assert.assertEqual(fleetReplay.data.treeMatches, true, 'fleet replayed HEAD^{tree} must match');
      },
    },
  ];
}
