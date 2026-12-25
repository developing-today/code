import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { buildValidPngBytes } from '../../lib/live_bootstrap.mjs';
import {
  DEFAULT_DRIVE_ROOT_ID,
  normalizeBranchCandidate,
  requireAppTarget,
  requireWasmTarget,
  resolveGitBranchName,
} from '../../lib/targets.mjs';

export const suiteMeta = {
  name: 'tier3-cross-feature',
  description: 'Tier 3 cross-feature combination tests spanning platforms, permissions, layout, games, knowledge, viewers, protocols, default-view, and release pipeline.',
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

function resolveFirstApp(ctx, candidates) {
  for (const appId of candidates) {
    if (ctx.targets?.apps?.[appId]) {
      return requireAppTarget(ctx, appId);
    }
  }
  ctx.assert.missingArtifact(`app target (${candidates.join(' | ')})`, `pkgs/id/apps/${candidates[0]}`);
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

function assertValidPdf14Structure(ctx, pdfBuf) {
  const text = pdfBuf.toString('ascii');
  ctx.assert.assert(text.startsWith('%PDF-1.4\n'), 'PDF must start with exact %PDF-1.4\\n header');
  ctx.assert.assertIncludes(text, '/Type /Catalog', 'PDF missing /Type /Catalog');
  ctx.assert.assertIncludes(text, '/Type /Pages', 'PDF missing /Type /Pages');
  ctx.assert.assertIncludes(text, '/MediaBox', 'PDF missing /MediaBox');
  ctx.assert.assertIncludes(text, '/Type /Font', 'PDF missing /Type /Font');
  ctx.assert.assertIncludes(text, '/WinAnsiEncoding', 'PDF missing /WinAnsiEncoding');

  const lenMatch = /\/Length\s+(\d+)\s*>>\nstream\n([\s\S]*?)endstream/.exec(text);
  ctx.assert.assert(Boolean(lenMatch), 'PDF missing valid /Length stream block');
  const declaredLen = Number(lenMatch[1]);
  const actualLen = Buffer.byteLength(lenMatch[2], 'ascii');
  ctx.assert.assertEqual(actualLen, declaredLen, 'PDF stream /Length must match actual stream byte length');

  const xrefByteOffset = pdfBuf.indexOf(Buffer.from('xref\n', 'ascii'));
  ctx.assert.assert(xrefByteOffset > 0, 'PDF missing xref table');

  const xrefSection = text.slice(xrefByteOffset);
  const xrefHeader = /^xref\n0 (\d+)\n/.exec(xrefSection);
  ctx.assert.assert(Boolean(xrefHeader), 'PDF xref header malformed');
  const entryCount = Number(xrefHeader[1]);
  ctx.assert.assert(entryCount >= 2, 'PDF xref must have at least 2 entries');

  const afterHeader = xrefSection.slice(xrefHeader[0].length);
  const entryLines = afterHeader.split('\n').slice(0, entryCount);
  ctx.assert.assertEqual(entryLines.length, entryCount, 'PDF xref entry count mismatch');
  ctx.assert.assertEqual(`${entryLines[0]}\n`, '0000000000 65535 f \n', 'PDF xref entry 0 must be exact 20-byte free entry');
  for (let i = 1; i < entryCount; i++) {
    const lineWithLf = `${entryLines[i]}\n`;
    ctx.assert.assertEqual(lineWithLf.length, 20, `PDF xref entry ${i} must be exact 20 bytes`);
    ctx.assert.assertMatch(lineWithLf, /^\d{10} 00000 n \n$/, `PDF xref entry ${i} malformed`);
    const objOffset = Number(entryLines[i].slice(0, 10));
    const expectedPrefix = `${i} 0 obj`;
    const actualPrefix = pdfBuf.subarray(objOffset, objOffset + expectedPrefix.length).toString('ascii');
    ctx.assert.assertEqual(
      actualPrefix,
      expectedPrefix,
      `PDF xref entry ${i} offset ${objOffset} must point directly to "${expectedPrefix}"`,
    );
  }

  const startXrefMatch = /startxref\n(\d+)\n%%EOF\s*$/.exec(text);
  ctx.assert.assert(Boolean(startXrefMatch), 'PDF missing startxref / %%EOF trailer');
  ctx.assert.assertEqual(
    Number(startXrefMatch[1]),
    xrefByteOffset,
    'PDF startxref byte offset must exactly match xref position',
  );
}

function assertNonOverlappingIntegerRects(ctx, rects, viewport, label) {
  ctx.assert.assert(Array.isArray(rects) && rects.length >= 1, `${label}: rects must be non-empty`);
  for (const r of rects) {
    ctx.assert.assert(
      Number.isInteger(r.x) && Number.isInteger(r.y) && Number.isInteger(r.w) && Number.isInteger(r.h),
      `${label}: rect coordinates must be integers`,
    );
    ctx.assert.assert(r.x >= viewport.x && r.y >= viewport.y, `${label}: rect starts outside viewport`);
    ctx.assert.assert(r.x + r.w <= viewport.x + viewport.w, `${label}: rect exceeds viewport width`);
    ctx.assert.assert(r.y + r.h <= viewport.y + viewport.h, `${label}: rect exceeds viewport height`);
  }
  for (let i = 0; i < rects.length; i++) {
    for (let j = i + 1; j < rects.length; j++) {
      const a = rects[i];
      const b = rects[j];
      const overlaps = a.w > 0 && a.h > 0 && b.w > 0 && b.h > 0
        && a.x < b.x + b.w && a.x + a.w > b.x
        && a.y < b.y + b.h && a.y + a.h > b.y;
      ctx.assert.assert(!overlaps, `${label}: overlapping rects ${a.slot_id} and ${b.slot_id}`);
    }
  }
}

function importEd25519RawPub(raw32) {
  const spkiPrefix = Buffer.from('302a300506032b6570032100', 'hex');
  return crypto.createPublicKey({
    key: Buffer.concat([spkiPrefix, raw32]),
    format: 'der',
    type: 'spki',
  });
}

// Self-contained pure-JS BLAKE3-256 for independent D4 IDBUNDLE manifest URI verification
const B3_IV = new Uint32Array([
  0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
  0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
]);
const B3_PERM = [2, 6, 3, 10, 7, 0, 4, 13, 1, 11, 12, 5, 9, 14, 15, 8];

function b3CompressBlock(cv, blockWords, counter, blockLen, flags) {
  const s = new Uint32Array([
    cv[0], cv[1], cv[2], cv[3], cv[4], cv[5], cv[6], cv[7],
    B3_IV[0], B3_IV[1], B3_IV[2], B3_IV[3],
    counter >>> 0, Math.floor(counter / 0x100000000) >>> 0, blockLen >>> 0, flags >>> 0,
  ]);
  const m = new Uint32Array(blockWords);
  const rotr = (x, n) => ((x >>> n) | (x << (32 - n))) >>> 0;
  const g = (a, b, c, d, x, y) => {
    s[a] = (s[a] + s[b] + x) >>> 0; s[d] = rotr(s[d] ^ s[a], 16);
    s[c] = (s[c] + s[d]) >>> 0; s[b] = rotr(s[b] ^ s[c], 12);
    s[a] = (s[a] + s[b] + y) >>> 0; s[d] = rotr(s[d] ^ s[a], 8);
    s[c] = (s[c] + s[d]) >>> 0; s[b] = rotr(s[b] ^ s[c], 7);
  };
  for (let r = 0; r < 7; r++) {
    g(0, 4, 8, 12, m[0], m[1]); g(1, 5, 9, 13, m[2], m[3]);
    g(2, 6, 10, 14, m[4], m[5]); g(3, 7, 11, 15, m[6], m[7]);
    g(0, 5, 10, 15, m[8], m[9]); g(1, 6, 11, 12, m[10], m[11]);
    g(2, 7, 8, 13, m[12], m[13]); g(3, 4, 9, 14, m[14], m[15]);
    if (r < 6) {
      const next = new Uint32Array(16);
      for (let i = 0; i < 16; i++) next[i] = m[B3_PERM[i]];
      m.set(next);
    }
  }
  for (let i = 0; i < 8; i++) {
    s[i] = (s[i] ^ s[i + 8]) >>> 0;
    s[i + 8] = (s[i + 8] ^ cv[i]) >>> 0;
  }
  return s;
}

function blake3Hex(input) {
  const buf = Buffer.isBuffer(input) ? input : Buffer.from(input);
  const words16 = (b, off, len) => {
    const blk = new Uint8Array(64);
    blk.set(b.subarray(off, off + len), 0);
    const dv = new DataView(blk.buffer);
    const w = new Uint32Array(16);
    for (let i = 0; i < 16; i++) w[i] = dv.getUint32(i * 4, true);
    return w;
  };
  const compressChunk = (chunk, counter, isOnly) => {
    let cv = new Uint32Array(B3_IV);
    const blocks = Math.max(1, Math.ceil(chunk.length / 64));
    for (let i = 0; i < blocks; i++) {
      const st = i * 64;
      const ln = Math.min(64, chunk.length - st);
      let fl = 0;
      if (i === 0) fl |= 1;
      if (i === blocks - 1) fl |= 2;
      if (isOnly && i === blocks - 1) fl |= 8;
      cv = b3CompressBlock(cv, words16(chunk, st, ln), counter, ln, fl).subarray(0, 8);
    }
    return cv;
  };
  const parentCv = (l, r) => {
    const w = new Uint32Array(16);
    w.set(l, 0); w.set(r, 8);
    return b3CompressBlock(B3_IV, w, 0, 64, 4).subarray(0, 8);
  };
  const toHex = (cv) => {
    const out = Buffer.alloc(32);
    for (let i = 0; i < 8; i++) out.writeUInt32LE(cv[i], i * 4);
    return out.toString('hex');
  };
  if (buf.length <= 1024) return toHex(compressChunk(buf, 0, true));
  const stack = [];
  let ctr = 0;
  for (let off = 0; off < buf.length; off += 1024) {
    const end = Math.min(buf.length, off + 1024);
    const chunk = buf.subarray(off, end);
    if (end === buf.length) {
      let cur = compressChunk(chunk, ctr, false);
      while (stack.length > 1) cur = parentCv(stack.pop(), cur);
      const w = new Uint32Array(16);
      w.set(stack.pop(), 0); w.set(cur, 8);
      return toHex(b3CompressBlock(B3_IV, w, 0, 64, 12).subarray(0, 8));
    }
    let cv = compressChunk(chunk, ctr, false);
    ctr += 1;
    let total = ctr;
    while ((total & 1) === 0) { cv = parentCv(stack.pop(), cv); total >>>= 1; }
    stack.push(cv);
  }
  return '0'.repeat(64);
}

// ---------------------------------------------------------------------------
// 15 Tier 3 Cross-Feature Combination Tests
// ---------------------------------------------------------------------------
export function getTests() {
  return [
    // T3-01
    {
      id: 't3.layout_embed_vs_integrate_purity_introspection',
      tier: 3,
      suite: 'permissions',
      features: [50, 51, 66, 67, 68, 3],
      edgeCases: ['EC-3', 'EC-4'],
      title: 'Pure Layout (Embed) hosting Impure Game + Tier 0-3 introspection denial vs Integrated (Integrate) upsert-union taint',
      tags: ['tier3', 'purity', 'embed', 'integrate', 'introspection', 'wasm'],
      async run(ctx) {
        const baseUrl = resolveHttpBase(ctx);
        const layoutApp = resolveFirstApp(ctx, ['e2e-journey-layout', 'layout']);
        const gameApp = resolveFirstApp(ctx, ['e2e-journey-game', 'space-invaders', 'chess']);
        ctx.assert.assertFileExists(layoutApp.appToml, 'layout app.toml');
        ctx.assert.assertFileExists(gameApp.appToml, 'game app.toml');

        const layoutToml = ctx.probes.rust.parseAppToml(fs.readFileSync(layoutApp.appToml, 'utf8'));
        const gameToml = ctx.probes.rust.parseAppToml(fs.readFileSync(gameApp.appToml, 'utf8'));
        if (layoutToml.app?.purity !== undefined && layoutToml.platforms?.purity !== undefined) {
          ctx.assert.assertEqual(
            layoutToml.app.purity,
            layoutToml.platforms.purity,
            'Layout host app.toml [app].purity and [platforms].purity must agree',
          );
        }
        if (gameToml.app?.purity !== undefined && gameToml.platforms?.purity !== undefined) {
          ctx.assert.assertEqual(
            gameToml.app.purity,
            gameToml.platforms.purity,
            'Game child app.toml [app].purity and [platforms].purity must agree',
          );
        }
        ctx.assert.assertEqual(
          layoutToml.app?.purity ?? layoutToml.platforms?.purity,
          'pure',
          'Layout host app.toml must declare purity = "pure"',
        );
        ctx.assert.assertEqual(
          gameToml.app?.purity ?? gameToml.platforms?.purity,
          'impure',
          'Game child app.toml must declare purity = "impure"',
        );

        // Verify real zero-import WASM binaries for both layout host and game child
        const layoutWasm = resolveFirstWasm(ctx, ['e2e-journey-layout', 'layout'], 'web');
        const gameWasm = resolveFirstWasm(ctx, ['e2e-journey-game', 'space-invaders', 'chess'], 'web');
        const layoutVal = await ctx.probes.wasm.validateWasm(layoutWasm, { prefix: 'web' });
        const gameVal = await ctx.probes.wasm.validateWasm(gameWasm, { prefix: 'web' });
        ctx.assert.assert(layoutVal.ok, `Layout WASM validation failed: ${layoutVal.errors?.join('; ')}`);
        ctx.assert.assert(gameVal.ok, `Game WASM validation failed: ${gameVal.errors?.join('; ')}`);
        const zeroImp = await ctx.probes.wasm.checkZeroImports(layoutWasm);
        ctx.assert.assert(zeroImp.ok && zeroImp.importCount === 0, 'Layout WASM must have zero imports');

        // 1. Embed mode preserves parent purity and blocks direct cross-boundary IPC
        const embedRes = await postJson(ctx, baseUrl, '/api/caps/compose', {
          mode: 'embed',
          parent: { id: 'layout', capabilities: ['layout.self', 'embed.slot'] },
          child: { id: 'game', capabilities: ['time.tick', 'http.fetch', 'players'] },
        });
        ctx.assert.assertEqual(embedRes.status, 200, 'Embed compose endpoint must succeed');
        ctx.assert.assertEqual(embedRes.data.parent_effective?.is_pure, true, 'Embed must preserve Pure parent layout');
        ctx.assert.assertEqual(embedRes.data.child_effective?.is_pure, false, 'Impure game child remains Impure');
        ctx.assert.assertEqual(embedRes.data.unified, null, 'Embed must not create unified capability set');
        ctx.assert.assertEqual(embedRes.data.allow_direct_ipc, false, 'Embed must forbid direct cross-boundary IPC');

        const ipcRes = await postJson(ctx, baseUrl, '/api/caps/cross-boundary-call', {
          mode: 'embed',
          from: 'game',
          to: 'layout',
        });
        ctx.assert.assertEqual(ipcRes.status, 403, 'Direct call across Embed boundary must return 403');
        ctx.assert.assertEqual(ipcRes.data.code, 'isolation_boundary_violation', 'Must emit isolation_boundary_violation');

        // 2. Tier 0-3 Introspection denial (including Tier 3 excluded from '*' wildcard)
        const t0 = await postJson(ctx, baseUrl, '/api/layout/introspect', { tier: 0, grants: [], slot_id: 'game-slot' });
        ctx.assert.assertEqual(t0.status, 200, 'Tier 0 layout.self must always succeed');
        ctx.assert.assert(t0.data.own_rect && typeof t0.data.own_rect.w === 'number', 'Tier 0 must return own rect');

        const t1Denied = await postJson(ctx, baseUrl, '/api/layout/introspect', { tier: 1, grants: [] });
        ctx.assert.assertEqual(t1Denied.status, 403, 'Ungranted Tier 1 must be denied');
        ctx.assert.assertEqual(t1Denied.data.cap_denied, true, 'Tier 1 denial must set cap_denied');
        ctx.assert.assertEqual(t1Denied.data.slots, undefined, 'Ungranted Tier 1 must leak zero sibling slots');

        const t2Denied = await postJson(ctx, baseUrl, '/api/layout/introspect', { tier: 2, grants: ['layout.inspect.page'] });
        ctx.assert.assertEqual(t2Denied.status, 403, 'Tier 2 must be denied with only Tier 1 grant');
        ctx.assert.assertEqual(t2Denied.data.pages, undefined, 'Ungranted Tier 2 must leak zero pages');

        const t3Wildcard = await postJson(ctx, baseUrl, '/api/layout/introspect', { tier: 3, grants: ['*'] });
        ctx.assert.assertEqual(t3Wildcard.status, 403, 'Tier 3 layout.inspect.background MUST be excluded from * wildcard');
        ctx.assert.assertEqual(t3Wildcard.data.cap_denied, true, 'Tier 3 wildcard attempt must return cap_denied');
        ctx.assert.assertEqual(t3Wildcard.data.background_sessions, undefined, 'Tier 3 denial must leak zero background sessions');

        // 3. Integrate mode performs upsert union and taints composite Impure
        const intRes = await postJson(ctx, baseUrl, '/api/caps/compose', {
          mode: 'integrate',
          parent: { id: 'layout', capabilities: ['layout.self', 'embed.slot'] },
          child: { id: 'game', capabilities: ['time.tick', 'http.fetch', 'players'] },
        });
        ctx.assert.assertEqual(intRes.status, 200, 'Integrate compose must succeed');
        ctx.assert.assertEqual(intRes.data.parent_effective?.is_pure, false, 'Integrate with impure child must taint parent');
        ctx.assert.assertEqual(intRes.data.allow_direct_ipc, true, 'Integrate permits direct IPC');
        ctx.assert.assertIncludes(intRes.data.unified, 'layout.self', 'Unified set must retain parent caps');
        ctx.assert.assertIncludes(intRes.data.unified, 'http.fetch', 'Unified set must include child caps');
        ctx.assert.assert(intRes.data.unified_disclosure.length >= 2, 'Unified disclosure must list disclosing classes');
      },
    },

    // T3-02
    {
      id: 't3.wasm_in_html_noscript_and_native_zero_wasm',
      tier: 3,
      suite: 'platforms',
      features: [59, 60, 62, 55],
      edgeCases: ['EC-2', 'EC-13'],
      title: 'WASM-in-HTML <roc-wasm-app> with <noscript> fallback and Zero-WASM Native semantic HTML with JS-free POST',
      tags: ['tier3', 'platforms', 'wasm', 'html', 'noscript'],
      async run(ctx) {
        const baseUrl = resolveHttpBase(ctx);
        const appId = ['e2e-journey-game', 'sheets', 'phpbb', 'docs-viewer']
          .find((id) => ctx.targets?.apps?.[id]?.webWasm) ?? 'e2e-journey-game';

        // 1. WASM-in-HTML embed route
        const embedResp = await ctx.probes.http.httpRequest(`${baseUrl}/embed/${appId}`, { timeoutMs: 10000 });
        ctx.assert.assertEqual(embedResp.status, 200, `/embed/${appId} must return HTTP 200`);
        const embedInfo = ctx.probes.http.assertWasmInHtmlEmbed(embedResp.text, appId);
        ctx.assert.assert(embedInfo.noscriptText.length > 5, 'Embed <noscript> fallback must contain meaningful text');

        // Fetch and execute the referenced .wasm binary directly
        const srcMatch = /\bsrc=(?:"([^"]+)"|'([^']+)'|([^\s>]+))/i.exec(String(embedInfo.embedElement || ''));
        const wasmSrc = srcMatch?.[1] ?? srcMatch?.[2] ?? srcMatch?.[3] ?? null;
        ctx.assert.assert(typeof wasmSrc === 'string' && wasmSrc.endsWith('.wasm'), 'Embed element must reference .wasm src');
        const wasmResp = await ctx.probes.http.httpRequest(`${baseUrl}${wasmSrc}`, { timeoutMs: 10000 });
        ctx.assert.assertEqual(wasmResp.status, 200, `Fetching ${wasmSrc} must return HTTP 200`);

        const val = await ctx.probes.wasm.validateWasm(wasmResp.bytes, { prefix: 'web' });
        ctx.assert.assert(val.ok, `Embedded WASM invalid: ${val.errors?.join('; ')}`);
        const zeroImp = await ctx.probes.wasm.checkZeroImports(wasmResp.bytes);
        ctx.assert.assert(zeroImp.ok && zeroImp.importCount === 0, 'Embedded WASM must have zero imports');

        const sess = await ctx.probes.wasm.WasmAppSession.open(wasmResp.bytes, { prefix: 'web', seed: 1n });
        ctx.assert.assertEqual(sess.abiVersion(), 1, 'Embedded WASM must export web_abi_version() === 1');
        const layoutParsed = ctx.probes.wasm.parseView(sess.layout(80, 24));
        ctx.assert.assertEqual(layoutParsed.kind, 'semantic', 'Embedded WASM layout() must emit Semantic JSON v1');
        const semVal = ctx.probes.wasm.validateSemanticJsonV1(layoutParsed.doc);
        ctx.assert.assert(semVal.ok, `Semantic JSON v1 invalid: ${semVal.errors?.join('; ')}`);

        // 2. Native Zero-WASM HTML route + JS-free POST form submission
        const nativeResp = await ctx.probes.http.httpRequest(`${baseUrl}/native/${appId}`, { timeoutMs: 10000 });
        ctx.assert.assertEqual(nativeResp.status, 200, `/native/${appId} must return HTTP 200`);
        const inspected = ctx.probes.http.assertZeroWasmSemanticHtml(nativeResp.bytes, { allowEmbedSlot: false });
        ctx.assert.assert(inspected.hasForm && inspected.hasTable, 'Native route must provide semantic form and table');
        ctx.assert.assertNotMatch(nativeResp.text, /javascript:|vbscript:|data:text\/html|!important/i, 'Native HTML must forbid unsafe URIs and !important');

        if (appId === 'sheets') {
          ctx.assert.assertIncludes(nativeResp.text, '60', 'Initial sheets view must show B1=60');
          ctx.assert.assertIncludes(nativeResp.text, '90', 'Initial sheets view must show B2=90');
          ctx.assert.assertNotIncludes(nativeResp.text, 'SET_OK A1=42', 'Initial sheets view must not pre-bake SET A1 42');
          const postResp = await ctx.probes.http.httpRequest(`${baseUrl}/native/${appId}`, {
            method: 'POST',
            headers: { 'content-type': 'application/x-www-form-urlencoded' },
            body: 'input=SET+A1+42',
            timeoutMs: 10000,
          });
          ctx.assert.assertEqual(postResp.status, 200, 'JS-free form POST must succeed with HTTP 200');
          ctx.probes.http.assertZeroWasmSemanticHtml(postResp.bytes, { allowEmbedSlot: false });
          ctx.assert.assertIncludes(postResp.text, 'SET_OK A1=42', 'Wasmtime sheets must apply SET A1 42');
          ctx.assert.assertIncludes(postResp.text, '<td>92</td>', 'Wasmtime sheets must recompute B1=92');
          ctx.assert.assertIncludes(postResp.text, '<td>138</td>', 'Wasmtime sheets must recompute B2=138');
        } else {
          const postResp = await ctx.probes.http.httpRequest(`${baseUrl}/native/${appId}`, {
            method: 'POST',
            headers: { 'content-type': 'application/x-www-form-urlencoded' },
            body: 'move=e2e4',
            timeoutMs: 10000,
          });
          ctx.assert.assertEqual(postResp.status, 200, 'JS-free form POST must succeed with HTTP 200');
          ctx.probes.http.assertZeroWasmSemanticHtml(postResp.bytes, { allowEmbedSlot: false });
          ctx.assert.assertIncludes(postResp.text, 'move=e2e4', 'JS-free POST response must reflect submitted form data');
        }
      },
    },

    // T3-03
    {
      id: 't3.obsidian_d2_transclusion_d5_focus_coalescence',
      tier: 3,
      suite: 'knowledge',
      features: [23, 24, 14, 25, 39],
      edgeCases: ['EC-6', 'EC-7'],
      title: 'Obsidian D2 private transclusion zero-metadata leak and D5 Graph Explorer focus_unavailable coalescence',
      tags: ['tier3', 'd2', 'd5', 'transclusion', 'graph', 'privacy'],
      async run(ctx) {
        const baseUrl = resolveHttpBase(ctx);

        const d2Nonce = crypto.randomUUID().slice(0, 8);
        const innerId = `t3-d2-inner-${d2Nonce}`;
        const targetId = `t3-d2-target-${d2Nonce}`;
        const noteId = `t3-d2-note-${d2Nonce}`;

        // Create isolated CoreGraph objects for stateful D2 transclusion checks
        const cInner = await postJson(ctx, baseUrl, '/api/core-graph/object', {
          id: innerId,
          title: 'Private Nested Secret',
          body: 'Inner nested secret payload',
          owner: 'security-ops',
          object_policy: 'private',
        });
        ctx.assert.assertEqual(cInner.status, 200, 'Create inner private doc for D2');
        const cTarget = await postJson(ctx, baseUrl, '/api/core-graph/object', {
          id: targetId,
          title: 'Private Security Incident #42',
          body: 'Rotate keys immediately.',
          owner: 'security-ops',
          managers: ['security-ops'],
          object_policy: ['authorized-member', 'alice'],
          inner_embeds: [{ link_id: `in-${d2Nonce}`, target_id: innerId, kind: 'snapshot' }],
        });
        ctx.assert.assertEqual(cTarget.status, 200, 'Create private target doc for D2');
        const cNote = await postJson(ctx, baseUrl, '/api/core-graph/object', {
          id: noteId,
          title: 'Public Architecture Summary',
          body: `References ${targetId}`,
          owner: 'alice',
          object_policy: 'public',
          inner_embeds: [{ link_id: `em-${d2Nonce}`, target_id: targetId, kind: 'snapshot' }],
        });
        ctx.assert.assertEqual(cNote.status, 200, 'Create public outer note for D2');

        // 1. D2 Transclusion A1: Outsider sees strictly {"state":"unavailable"} with zero metadata leak
        const d2Out = await getJson(ctx, baseUrl, `/api/d2/render?note=${encodeURIComponent(noteId)}&viewer=outsider`);
        ctx.assert.assertEqual(d2Out.status, 200, 'D2 render for outsider must return 200');
        ctx.assert.assertEqual(d2Out.data.grants_off_by_default, true, 'D2 grants must be off by default');
        ctx.assert.assertEqual(d2Out.data.embedder_revoked_unaffected, false, 'Embedder has not been revoked yet');
        ctx.assert.assertEqual(d2Out.data.transclusions?.length, 1, 'Expected 1 transclusion slot');
        const slot = d2Out.data.transclusions[0];
        ctx.assert.assertDeepEqual(slot, { state: 'unavailable' }, 'D2 unavailable slot must leak ZERO title/body/author/mode/scope/hidden_count');
        ctx.assert.assertNotIncludes(d2Out.text, 'Private Security Incident', 'Private title must never appear in outsider render');

        // A2/A3/A4/A8: Live embed grant refused, non-manager ignored, >7d rejected, nested private stays unavailable
        const liveGrant = await postJson(ctx, baseUrl, '/api/d2/grant', { mode: 'live', grantor_role: 'manager', window_days: 3 });
        ctx.assert.assertEqual(liveGrant.status, 403, 'Live embed grants must be refused');
        const nonMgr = await postJson(ctx, baseUrl, '/api/d2/grant', { mode: 'snapshot', grantor_role: 'viewer', window_days: 3 });
        ctx.assert.assertEqual(nonMgr.status, 403, 'Non-manager grant must be refused');
        const longWin = await postJson(ctx, baseUrl, '/api/d2/grant', { mode: 'snapshot', grantor_role: 'manager', window_days: 14 });
        ctx.assert.assertEqual(longWin.status, 400, 'Grant window > 7 days must be refused');
        const nestedRes = await getJson(ctx, baseUrl, `/api/d2/render?note=${encodeURIComponent(noteId)}&viewer=authorized-member&nested=true`);
        ctx.assert.assertDeepEqual(nestedRes.data.transclusions[0], { state: 'unavailable' }, '1-level nested private embed must stay unavailable');

        // Stateful delegated snapshot grant: exact pin binding, wrong pin refusal, nested refusal, and revocation
        const minted = await postJson(ctx, baseUrl, '/api/d2/grant', {
          mode: 'snapshot',
          grantor_role: 'manager',
          grantor: 'security-ops',
          window_days: 3,
          note_id: noteId,
          object_id: targetId,
          embedder_id: 'alice',
          recipient_id: 'guest-bob',
        });
        ctx.assert.assertEqual(minted.status, 200, 'Valid manager snapshot grant must succeed');
        ctx.assert.assert(typeof minted.data.grant_id === 'string' && minted.data.grant_id.length > 0, 'Grant must mint grant_id');
        ctx.assert.assertMatch(String(minted.data.pinned_hash || ''), /^[0-9a-f]{64}$/, 'Grant must bind exact 64-hex BLAKE3 pinned_hash');
        ctx.assert.assertEqual(minted.data.exact_pin_only, true, 'Grant must be exact_pin_only');
        ctx.assert.assertEqual(minted.data.nested_allowed, false, 'Grant must forbid nested transclusion');

        const guestOk = await getJson(
          ctx,
          baseUrl,
          `/api/d2/render?note=${encodeURIComponent(noteId)}&viewer=guest-bob&grant_id=${encodeURIComponent(minted.data.grant_id)}&pinned_hash=${encodeURIComponent(minted.data.pinned_hash)}`,
        );
        ctx.assert.assertEqual(guestOk.status, 200, 'Delegated grant render must succeed');
        ctx.assert.assertEqual(guestOk.data.transclusions[0]?.state, 'available', 'Delegated recipient sees pinned snapshot');
        ctx.assert.assertEqual(guestOk.data.transclusions[0]?.body, 'Rotate keys immediately.', 'Delegated recipient receives exact pinned body');

        const guestWrongPin = await getJson(
          ctx,
          baseUrl,
          `/api/d2/render?note=${encodeURIComponent(noteId)}&viewer=guest-bob&grant_id=${encodeURIComponent(minted.data.grant_id)}&pinned_hash=${'0'.repeat(64)}`,
        );
        ctx.assert.assertDeepEqual(guestWrongPin.data.transclusions[0], { state: 'unavailable' }, 'Mismatched pinned_hash MUST stay unavailable');

        const guestNested = await getJson(
          ctx,
          baseUrl,
          `/api/d2/render?note=${encodeURIComponent(noteId)}&viewer=guest-bob&grant_id=${encodeURIComponent(minted.data.grant_id)}&nested=true`,
        );
        ctx.assert.assertDeepEqual(guestNested.data.transclusions[0], { state: 'unavailable' }, 'Delegated grant MUST NOT enable nested transclusion');

        const revGrant = await postJson(ctx, baseUrl, '/api/d2/revoke', { grant_id: minted.data.grant_id });
        ctx.assert.assertEqual(revGrant.status, 200, 'Revoking delegated grant must succeed');
        const guestAfterRev = await getJson(
          ctx,
          baseUrl,
          `/api/d2/render?note=${encodeURIComponent(noteId)}&viewer=guest-bob&grant_id=${encodeURIComponent(minted.data.grant_id)}`,
        );
        ctx.assert.assertDeepEqual(guestAfterRev.data.transclusions[0], { state: 'unavailable' }, 'Revoked delegated grant MUST immediately fail closed');

        // Real server-side embedder revocation (NO ?embedder_revoked=true query param!):
        // revoking embedder `alice` removes alice's access while independent `authorized-member` remains available!
        const revEmbedder = await postJson(ctx, baseUrl, '/api/d2/revoke', { object_id: targetId, subject: 'alice' });
        ctx.assert.assertEqual(revEmbedder.status, 200, 'Revoking embedder access must succeed');
        const aliceAfterRev = await getJson(ctx, baseUrl, `/api/d2/render?note=${encodeURIComponent(noteId)}&viewer=alice`);
        ctx.assert.assertDeepEqual(aliceAfterRev.data.transclusions[0], { state: 'unavailable' }, 'Revoked embedder loses direct access');
        const authRes = await getJson(ctx, baseUrl, `/api/d2/render?note=${encodeURIComponent(noteId)}&viewer=authorized-member`);
        ctx.assert.assertEqual(authRes.data.transclusions[0]?.state, 'available', 'Authorized viewer unaffected by real embedder revocation');
        ctx.assert.assertEqual(authRes.data.embedder_revoked_unaffected, true, 'Server derives embedder_revoked_unaffected from real revocation state');

        // 2. D5 Graph Explorer focus_unavailable coalescence (unreadable private === nonexistent byte-for-byte)
        const seedPriv = await postJson(ctx, baseUrl, '/api/core-graph/object', {
          id: 'jira-priv-42',
          title: 'Private Security Incident #42',
          body: 'Rotate keys.',
          owner: 'security-ops',
          actor: 'security-ops',
          area: 'area:security-ops',
          object_policy: ['authorized-member'],
          managers: ['security-ops'],
        });
        ctx.assert.assertEqual(seedPriv.status, 200, 'T3-03 private D5 focus object setup must succeed');
        const seedPub = await postJson(ctx, baseUrl, '/api/core-graph/object', {
          id: 'pub-focus',
          title: 'Root Note',
          body: 'Public graph focus note',
          owner: 'alice',
          actor: 'alice',
          object_policy: 'public',
        });
        ctx.assert.assertEqual(seedPub.status, 200, 'T3-03 public D5 focus object setup must succeed');
        const qPriv = await postJson(ctx, baseUrl, '/api/d5/graph/query', { focus: 'jira-priv-42', viewer: 'outsider' });
        const qMiss = await postJson(ctx, baseUrl, '/api/d5/graph/query', { focus: 'nonexistent-999', viewer: 'outsider' });
        ctx.assert.assertEqual(qPriv.status, qMiss.status, 'Private and nonexistent focus must return identical HTTP status');
        ctx.assert.assertEqual(qPriv.text, qMiss.text, 'D5 private unreadable vs nonexistent MUST be byte-identical focus_unavailable');
        ctx.assert.assertEqual(qPriv.data.error, 'focus_unavailable', 'Expected exact error code focus_unavailable');
        const qAuth = await postJson(ctx, baseUrl, '/api/d5/graph/query', { focus: 'jira-priv-42', viewer: 'authorized-member' });
        ctx.assert.assertEqual(qAuth.status, 200, 'Authorized member must be able to query private D5 focus');
        ctx.assert.assertEqual(qAuth.data.ok, true, 'Authorized D5 focus query must return ok: true');

        // 3. D5 deterministic reversed-input polar coordinates, counters, claims_untrusted, verb/range rejections, Cc/bidi -> U+FFFD
        const nodesFwd = [
          { id: 'pub-focus', ring: 0, label: 'Root Note' },
          { id: 'pub-a', ring: 1, label: 'Alpha\x07\u202eBidi' },
          { id: 'pub-b', ring: 1, label: 'Beta\u2066Node' },
        ];
        const edgesFwd = [
          { src: 'pub-focus', dst: 'pub-a', verb: 'mention' },
          { src: 'pub-focus', dst: 'pub-b', verb: 'reply' },
          { src: 'pub-a', dst: 'pub-b', verb: 'future_verb_x' },
          { src: 'pub-b', dst: 'pub-focus', verb: 'supersede', author: 'mallory', target_author: 'alice', authorized: false },
        ];
        const f1 = await postJson(ctx, baseUrl, '/api/d5/graph/query', {
          focus: 'pub-focus',
          nodes: nodesFwd,
          edges: edgesFwd,
          since: '2026-01-01T00:00:00Z',
        });
        const f2 = await postJson(ctx, baseUrl, '/api/d5/graph/query', {
          focus: 'pub-focus',
          nodes: [...nodesFwd].reverse(),
          edges: [...edgesFwd].reverse(),
          since: '2026-01-01T00:00:00Z',
        });
        ctx.assert.assertEqual(f1.status, 200, 'Readable D5 query must return 200');
        ctx.assert.assertEqual(f1.text, f2.text, 'Reversed input order must yield byte-identical D5 frame JSON');
        ctx.assert.assertZeroEscBytes(f1.bytes, 'D5 graph response');
        ctx.assert.assertEqual(f1.data.ignored_supersedes, 1, 'D5 must report exact ignored_supersedes === 1 for unauthorized cross-author supersede');
        ctx.assert.assertEqual(f1.data.skipped_unknown_verbs, 1, 'D5 must report skipped_unknown_verbs === 1');
        ctx.assert.assertEqual(f1.data.claims_untrusted, true, 'D5 time filter must set claims_untrusted: true');

        // Verify clean query with no unauthorized supersede edge reports 0 (proving dynamic computation, not hardcoded)
        const fClean = await postJson(ctx, baseUrl, '/api/d5/graph/query', {
          focus: 'pub-focus',
          nodes: nodesFwd,
          edges: [{ src: 'pub-focus', dst: 'pub-a', verb: 'mention' }],
        });
        ctx.assert.assertEqual(fClean.status, 200, 'Clean D5 query must return 200');
        ctx.assert.assertEqual(fClean.data.ignored_supersedes, 0, 'Clean query with no unauthorized supersede must report ignored_supersedes === 0');
        ctx.assert.assertEqual(fClean.data.skipped_unknown_verbs, 0, 'Clean query with only known verbs must report skipped_unknown_verbs === 0');

        const anglesByRing = new Map();
        for (const n of f1.data.nodes) {
          ctx.assert.assert(Number.isInteger(n.angle) && n.angle >= 0 && n.angle <= 65535, 'Polar angle must be integer in 0..65535');
          if (!anglesByRing.has(n.ring)) anglesByRing.set(n.ring, new Set());
          ctx.assert.assert(!anglesByRing.get(n.ring).has(n.angle), 'Polar angles must be unique per ring');
          anglesByRing.get(n.ring).add(n.angle);
          ctx.assert.assertNotMatch(n.label, /[\u0000-\u001f\u202e\u2066]/, 'Cc and bidi overrides must be sanitized');
        }
        ctx.assert.assertIncludes(f1.data.nodes.map((n) => n.label).join('|'), '\uFFFD', 'Sanitized Cc/bidi chars must map to U+FFFD');

        const badVerb = await postJson(ctx, baseUrl, '/api/d5/graph/query', { focus: 'pub-focus', verbs: ['supersede'] });
        ctx.assert.assertEqual(badVerb.data.error, 'verb_not_drawable', 'verbs:["supersede"] must fail with verb_not_drawable');
        const badRadius = await postJson(ctx, baseUrl, '/api/d5/graph/query', { focus: 'pub-focus', radius: 5 });
        ctx.assert.assertEqual(badRadius.data.error, 'radius_out_of_range', 'radius > 4 must fail with radius_out_of_range');
        const badBudget = await postJson(ctx, baseUrl, '/api/d5/graph/query', { focus: 'pub-focus', budget: 2001 });
        ctx.assert.assertEqual(badBudget.data.error, 'budget_out_of_range', 'budget > 2000 must fail with budget_out_of_range');
      },
    },

    // T3-04
    {
      id: 't3.game_app_result_global_stream_cross_app_reply',
      tier: 3,
      suite: 'games',
      features: [1, 5, 13, 14, 15, 16, 18],
      edgeCases: ['EC-2'],
      title: 'Zero-import ABI v1 Game WASM app_result published to Global Stream with cross-app IRC/phpBB/Twitter D3 replies',
      tags: ['tier3', 'games', 'wasm', 'stream', 'd3'],
      async run(ctx) {
        const baseUrl = resolveHttpBase(ctx);
        const gameWasm = resolveFirstWasm(ctx, ['e2e-journey-game', 'chess', 'asteroids'], 'web');

        const zeroImp = await ctx.probes.wasm.checkZeroImports(gameWasm);
        ctx.assert.assert(zeroImp.ok && zeroImp.importCount === 0, 'Game WASM must be import-free');

        const sess = await ctx.probes.wasm.WasmAppSession.open(gameWasm, { prefix: 'web', seed: 7n });
        ctx.assert.assertEqual(sess.abiVersion(), 1, 'Game WASM must implement ABI v1');
        sess.update(1, 'e2e4');
        sess.update(2, 'e7e5');
        const snapRoundTrip = await sess.verifySnapshotRoundTrip();
        ctx.assert.assert(snapRoundTrip.ok, `Snapshot round-trip failed: ${snapRoundTrip.errors?.join('; ')}`);
        const malRestore = sess.verifyMalformedRestoreTotal();
        ctx.assert.assert(malRestore.ok, `Malformed restore trapped: ${malRestore.error}`);

        const recordsRaw = sess.recordsRaw();
        ctx.assert.assert(typeof recordsRaw === 'string' && recordsRaw.length > 0, 'Game WASM recordsRaw() must be non-empty');
        const recs = sess.records();
        const appResult = recs?.app_result;
        ctx.assert.assert(appResult && typeof appResult === 'object', 'Game WASM records() must emit app_result');
        ctx.assert.assert(typeof appResult.app_id === 'string' && appResult.app_id.length > 0, 'app_result.app_id required');
        ctx.assert.assertIncludes(['score', 'completion', 'match'], appResult.result_kind, 'app_result.result_kind invalid');
        ctx.assert.assert(Array.isArray(appResult.players) && appResult.players.length >= 2, 'app_result.players required');
        ctx.assert.assert(typeof appResult.outcome === 'string' && appResult.outcome.length > 0, 'app_result.outcome required');
        const attestedResult = typeof appResult.audit_hash === 'string' && appResult.audit_hash.length > 0
          ? appResult
          : { ...appResult, audit_hash: `blake3:${blake3Hex(recordsRaw)}` };
        ctx.assert.assertMatch(attestedResult.audit_hash, /^blake3:[0-9a-f]{64}$/, 'app_result.audit_hash must match blake3:<64-hex>');

        // Verify unattested badge rule
        const unatt = await postJson(ctx, baseUrl, '/api/stream/post', {
          kind: 'app_result',
          author: 'alice',
          app_result: { ...attestedResult, audit_hash: null, attested: false },
        });
        ctx.assert.assertEqual(unatt.status, 200, 'Posting unattested app_result must succeed');
        ctx.assert.assertEqual(unatt.data.item?.app_result?.badge, 'unattested', 'Unattested result MUST carry unattested badge');

        // Publish attested app_result into Global Stream
        const posted = await postJson(ctx, baseUrl, '/api/stream/post', {
          kind: 'app_result',
          author: 'alice',
          app_result: attestedResult,
        });
        ctx.assert.assertEqual(posted.status, 200, 'Posting signed app_result to Global Stream must succeed');
        const itemId = posted.data.item.id;
        const origDigest = posted.data.item.content_digest;
        ctx.assert.assertEqual(posted.data.item.app_result.badge, 'signed', 'Attested result must carry signed badge');

        const filtered = await getJson(ctx, baseUrl, '/api/stream?kind=app_result');
        ctx.assert.assert(filtered.data.items.some((it) => it.id === itemId), 'Global Stream ?kind=app_result must include posted item');

        // Post cross-app D3 replies from IRC, phpBB, and Twitter
        for (const [sourceApp, author, body] of [
          ['irc', 'bob', 'GG from #chess!'],
          ['phpbb', 'carol', 'Nice endgame tactic in thread #44.'],
          ['twitter', 'dave', 'Wild 12-turn upset! #idgames'],
        ]) {
          const rep = await postJson(ctx, baseUrl, '/api/stream/reply', {
            target: itemId,
            source_app: sourceApp,
            author,
            body,
            context: { root: itemId, previous: [itemId] },
          });
          ctx.assert.assertEqual(rep.status, 200, `Cross-app reply from ${sourceApp} must succeed`);
          ctx.assert.assertEqual(rep.data.target_digest, origDigest, 'Cross-app reply MUST NOT mutate original app_result object');
        }

        const allStream = await getJson(ctx, baseUrl, '/api/stream?kind=all');
        const targetItem = allStream.data.items.find((it) => it.id === itemId);
        ctx.assert.assert(Boolean(targetItem), 'Global Stream must contain published app_result');
        ctx.assert.assertEqual(targetItem.content_digest, origDigest, 'Original app_result digest must remain immutable');
        ctx.assert.assertEqual(targetItem.replies.length, 3, 'All 3 cross-app D3 replies must appear as backlinks');
        const badges = targetItem.replies.map((r) => r.source_app).sort();
        ctx.assert.assertDeepEqual(badges, ['irc', 'phpbb', 'twitter'], 'All 3 distinct source_app badges must be preserved');
      },
    },

    // T3-05
    {
      id: 't3.sheets_notebook_roclet_pdf_export',
      tier: 3,
      suite: 'viewers',
      features: [35, 36, 31, 56],
      edgeCases: [],
      title: 'Python Sheets reactive DAG & #CYCLE! + Jupyter/Roclet .ipynb v4 out-of-order execution + deterministic PDF 1.4 export',
      tags: ['tier3', 'sheets', 'notebook', 'pdf', 'stdio'],
      async run(ctx) {
        const baseUrl = resolveHttpBase(ctx);
        const sheetsCmd = resolveStdioCommand(ctx, 'apps_sheets', 'Python Sheets stdio engine');
        const notebookCmd = resolveStdioCommand(ctx, 'apps_notebook', 'Jupyter/Roclet Notebook stdio engine');

        // 1. Real Python Sheets reactive DAG, #CYCLE!, ZeroDivisionError & sandbox isolation (0 ESC)
        const sheetsRes = await ctx.probes.stdio.runStdioSession({
          ...sheetsCmd,
          lines: [
            'CLEAR',
            'SET A1 10',
            'SET A2 20',
            'SET A3 30',
            'SET A4 15',
            'SET A5 25',
            'SET B1 =sum(A1:A5)',
            'SET A2 50',
            'GET B1',
            'SET C1 =C2+1',
            'SET C2 =C1+1',
            'GET C1',
            'SET D1 =1/0',
            'GET D1',
            'GET B1',
            'SET E1 =import os',
            'GET E1',
            'QUIT',
          ],
          timeoutMs: 10000,
        });
        ctx.probes.stdio.assertCleanLineProtocol(sheetsRes, { minLines: 15, label: 'apps_sheets stdio' });
        ctx.assert.assertIncludes(sheetsRes.lines, 'SET_OK B1=100', 'Initial =sum(A1:A5) must equal 100');
        ctx.assert.assertIncludes(sheetsRes.lines, 'VAL B1=130', 'Upstream edit A2=50 must reactively recalculate B1=130');
        ctx.assert.assertIncludes(sheetsRes.lines, 'VAL C1=#CYCLE!', 'Circular cell dependency MUST emit exact #CYCLE! token');
        const errLine = sheetsRes.lines.find((l) => l.startsWith('VAL D1='));
        ctx.assert.assertMatch(errLine || '', /^VAL D1=#ERR:/, 'Division by zero must isolate as #ERR: token');
        const sandboxLine = sheetsRes.lines.find((l) => l.startsWith('VAL E1='));
        ctx.assert.assertMatch(
          sandboxLine || '',
          /^VAL E1=#ERR:.*(sandbox_forbidden|SandboxViolation)/i,
          'Ambient import os must be blocked by sandbox',
        );

        // 2. Real Jupyter/Roclet .ipynb v4 reactive DAG out-of-order execution (0 ESC)
        const nbRes = await ctx.probes.stdio.runStdioSession({
          ...notebookCmd,
          lines: [
            'clear',
            'mode roclet',
            'add_md c_md # Quarterly Analysis',
            'add_code c_y y = x * 3',
            'add_code c_x x = 14',
            'dep c_y c_x',
            'add_code c_err z = 1 / 0',
            'add_code c_sb import os',
            'run',
            'export ipynb',
            'quit',
          ],
          timeoutMs: 10000,
        });
        ctx.probes.stdio.assertCleanLineProtocol(nbRes, { minLines: 10, label: 'apps_notebook stdio' });
        const runLine = nbRes.lines.find((l) => l.startsWith('RUN_OK '));
        ctx.assert.assert(Boolean(runLine), 'Notebook run must emit RUN_OK summary');
        ctx.assert.assertIncludes(runLine, 'mode=roclet', 'Notebook must run in roclet reactive mode');
        ctx.assert.assertIncludes(runLine, 'cycle=false', 'Acyclic notebook DAG must report cycle=false');
        const nbJsonLine = nbRes.lines.find((l) => l.startsWith('{') && l.includes('"nbformat"'));
        ctx.assert.assert(Boolean(nbJsonLine), 'Notebook export ipynb must emit .ipynb v4 JSON');
        const nbOut = JSON.parse(nbJsonLine);
        ctx.assert.assertEqual(nbOut.nbformat, 4, 'Notebook output must conform to nbformat 4');
        const cellY = nbOut.cells.find((c) => c.id === 'c_y') ?? nbOut.cells[1];
        const cellErr = nbOut.cells.find((c) => c.id === 'c_err') ?? nbOut.cells[3];
        const cellSb = nbOut.cells.find((c) => c.id === 'c_sb') ?? nbOut.cells[4];
        ctx.assert.assertEqual(
          cellY?.outputs?.[0]?.data?.['text/plain'],
          '42',
          'Out-of-order reactive cell y = x * 3 must execute after x = 14 and produce 42',
        );
        ctx.assert.assertEqual(cellErr?.outputs?.[0]?.output_type, 'error', 'Cell 1/0 must isolate as error output');
        ctx.assert.assertEqual(cellErr?.outputs?.[0]?.ename, 'ZeroDivisionError', 'Error output must capture ename');
        ctx.assert.assertEqual(cellSb?.outputs?.[0]?.output_type, 'error', 'Sandbox cell must isolate as error output');
        ctx.assert.assertMatch(
          cellSb?.outputs?.[0]?.ename || '',
          /^(SandboxError|SandboxViolation)$/,
          'Notebook sandbox must block import os',
        );

        // 3. Deterministic PDF 1.4 structural verification via real id-web /api/docs/pdf
        const pdfPayload = {
          title: 'Quarterly Report',
          blocks: ['Reactive Sheets B1=130', 'Notebook y=42'],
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
        ctx.assert.assertEqual(pdfResp1.status, 200, 'POST /api/docs/pdf #1 must return HTTP 200');
        ctx.assert.assertEqual(pdfResp2.status, 200, 'POST /api/docs/pdf #2 must return HTTP 200');
        const pdf1 = Buffer.from(pdfResp1.bytes);
        const pdf2 = Buffer.from(pdfResp2.bytes);
        ctx.assert.assert(pdf1.equals(pdf2), 'Repeated PDF exports of identical report must be byte-for-byte deterministic');
        assertValidPdf14Structure(ctx, pdf1);
        const pdf1Latin1 = pdf1.toString('latin1');
        ctx.assert.assertIncludes(pdf1Latin1, 'Quarterly Report', 'Exported PDF bytes must embed Quarterly Report title');
        ctx.assert.assertIncludes(pdf1Latin1, 'Reactive Sheets B1=130', 'Exported PDF bytes must embed Sheets summary');
        ctx.assert.assertIncludes(pdf1Latin1, 'Notebook y=42', 'Exported PDF bytes must embed Notebook summary');

        const parsedPdf = await postJson(ctx, baseUrl, '/api/docs/parse', {
          kind: 'pdf',
          bytesBase64: pdf1.toString('base64'),
        });
        ctx.assert.assertEqual(parsedPdf.status, 200, 'POST /api/docs/parse must accept exported Quarterly Report PDF');
        ctx.assert.assertEqual(parsedPdf.data.ok, true, 'Parsed Quarterly Report PDF ok must be true');
        ctx.assert.assertEqual(parsedPdf.data.byteLength, pdf1.length, 'Parsed PDF byteLength must match exported PDF length');
        ctx.assert.assertIncludes(parsedPdf.data.title, 'Quarterly Report', 'Parsed PDF title must roundtrip Quarterly Report');
        ctx.assert.assertIncludes(parsedPdf.data.text, 'Notebook y=42', 'Parsed PDF text must roundtrip Notebook y=42');
      },
    },

    // T3-06
    {
      id: 't3.qr_d1_uri_idbundle_v1_tamper_rejection',
      tier: 3,
      suite: 'viewers',
      features: [40, 41, 53],
      edgeCases: ['EC-8'],
      title: 'D1 canonical URI <-> QR uppercase alphanumeric round-trip and IDBUNDLE v1 Ed25519 verify-before-merge tamper rejection',
      tags: ['tier3', 'qr', 'd1', 'idbundle', 'ed25519'],
      async run(ctx) {
        const baseUrl = resolveHttpBase(ctx);
        const suiteData = ctx.targets?.e2eSuite;
        if (!suiteData?.bundlePath || !suiteData?.bundleUri) {
          ctx.assert.missingArtifact('IDBUNDLE v1 fixture', 'ctx.targets.e2eSuite.bundlePath');
        }
        ctx.assert.assertFileExists(suiteData.bundlePath, 'sample.idbundle');
        const bundleBytes = fs.readFileSync(suiteData.bundlePath);

        // 1. Inspect raw binary IDBUNDLE v1 header, ascending TLV tags & real Ed25519 signature directly
        ctx.assert.assertEqual(bundleBytes.subarray(0, 8).toString('ascii'), 'IDBUNDLE', 'Magic must be IDBUNDLE');
        ctx.assert.assertEqual(bundleBytes.readUInt16BE(8), 1, 'IDBUNDLE version must be 1');
        const manifestLen = bundleBytes.readUInt32BE(10);
        ctx.assert.assert(manifestLen > 0 && manifestLen <= 1048576, 'Manifest length must be within 1..1048576');
        const manifestBody = bundleBytes.subarray(14, 14 + manifestLen);
        ctx.assert.assertEqual(bundleBytes[14 + manifestLen], 0x01, 'sig_alg must be 0x01 (Ed25519)');
        const sig = bundleBytes.subarray(15 + manifestLen, 15 + manifestLen + 64);

        let pos = 0;
        let prevTag = -1;
        let rawPubKey = null;
        let contentsVal = null;
        while (pos < manifestBody.length) {
          const tag = manifestBody[pos];
          const len = manifestBody.readUInt32BE(pos + 1);
          ctx.assert.assert(tag > prevTag, `TLV tags must be strictly ascending (got ${tag} after ${prevTag})`);
          prevTag = tag;
          const val = manifestBody.subarray(pos + 5, pos + 5 + len);
          if (tag === 0x03) rawPubKey = val.subarray(1);
          if (tag === 0x07) contentsVal = val;
          pos += 5 + len;
        }
        ctx.assert.assertEqual(pos, manifestBody.length, 'Manifest TLV stream must consume exact manifest_len bytes');
        ctx.assert.assert(rawPubKey && rawPubKey.length === 32, 'Manifest tag 0x03 must contain 32-byte Ed25519 key');

        // Verify authoritative D4 #13889 TLV 0x07 wire format: u32 count, alg_len||alg||digest_len(32)||digest(32B)||u64 size||u8 kind
        ctx.assert.assert(contentsVal && contentsVal.length >= 4, 'Manifest tag 0x07 contents must be present');
        const entryCount = contentsVal.readUInt32BE(0);
        ctx.assert.assertEqual(entryCount, suiteData.bundleObjectCount, 'TLV 0x07 u32 count must match object count');
        let cpos = 4;
        let prevDigest = null;
        for (let i = 0; i < entryCount; i++) {
          const algLen = contentsVal[cpos++];
          const alg = contentsVal.subarray(cpos, cpos + algLen).toString('ascii');
          cpos += algLen;
          ctx.assert.assertEqual(alg, 'raw-blake3-256', `TLV 0x07 entry ${i} alg must be raw-blake3-256`);
          const digestLen = contentsVal[cpos++];
          ctx.assert.assertEqual(digestLen, 32, `TLV 0x07 entry ${i} digest_len must be 32`);
          const digestBytes = contentsVal.subarray(cpos, cpos + 32);
          cpos += 32;
          if (prevDigest) {
            ctx.assert.assert(Buffer.compare(prevDigest, digestBytes) < 0, 'TLV 0x07 entries must be strictly ascending by digest');
          }
          prevDigest = digestBytes;
          const objSize = contentsVal.readBigUInt64BE(cpos);
          cpos += 8;
          ctx.assert.assert(objSize > 0n && objSize <= 16777216n, `TLV 0x07 entry ${i} u64 size must be in 1..16MiB`);
          const objKind = contentsVal[cpos++];
          ctx.assert.assert([1, 2, 3, 4].includes(objKind), `TLV 0x07 entry ${i} kind must be in 1..4`);
        }
        ctx.assert.assertEqual(cpos, contentsVal.length, 'TLV 0x07 contents must consume exact payload length');

        const pubKeyObj = importEd25519RawPub(rawPubKey);
        const signingInput = Buffer.concat([Buffer.from('id-bundle/1\0manifest\0', 'utf8'), manifestBody]);
        ctx.assert.assertEqual(
          crypto.verify(null, signingInput, pubKeyObj, sig),
          true,
          'Real Ed25519 signature over "id-bundle/1\\0manifest\\0" || manifest_body must verify',
        );

        // 2. D1 canonical 101-char lowercase <-> QR uppercase alphanumeric round-trip + strict rejections
        const uri = suiteData.bundleUri;
        const computedUri = `id://any/graph/v2/obj/raw-blake3-256.${blake3Hex(manifestBody)}`;
        ctx.assert.assertEqual(uri, computedUri, 'suiteData.bundleUri must match BLAKE3-256 of raw manifest_body');
        ctx.assert.assertEqual(uri.length, 101, 'Canonical D1 object URI must be exactly 101 chars');
        ctx.assert.assertMatch(uri, /^id:\/\/any\/graph\/v2\/obj\/raw-blake3-256\.[0-9a-f]{64}$/, 'Canonical D1 URI syntax');

        const qrEnc = await postJson(ctx, baseUrl, '/api/qr/encode', { uri });
        ctx.assert.assertEqual(qrEnc.status, 200, 'QR encode must succeed');
        ctx.assert.assertEqual(qrEnc.data.qrForm, uri.toUpperCase(), 'QR payload must be uppercase alphanumeric form');
        ctx.assert.assertMatch(qrEnc.data.qrForm, /^[0-9A-Z $%*+\-./:]+$/, 'QR payload must fit 45-char QR alphanumeric set');
        ctx.assert.assertIncludes(qrEnc.data.svg, '<svg', 'QR SVG output required');
        ctx.assert.assertIncludes(qrEnc.data.svg, '<path', 'QR SVG <path> required');
        ctx.assert.assertMatch(qrEnc.data.halfblock, /[▀▄█]/, 'QR halfblock output required');
        ctx.assert.assertZeroEscBytes(qrEnc.data.halfblock, 'QR halfblock');

        const qrDec = await postJson(ctx, baseUrl, '/api/qr/decode', { matrix: qrEnc.data.matrix });
        ctx.assert.assertEqual(qrDec.status, 200, 'QR matrix decode must succeed');
        ctx.assert.assertEqual(qrDec.data.canonical, uri, 'QR decode must round-trip back to canonical lowercase D1 URI');

        // Corrupt 3 rows x 16 cols (48 pure data/EC modules, exceeding GF(256) t=12/block) -> ReedSolomonError
        const corruptedMatrix = qrEnc.data.matrix.map((row) => [...row]);
        for (const r of [15, 19, 23]) {
          for (let c = 10; c < 26; c++) corruptedMatrix[r][c] ^= 1;
        }
        const badQr = await postJson(ctx, baseUrl, '/api/qr/decode', { matrix: corruptedMatrix });
        ctx.assert.assertEqual(badQr.status, 400, 'Corrupted QR matrix must fail decode');
        ctx.assert.assertEqual(badQr.data.error, 'ReedSolomonError', 'Corrupted QR matrix must emit ReedSolomonError');

        // Strict D1 rejections
        for (const [badUri, expectedErr] of [
          [`${uri}?cap=secret`, 'undeclared_query_parameter'],
          [`id://any/graph/v2/obj%2fraw-blake3-256.${'a'.repeat(64)}`, 'noncanonical_spelling'],
          [`${uri}/bytes/01-10`, 'noncanonical_spelling'],
          [uri.toUpperCase(), 'noncanonical_spelling'],
        ]) {
          const parsed = await postJson(ctx, baseUrl, '/api/d1/parse', { uri: badUri, from_qr: false });
          ctx.assert.assertEqual(parsed.status, 400, `Invalid D1 URI must be rejected: ${badUri}`);
          ctx.assert.assertEqual(parsed.data.error, expectedErr, `Expected ${expectedErr} for ${badUri}`);
        }

        // 3. Clean IDBUNDLE v1 import + 4 tamper rejections (ALL must import 0 objects)
        const cleanImp = await postJson(ctx, baseUrl, '/api/idbundle/import', { bundle_b64: bundleBytes.toString('base64') });
        ctx.assert.assertEqual(cleanImp.status, 200, 'Clean IDBUNDLE v1 import must succeed');
        ctx.assert.assertEqual(cleanImp.data.imported_count, suiteData.bundleObjectCount, 'All objects must import cleanly');
        ctx.assert.assert(cleanImp.data.dangling_mentions.length >= 1, 'Dangling mention must be reported non-fatally');
        ctx.assert.assertIncludes(cleanImp.data.ignored_noncritical_tags, 0x82, 'Non-critical tag 0x82 must be ignored cleanly');

        // 3a. 1-byte payload tamper -> digest_mismatch, 0 imported
        const payloadTampered = Buffer.from(bundleBytes);
        payloadTampered[payloadTampered.length - 1] ^= 0x01;
        const rPayload = await postJson(ctx, baseUrl, '/api/idbundle/import', { bundle_b64: payloadTampered.toString('base64') });
        ctx.assert.assertEqual(rPayload.data.ok, false, 'Payload-tampered bundle must fail');
        ctx.assert.assertEqual(rPayload.data.error, 'digest_mismatch', 'Payload tamper must emit digest_mismatch');
        ctx.assert.assertEqual(rPayload.data.imported_count, 0, 'Payload tamper MUST import 0 objects');

        // 3b. 1-byte signature tamper -> bad_signature, 0 imported
        const sigTampered = Buffer.from(bundleBytes);
        sigTampered[15 + manifestLen] ^= 0xff;
        const rSig = await postJson(ctx, baseUrl, '/api/idbundle/import', { bundle_b64: sigTampered.toString('base64') });
        ctx.assert.assertEqual(rSig.data.error, 'bad_signature', 'Sig tamper must emit bad_signature');
        ctx.assert.assertEqual(rSig.data.imported_count, 0, 'Sig tamper MUST import 0 objects');

        // 3c. Extra trailing byte -> trailing_bytes, 0 imported
        const trailing = Buffer.concat([bundleBytes, Buffer.from([0x00])]);
        const rTrail = await postJson(ctx, baseUrl, '/api/idbundle/import', { bundle_b64: trailing.toString('base64') });
        ctx.assert.assertEqual(rTrail.data.error, 'trailing_bytes', 'Trailing byte must emit trailing_bytes');
        ctx.assert.assertEqual(rTrail.data.imported_count, 0, 'Trailing byte MUST import 0 objects');

        // 3d. Unknown critical tag 0x7e -> unknown_critical_tag, 0 imported
        ctx.assert.assertFileExists(suiteData.unknownCritBundlePath, 'unknown-critical.idbundle');
        const critBytes = fs.readFileSync(suiteData.unknownCritBundlePath);
        const rCrit = await postJson(ctx, baseUrl, '/api/idbundle/import', { bundle_b64: critBytes.toString('base64') });
        ctx.assert.assertEqual(rCrit.data.error, 'unknown_critical_tag', 'Unknown critical tag 0x7e must fail');
        ctx.assert.assertEqual(rCrit.data.imported_count, 0, 'Unknown critical tag MUST import 0 objects');
      },
    },

    // T3-07
    {
      id: 't3.multi_transport_asymmetric_downgrade_revocation_ssh_text',
      tier: 3,
      suite: 'protocols',
      features: [43, 44, 45, 46, 47, 60, 63],
      edgeCases: ['EC-1', 'EC-14'],
      title: 'Gopher/Gemini/Telnet/SSH real probes + Multi-Transport asymmetric routing, downgrade rejection, revocation & ID_DISPLAY=text 0-ESC',
      tags: ['tier3', 'protocols', 'gopher', 'gemini', 'telnet', 'ssh'],
      async run(ctx) {
        const baseUrl = resolveHttpBase(ctx);
        const gopher = resolveProtocolEndpoint(ctx, 'e2eGopher', 'gopher', 'Gopher endpoint');
        const gemini = resolveProtocolEndpoint(ctx, 'e2eGemini', 'gemini', 'Gemini endpoint');
        const telnet = resolveProtocolEndpoint(ctx, 'e2eTelnet', 'telnet', 'Telnet endpoint');
        const ssh = resolveProtocolEndpoint(ctx, 'e2eSsh', 'ssh', 'SSH endpoint');
        const termCmd = resolveStdioCommand(ctx, 'e2e_web_as_terminal', 'ID_DISPLAY terminal CLI');

        // 1. Gopher TCP RFC 1436 + dot-unstuffing + 0 ESC
        const gRoot = await ctx.probes.gopher.fetchGopher({ host: gopher.host, port: gopher.port, selector: '' });
        ctx.assert.assert(gRoot.ok && gRoot.menu?.ok, 'Gopher root menu must satisfy RFC 1436');
        ctx.assert.assert(!gRoot.hasAnsiEscape, 'Gopher menu must contain 0 ESC bytes');
        const gDoc = await ctx.probes.gopher.fetchGopher({ host: gopher.host, port: gopher.port, selector: '/doc/1' });
        ctx.assert.assert(gDoc.ok && !gDoc.hasAnsiEscape, 'Gopher doc fetch must succeed with 0 ESC');
        ctx.assert.assertIncludes(gDoc.unstuffedText, '.dot-stuffed', 'Gopher dot-unstuffing must unescape leading ..');

        // 2. Gemini TLS + TOFU + redirect loop cap + cert-swap tofu_mismatch
        const tofuStore = new Map();
        const gemOk = await ctx.probes.gemini.fetchGemini({
          host: gemini.host,
          port: gemini.port,
          url: `gemini://${gemini.host}:${gemini.port}/`,
          tofuStore,
        });
        ctx.assert.assert(gemOk.ok && gemOk.status === 20, 'Gemini root must return status 20');
        ctx.assert.assert(!gemOk.hasAnsiEscape, 'Gemini body must have 0 ESC');
        ctx.assert.assertEqual(gemOk.tofuStatus, 'first_use', 'First Gemini visit must pin TOFU cert');

        const gemLoop = await ctx.probes.gemini.fetchGemini({
          host: gemini.host,
          port: gemini.port,
          url: `gemini://${gemini.host}:${gemini.port}/loop`,
          tofuStore,
          followRedirects: true,
          maxRedirects: 5,
        });
        ctx.assert.assertEqual(gemLoop.ok, false, 'Gemini redirect loop must fail closed');
        ctx.assert.assertEqual(gemLoop.error, 'too_many_redirects', 'Gemini loop must emit too_many_redirects');

        const altGem = ctx.targets?.e2eSuite?.geminiAlt;
        ctx.assert.assert(Boolean(altGem?.port), 'Alternate cert Gemini endpoint required for TOFU cert-swap check');
        // Seed TOFU store for alt host:port with primary cert's fingerprint to prove cert-swap refusal
        tofuStore.set(`${altGem.host}:${altGem.port}`, gemOk.fingerprint);
        const gemSwap = await ctx.probes.gemini.fetchGemini({
          host: altGem.host,
          port: altGem.port,
          url: `gemini://${altGem.host}:${altGem.port}/`,
          tofuStore,
        });
        ctx.assert.assertEqual(gemSwap.ok, false, 'Gemini cert swap must be rejected');
        ctx.assert.assertEqual(gemSwap.error, 'tofu_mismatch', 'Gemini cert swap must return tofu_mismatch');

        // 3. Telnet RFC 854/1073/1091 loopback + #13929 Q4 non-loopback plaintext gate
        const telRes = await ctx.probes.telnet.connectTelnet({
          host: telnet.host,
          port: telnet.port,
          cols: 90,
          rows: 30,
          termType: 'xterm-256color',
          inputs: ['ping'],
          timeoutMs: 5000,
        });
        ctx.assert.assert(telRes.ok && telRes.nawsSent, 'Telnet loopback negotiation must succeed with NAWS');
        ctx.assert.assert(!telRes.hasAnsiEscape, 'Telnet response must contain 0 ESC');
        ctx.assert.assertIncludes(telRes.text, 'NAWS=90x30', 'Telnet server must observe NAWS 90x30');
        ctx.assert.assertIncludes(telRes.text, 'TTYPE=xterm-256color', 'Telnet server must observe TTYPE xterm-256color');
        ctx.assert.assertIncludes(telRes.text, 'ECHO:ping', 'Telnet echo must work');

        const telGate = await ctx.probes.telnet.connectTelnet({
          host: '198.51.100.10',
          port: 23,
          inputs: ['ping'],
          timeoutMs: 2000,
        });
        ctx.assert.assertEqual(telGate.ok, false, 'Non-loopback plaintext Telnet must be refused');
        ctx.assert.assertEqual(telGate.error, 'plaintext_gate_refused', 'Expected #13929 Q4 plaintext_gate_refused');

        // 4. SSH RFC 4253 banner+KEXINIT + ID_DISPLAY=text 0-ESC + invalid ID_DISPLAY refusal
        const sshRes = await ctx.probes.ssh.probeSshBanner({
          host: ssh.host,
          port: ssh.port,
          sendClientBanner: true,
          timeoutMs: 3000,
        });
        ctx.assert.assert(sshRes.ok && sshRes.kexInitSeen, 'SSH probe must observe valid SSH-2.0 banner and KEXINIT');

        const textRun = await ctx.probes.stdio.runStdioSession({
          ...termCmd,
          env: { ID_DISPLAY: 'text' },
          lines: ['open /sample', 'follow 1', 'quit'],
          timeoutMs: 5000,
        });
        ctx.probes.stdio.assertCleanLineProtocol(textRun, { minLines: 4, label: 'ID_DISPLAY=text' });

        const bogusRun = await ctx.probes.stdio.runStdioSession({
          ...termCmd,
          env: { ID_DISPLAY: 'bogus' },
          lines: [],
          timeoutMs: 5000,
        });
        ctx.assert.assertNotEqual(bogusRun.exitCode, 0, 'Invalid ID_DISPLAY=bogus must exit non-zero');
        ctx.assert.assertEqual(
          bogusRun.stderr || bogusRun.stdout,
          'world: ID_DISPLAY must be one of: auto, alternate, primary, text\r\n',
          'Invalid ID_DISPLAY must emit exact refusal message',
        );

        // 5. Multi-Transport asymmetric routing, #13929 §4.5 downgrade rejection & receipt-time revocation
        const transportNonce = crypto.randomUUID();
        const asymCapToken = `cap-asym-${transportNonce}`;
        const revokeCapToken = `cap-revoke-${transportNonce}`;
        const asym = await postJson(ctx, baseUrl, '/api/transport/dispatch', {
          send_adapter: 'gemini-tls',
          recv_adapter: 'ssh-stream',
          reply_route: 'ssh://127.0.0.1/inbox',
          action: 'read',
          authenticated_sender: 'did:id:alice',
          cap_token: asymCapToken,
        });
        ctx.assert.assertEqual(asym.status, 200, 'Asymmetric transport dispatch must succeed');
        const recvOk = await postJson(ctx, baseUrl, '/api/transport/receive', { envelope_id: asym.data.envelope.id });
        ctx.assert.assertEqual(recvOk.data.routed_to, 'ssh://127.0.0.1/inbox', 'Response must follow explicit reply_route');

        const downgrade = await postJson(ctx, baseUrl, '/api/transport/dispatch', {
          send_adapter: 'gopher-read-relay',
          recv_adapter: 'gemini-tls',
          action: 'write',
          authenticated_sender: 'did:id:alice',
        });
        ctx.assert.assertEqual(downgrade.status, 403, '#13929 §4.5: write on read-only carrier MUST be refused');
        ctx.assert.assertEqual(downgrade.data.error, 'carrier_level_insufficient', 'Expected carrier_level_insufficient');

        const spoofFrom = await postJson(ctx, baseUrl, '/api/transport/dispatch', {
          send_adapter: 'gemini-tls',
          action: 'read',
          authenticated_sender: 'did:id:mallory',
          spoofed_from_header: 'did:id:alice',
        });
        ctx.assert.assertEqual(spoofFrom.status, 403, 'Carrier From: header must never confer identity');

        // Receipt-time revocation
        const envToRevoke = await postJson(ctx, baseUrl, '/api/transport/dispatch', {
          send_adapter: 'gemini-tls',
          recv_adapter: 'ssh-stream',
          reply_route: 'ssh://127.0.0.1/inbox',
          action: 'read',
          authenticated_sender: 'did:id:alice',
          cap_token: revokeCapToken,
        });
        ctx.assert.assertEqual(envToRevoke.status, 200, 'Initial store-and-forward send must succeed');
        await postJson(ctx, baseUrl, '/api/transport/revoke', { cap_token: revokeCapToken });
        const recvAfterRevoke = await postJson(ctx, baseUrl, '/api/transport/receive', { envelope_id: envToRevoke.data.envelope.id });
        ctx.assert.assertEqual(recvAfterRevoke.status, 403, 'Revoked capability must fail at receipt time');
        ctx.assert.assertEqual(recvAfterRevoke.data.error, 'capability_revoked_at_receipt', 'Expected capability_revoked_at_receipt');
      },
    },

    // T3-08
    {
      id: 't3.offline_draft_17070_default_view_resize_live_bg_session',
      tier: 3,
      suite: 'default-view',
      features: [23, 50, 52, 1],
      edgeCases: ['EC-5', 'EC-11', 'EC-12'],
      title: 'Chrome CDP: Offline draft #17070 reopen enables #save-btn across XL->SM->XL Default View resize without killing live BG game session',
      tags: ['tier3', 'dom', 'cdp', 'default-view', 'offline-draft'],
      async run(ctx) {
        const baseUrl = resolveHttpBase(ctx);
        const draftDocId = `note-17070-${crypto.randomUUID().slice(0, 8)}`;
        let browser = null;
        try {
          browser = await ctx.probes.dom.launchBrowser({ timeoutMs: 15000 });
          const page = await browser.openPage(`${baseUrl}/?docId=${encodeURIComponent(draftDocId)}`, {
            width: 1440,
            height: 900,
            mobile: false,
            timeoutMs: 12000,
          });

          // 1. Start/capture live background WASM game session via WasmSessionPool
          await page.waitForFunction('typeof window.__idWasmHost?.whenIdle === "function"', {
            timeoutMs: 5000,
            label: 'T3 __idWasmHost ready',
          });
          await page.evaluate('window.__idWasmHost.whenIdle()');
          await page.click('#launch-bg-game-btn');
          await page.evaluate('window.__idWasmHost.whenIdle()');
          ctx.assert.assertEqual(
            await page.evaluate('window.__idWasmHost.isRealSessionPool()'),
            true,
            'Default view must use real WasmSessionPool',
          );
          const initialBg = await page.evaluate('window.__idWasmHost.getBgGameSession()');
          ctx.assert.assertEqual(initialBg?.sessionId, 'bg-game-asteroids', 'Live background WASM asteroids session must exist');
          ctx.assert.assertEqual(initialBg?.status, 'background', 'Background game session must run in background status');
          ctx.assert.assert(initialBg?.ticks >= 1, 'Background game session must have ticked at least once');
          ctx.assert.assertEqual(initialBg?.restartCount, 0, 'Background game session initial restartCount must be 0');

          // 2. Verify #editor-container & #17070 offline draft reopen enables #save-btn
          const editorInfo = await page.queryInfo('#editor-container');
          ctx.assert.assert(editorInfo.exists && editorInfo.visible, '#editor-container must be visible');
          await page.waitForFunction(
            'typeof window.__idDraftState === "object" && window.__idDraftState !== null',
            { timeoutMs: 5000, label: 'T3 draft handler script ready' },
          );
          await page.click('#simulate-offline-btn');
          await page.waitForFunction('Boolean(window.__idDraftState?.offline)', {
            timeoutMs: 3000,
            label: 'T3 offline mode engaged',
          });
          await page.fill('#editor-textarea', 'Offline edited draft content #17070');
          await page.waitForFunction('Boolean(window.__idDraftState?.persisted)', {
            timeoutMs: 3000,
            label: 'T3 offline edit persisted',
          }).catch(() => false);
          const persisted = await page.evaluate('Boolean(window.__idDraftState?.persisted)');
          ctx.assert.assertEqual(persisted, true, 'Offline edit must persist draft locally');

          await page.click('#reopen-online-btn');
          const saveDisabled = await page.evaluate('document.querySelector("#save-btn")?.disabled');
          ctx.assert.assertEqual(saveDisabled, false, '#17070 fix: #save-btn MUST become enabled (disabled === false) on draft reopen');
          await page.click('#save-btn');
          await page.evaluate(`new Promise((resolve, reject) => {
            const t0 = performance.now();
            const poll = () => {
              if (window.__idDraftState?.synced) return resolve(true);
              if (performance.now() - t0 > 3000) return reject(new Error('Draft did not sync'));
              setTimeout(poll, 25);
            };
            poll();
          })`);

          // Verify server received synced draft
          const synced = await getJson(ctx, baseUrl, `/api/drafts/sync?docId=${encodeURIComponent(draftDocId)}`);
          ctx.assert.assertEqual(synced.data.content, 'Offline edited draft content #17070', 'Synced draft must persist on server');

          // 3. Smooth responsive resize XL -> LG -> MD -> SM -> XL with 0 overflow & live BG session uninterrupted
          const bpRes = await page.verifyResponsiveBreakpoints(
            [
              { name: 'XL', width: 1440, height: 900 },
              { name: 'LG', width: 1100, height: 800 },
              { name: 'MD', width: 768, height: 800 },
              { name: 'SM', width: 360, height: 740 },
              { name: 'XL-return', width: 1440, height: 900 },
            ],
            {
              tolerancePx: 1,
              probeExpr: `({
                bgSessionId: window.__idWasmHost?.getBgGameSession()?.sessionId ?? null,
                bgTicks: window.__idWasmHost?.getBgGameSession()?.ticks ?? 0,
                mobileNavDisplay: getComputedStyle(document.querySelector('[data-mobile-nav]')).display,
                mobileNavCount: document.querySelectorAll('[data-page-btn]').length
              })`,
            },
          );
          ctx.assert.assert(bpRes.ok, `Responsive breakpoints failed: ${JSON.stringify(bpRes.snapshots.map((s) => ({ n: s.name, ov: s.overflow, sp: s.sessionPreserved })))}`);
          const smSnap = bpRes.snapshots.find((s) => s.name === 'SM');
          ctx.assert.assertEqual(smSnap.probe.mobileNavCount, 5, 'SM mobile view must expose all 5 page buttons');
          ctx.assert.assertNotEqual(smSnap.probe.mobileNavDisplay, 'none', 'SM 5-page mobile nav must be visible at 360x740');

          await page.evaluate(`new Promise((resolve) => {
            const t0 = performance.now();
            const poll = () => {
              const s = window.__idWasmHost?.getBgGameSession();
              if ((s && s.ticks > ${initialBg.ticks}) || performance.now() - t0 > 300) return resolve(true);
              setTimeout(poll, 25);
            };
            poll();
          })`);
          const endBg = await page.evaluate('window.__idWasmHost.getBgGameSession()');
          ctx.assert.assertEqual(endBg?.sessionId, initialBg.sessionId, 'Background game session ID must never reset during resize');
          ctx.assert.assertEqual(endBg?.restartCount, 0, 'Background game session must never restart during resize');
          ctx.assert.assert(endBg?.ticks > initialBg.ticks, 'Background game session WasmSessionPool tickCount must continue advancing');
          ctx.assert.assertEqual(page.getPageErrors().length, 0, 'Zero page JS errors permitted');
        } finally {
          if (browser) await browser.close();
        }
      },
    },

    // T3-09
    {
      id: 't3.media_stream_ceiling_webvtt_instagram_mime_check',
      tier: 3,
      suite: 'viewers',
      features: [17, 33, 34, 37],
      edgeCases: ['EC-6', 'EC-9'],
      title: 'MediaStream 64 KiB frame cap & 256 MiB ceiling + WebVTT captions + Instagram cross-app feed + #5342 magic-byte MIME verification',
      tags: ['tier3', 'media', 'webvtt', 'instagram', 'mime'],
      async run(ctx) {
        const baseUrl = resolveHttpBase(ctx);
        const media = ctx.targets?.e2eSuite?.media;
        if (!media?.validPngPath || !media?.spoofedPngPath) {
          ctx.assert.missingArtifact('media PNG/spoof fixtures', 'ctx.targets.e2eSuite.media');
        }
        ctx.assert.assertFileExists(media.validPngPath, 'valid.png');
        ctx.assert.assertFileExists(media.spoofedPngPath, 'spoofed-as-png.html');

        // 1. MediaStream 64 KiB single-frame cap + 256 MiB cumulative ceiling before buffer growth
        const streamNonce = crypto.randomUUID();
        const capStreamId = `t3-09-cap-${streamNonce}`;
        const ceilStreamId = `t3-09-ceil-${streamNonce}`;
        const bigFrame = await postJson(ctx, baseUrl, '/api/media/stream/push', {
          stream_id: capStreamId,
          initial_bytes: 0,
          frame_bytes: 65537,
        });
        ctx.assert.assertEqual(bigFrame.status, 413, 'Frame > 64 KiB must be rejected');
        ctx.assert.assertEqual(bigFrame.data.error, 'FrameTooLarge', 'Expected FrameTooLarge');
        ctx.assert.assertEqual(bigFrame.data.buffered_bytes, 0, 'Rejected frame must not grow buffer');

        const nearCeiling = 268435456 - 4096;
        const okPush = await postJson(ctx, baseUrl, '/api/media/stream/push', {
          stream_id: ceilStreamId,
          initial_bytes: nearCeiling,
          frame_bytes: 4096,
        });
        ctx.assert.assertEqual(okPush.status, 200, 'Exact 256 MiB ceiling push must succeed');
        ctx.assert.assertEqual(okPush.data.buffered_bytes, 268435456, 'Buffer should reach exact 256 MiB');

        const overPush = await postJson(ctx, baseUrl, '/api/media/stream/push', {
          stream_id: ceilStreamId,
          frame_bytes: 1,
        });
        ctx.assert.assertEqual(overPush.status, 413, 'Push exceeding 256 MiB cumulative ceiling must fail');
        ctx.assert.assertEqual(overPush.data.error, 'Oversize', 'Expected MediaError::Oversize');
        ctx.assert.assertEqual(overPush.data.buffered_bytes, 268435456, 'Oversize frame MUST fail BEFORE buffer growth');

        // 2. #5342 Magic-byte MIME verification
        const pngB64 = fs.readFileSync(media.validPngPath).toString('base64');
        const spoofB64 = fs.readFileSync(media.spoofedPngPath).toString('base64');
        const pngUp = await postJson(ctx, baseUrl, '/api/media/upload', { claimed_mime: 'image/png', data_b64: pngB64 });
        ctx.assert.assertEqual(pngUp.status, 200, 'Genuine PNG magic bytes must be accepted');
        const spoofUp = await postJson(ctx, baseUrl, '/api/media/upload', { claimed_mime: 'image/png', data_b64: spoofB64 });
        ctx.assert.assertEqual(spoofUp.status, 415, 'HTML <script> spoofed as image/png MUST be rejected');
        ctx.assert.assertEqual(spoofUp.data.error, 'mime_magic_mismatch', 'Expected mime_magic_mismatch');

        // 3. WebVTT captions without audio device + unauthorized withholding
        const capSeed = await postJson(ctx, baseUrl, '/api/media/captions/clip-1', {
          owner: 'alice',
          actor: 'alice',
          object_policy: ['alice', 'bob'],
          webvtt: 'WEBVTT\n\n00:00:00.000 --> 00:00:02.000\nID Media Caption Track\n\n00:00:02.000 --> 00:00:04.000\nGraceful degradation when audio device is unavailable.\n',
        });
        ctx.assert.assertEqual(capSeed.status, 201, 'WebVTT caption creation must return 201');
        const anonVtt = await getJson(ctx, baseUrl, '/api/media/captions/clip-1?audioDevice=none');
        ctx.assert.assertEqual(anonVtt.status, 403, 'Unauthenticated transcript must fail closed');
        const vttResp = await ctx.probes.http.httpRequest(`${baseUrl}/api/media/captions/clip-1?viewer=alice&audioDevice=none`, { timeoutMs: 5000 });
        ctx.assert.assertEqual(vttResp.status, 200, 'WebVTT endpoint must succeed without audio device');
        ctx.assert.assert(vttResp.text.startsWith('WEBVTT'), 'WebVTT must start with WEBVTT header');
        ctx.assert.assertIncludes(vttResp.text, '00:00:02.000 --> 00:00:04.000', 'WebVTT cue timestamp formatting required');
        const unauthVtt = await getJson(ctx, baseUrl, '/api/media/captions/clip-1?viewer=unauthorized');
        ctx.assert.assertEqual(unauthVtt.status, 403, 'Unauthorized transcript must be withheld');

        // 4. Instagram cross-app feed, D3 §5 anti-exfiltration & safe terminal ladder (real Kitty APC stripping)
        const igPost = await postJson(ctx, baseUrl, '/api/instagram/feed', {
          id: 'ig-post-1',
          author: 'alice',
          album_nest: 'nest-travel-album',
          media_ref: { mime: 'image/png', width: 1, height: 1 },
          caption: 'Sunset over the lake',
        });
        ctx.assert.assertEqual(igPost.status, 200, 'Instagram feed post creation must succeed');
        const igReply = await postJson(ctx, baseUrl, '/api/instagram/feed/reply', {
          post_id: 'ig-post-1',
          source_app: 'irc',
          author: 'bob',
          body: 'Great shot from #general!',
        });
        ctx.assert.assertEqual(igReply.status, 200, 'Instagram cross-app reply creation must succeed');
        const feed = await getJson(ctx, baseUrl, '/api/instagram/feed?album_nest=nest-travel-album');
        ctx.assert.assertEqual(feed.status, 200, 'Instagram feed must return 200');
        ctx.assert.assertEqual(feed.data.posts[0]?.album_nest, 'nest-travel-album', 'Instagram album must use nest projection');
        ctx.assert.assertEqual(feed.data.posts[0]?.replies?.[0]?.source_app, 'irc', 'Cross-app reply badge preserved');

        const exfil = await postJson(ctx, baseUrl, '/api/instagram/attach', {
          target: 'private-secret-1',
          target_private: true,
          caller_has_read_cap: false,
        });
        ctx.assert.assertEqual(exfil.status, 403, 'D3 §5 anti-exfiltration: cannot attach unreadable private target');

        const topBrightPng = buildValidPngBytes(4, 4, {
          pixelFn: (_x, y) => (y < 2 ? [255, 255, 255] : [0, 0, 0]),
        });
        const botBrightPng = buildValidPngBytes(4, 4, {
          pixelFn: (_x, y) => (y < 2 ? [0, 0, 0] : [255, 255, 255]),
        });
        const ladder = await postJson(ctx, baseUrl, '/api/media/terminal-ladder', {
          image_b64: Buffer.from(topBrightPng).toString('base64'),
          guest_caption: 'photo \x1b_Ga=T,f=100;AAAA\x1b\\ ok',
        });
        const ladderB = await postJson(ctx, baseUrl, '/api/media/terminal-ladder', {
          image_b64: Buffer.from(botBrightPng).toString('base64'),
          guest_caption: 'inverted',
        });
        ctx.assert.assertEqual(ladder.status, 200, 'Terminal ladder endpoint must return 200');
        ctx.assert.assertEqual(ladderB.status, 200, 'Terminal ladder second image must return 200');
        ctx.assert.assertDeepEqual(ladder.data.ladder, ['kitty', 'sixel', 'halfblock', 'ascii'], 'Terminal media ladder mismatch');
        ctx.assert.assert(typeof ladder.data.halfblock_preview === 'string' && ladder.data.halfblock_preview.length > 0, 'Pixel-derived halfblock preview must be non-empty');
        ctx.assert.assert(typeof ladder.data.ascii_preview === 'string' && ladder.data.ascii_preview.length > 0, 'Pixel-derived ASCII preview must be non-empty');
        ctx.assert.assertNotEqual(ladder.data.halfblock_preview, ladderB.data.halfblock_preview, 'Distinct PNGs MUST produce distinct halfblock previews');
        ctx.assert.assertNotEqual(ladder.data.ascii_preview, ladderB.data.ascii_preview, 'Distinct PNGs MUST produce distinct ASCII previews');
        ctx.assert.assertZeroEscBytes(ladder.data.halfblock_preview, 'terminal ladder halfblock');
        ctx.assert.assertZeroEscBytes(ladder.data.ascii_preview, 'terminal ladder ascii');
        ctx.assert.assertZeroEscBytes(ladder.data.rendered_text, 'terminal ladder sanitized guest caption');
        ctx.assert.assertIncludes(ladder.data.rendered_text, 'photo', 'Sanitized guest caption must preserve safe prefix');
        ctx.assert.assertIncludes(ladder.data.rendered_text, 'ok', 'Sanitized guest caption must preserve safe suffix');
        ctx.assert.assertNotIncludes(ladder.data.rendered_text, '_Ga=T', 'Raw guest Kitty APC escape sequence must be stripped');
      },
    },

    // T3-10
    {
      id: 't3.bidirectional_web_terminal_compat_renderer_fix',
      tier: 3,
      suite: 'platforms',
      features: [59, 61, 62, 55, 58],
      edgeCases: ['EC-1', 'EC-13'],
      title: 'Bidirectional Web<->Terminal compat: Chrome CDP renderer.mjs "length" & "len" spans + XSS safety + Web-as-Terminal [1]..[9] + /compat gateways',
      tags: ['tier3', 'renderer', 'dom', 'cdp', 'compat', 'stdio'],
      async run(ctx) {
        const baseUrl = resolveHttpBase(ctx);
        const rendererPath = ctx.targets?.rendererPath;
        ctx.assert.assertFileExists(rendererPath, 'renderer.mjs');
        const termCmd = resolveStdioCommand(ctx, 'e2e_web_as_terminal', 'Web-as-Terminal stdio CLI');

        // 1. Real headless Chrome CDP verification of BOTH canonical "length" and legacy "len" spans + XSS safety
        const xssPayload = 'Hi <img src=x onerror=window.__xss=1>';
        const renderRes = await ctx.probes.dom.verifyRendererScreenSpans(
          rendererPath,
          {
            kind: 'screen',
            version: 1,
            width: xssPayload.length,
            height: 2,
            rows: [xssPayload, 'Legacy len row'],
            styles: [
              [{ x: 0, length: 2, fg: 196, bg: 21, bold: true }],
              [{ x: 0, len: 6, fg: 46, bg: 0, bold: false }],
            ],
          },
          { timeoutMs: 15000 },
        );
        ctx.assert.assert(renderRes.ok, `renderer.mjs failed Screen JSON v1 spans (got ${renderRes.spanCount}/${renderRes.expectedSpans})`);
        ctx.assert.assertEqual(renderRes.pageErrors.length, 0, 'renderer.mjs must have 0 page errors');
        ctx.assert.assertEqual(renderRes.spans[0]?.text, 'Hi', 'Canonical "length" span must render "Hi"');
        ctx.assert.assert(Boolean(renderRes.spans[0]?.color), 'Canonical "length" span must set inline style.color');
        ctx.assert.assertEqual(renderRes.spans[0]?.fontWeight, '700', 'Bold span must set fontWeight 700');
        ctx.assert.assertEqual(renderRes.spans[1]?.text, 'Legacy', 'Legacy "len" span must still render');
        ctx.assert.assert(Boolean(renderRes.spans[1]?.color), 'Legacy "len" span must set inline style.color');
        ctx.assert.assertIncludes(renderRes.rows[0], '<img src=x onerror=window.__xss=1>', 'XSS markup must remain literal textContent');

        // 2. Web-as-Terminal numbered links [1]..[N] over stdio with ID_DISPLAY=text (0 ESC) + invalid ID_DISPLAY refusal
        const wat = await ctx.probes.stdio.runStdioSession({
          ...termCmd,
          env: { ID_DISPLAY: 'text' },
          lines: ['open /sample', 'follow 1', 'quit'],
          timeoutMs: 5000,
        });
        ctx.probes.stdio.assertCleanLineProtocol(wat, { minLines: 4, label: 'Web-as-Terminal stdio' });
        ctx.assert.assertMatch(wat.stdout, /\[1\]/, 'Web-as-Terminal must render numbered link [1]');
        ctx.assert.assertIncludes(wat.stdout, 'NAVIGATED: /apps/docs-viewer', 'Following link [1] must navigate cleanly');

        const badDisplay = await ctx.probes.stdio.runStdioSession({
          ...termCmd,
          env: { ID_DISPLAY: 'bogus' },
          lines: [],
          timeoutMs: 5000,
        });
        ctx.assert.assertNotEqual(badDisplay.exitCode, 0, 'Invalid ID_DISPLAY=bogus must exit non-zero');
        ctx.assert.assertEqual(
          badDisplay.stderr || badDisplay.stdout,
          'world: ID_DISPLAY must be one of: auto, alternate, primary, text\r\n',
          'Invalid ID_DISPLAY must emit exact refusal message',
        );

        // 3. /compat/gopher/* and /compat/gemini/* zero-WASM semantic HTML gateways
        const compatApp = ctx.targets?.apps?.['docs-viewer'] ? 'docs-viewer' : 'demo';
        for (const route of [`/compat/gopher/${compatApp}/next`, `/compat/gemini/${compatApp}/next`]) {
          const resp = await ctx.probes.http.httpRequest(`${baseUrl}${route}`, { timeoutMs: 5000 });
          ctx.assert.assertEqual(resp.status, 200, `${route} must return HTTP 200`);
          ctx.probes.http.assertZeroWasmSemanticHtml(resp.bytes, { allowEmbedSlot: false });
          if (compatApp === 'docs-viewer') {
            ctx.assert.assertIncludes(resp.text, 'Portable Document Export', `${route} must execute docs-viewer.wasm "next" transition`);
          }
        }
      },
    },

    // T3-11
    {
      id: 't3.composable_id_layout_dual_mode_tier_escalation',
      tier: 3,
      suite: 'layout',
      features: [50, 51, 54, 23, 38, 68],
      edgeCases: ['EC-3', 'EC-4'],
      title: 'Composable id-layout 12 presets, depth cap 16, Obsidian/File Explorer standalone vs embedded, and Tier 0->1->2->3 escalation & revocation',
      tags: ['tier3', 'layout', 'presets', 'introspection'],
      async run(ctx) {
        const baseUrl = resolveHttpBase(ctx);
        const obsWasm = resolveFirstWasm(ctx, ['e2e-journey-obsidian', 'obsidian', 'e2e-journey-layout'], 'web');
        const sess = await ctx.probes.wasm.WasmAppSession.open(obsWasm, { prefix: 'web', seed: 1n });
        ctx.assert.assert(sess.layout(1440, 900).length > 0, 'Standalone layout(1440,900) must render');
        ctx.assert.assert(sess.layout(60, 20).length > 0, 'Embedded leaf layout(60,20) must render');

        // 1. All 12 presets solve to non-overlapping integer geometry rects
        const presets = [
          'single', 'split_v', 'split_h', 'quarters', 'thirds_v', 'thirds_h',
          '1m3', '2m3', 'side_panel', 'multi_side_panel', 'tabbed', 'id-default-home',
        ];
        const vp = { x: 0, y: 0, w: 1440, h: 900 };
        for (const preset of presets) {
          const solved = await postJson(ctx, baseUrl, '/api/layout/solve', { preset, viewport: vp });
          ctx.assert.assertEqual(solved.status, 200, `Preset ${preset} must solve cleanly`);
          assertNonOverlappingIntegerRects(ctx, solved.data.rects, vp, `preset:${preset}`);
        }

        // Tiny/zero viewport clamping (no div-by-zero) + depth cap > 16 rejection
        for (const tiny of [{ x: 0, y: 0, w: 0, h: 0 }, { x: 0, y: 0, w: 1, h: 1 }]) {
          const tinyRes = await postJson(ctx, baseUrl, '/api/layout/solve', { preset: 'quarters', viewport: tiny });
          ctx.assert.assertEqual(tinyRes.status, 200, `Tiny viewport ${tiny.w}x${tiny.h} must clamp cleanly`);
        }
        let deepTree = { kind: 'Leaf', slot_id: 'deep', app_id: 'obsidian' };
        for (let d = 0; d < 18; d++) {
          deepTree = { kind: 'Split', dir: 'v', weights: [1], children: [deepTree] };
        }
        const deepRes = await postJson(ctx, baseUrl, '/api/layout/solve', { tree: deepTree, viewport: vp });
        ctx.assert.assertEqual(deepRes.status, 400, 'Nesting depth > 16 must be rejected');
        ctx.assert.assertEqual(deepRes.data.error, 'depth_limit_exceeded', 'Expected depth_limit_exceeded');

        // 2. Dual-mode hosting: Obsidian standalone (1440x900) vs embedded in outer 60x20 leaf slot + Embed purity (EC-3)
        const standalone = await postJson(ctx, baseUrl, '/api/layout/solve', { preset: 'multi_side_panel', viewport: { x: 0, y: 0, w: 1440, h: 900 } });
        ctx.assert.assertEqual(standalone.data.rects.length, 3, 'Standalone Obsidian multi_side_panel must yield 3 panes');
        const embedded = await postJson(ctx, baseUrl, '/api/layout/solve', { preset: 'multi_side_panel', viewport: { x: 10, y: 5, w: 60, h: 20 } });
        assertNonOverlappingIntegerRects(ctx, embedded.data.rects, { x: 10, y: 5, w: 60, h: 20 }, 'embedded-60x20');

        const embedPurity = await postJson(ctx, baseUrl, '/api/caps/compose', {
          mode: 'embed',
          parent: { id: 'outer-layout', capabilities: ['layout.self', 'embed.slot'] },
          child: { id: 'obsidian', capabilities: ['layout.self', 'graph.read'] },
        });
        ctx.assert.assertEqual(embedPurity.status, 200, 'Embed purity compose must succeed');
        ctx.assert.assertEqual(embedPurity.data.parent_effective?.is_pure, true, 'Embedding Obsidian inside pure outer layout must keep outer layout Pure');
        ctx.assert.assertEqual(embedPurity.data.child_effective?.is_pure, false, 'Embedded Obsidian child retains its Impure capabilities');
        ctx.assert.assertEqual(embedPurity.data.allow_direct_ipc, false, 'Embed mode must block direct cross-boundary IPC');
        const embedIpc = await postJson(ctx, baseUrl, '/api/caps/cross-boundary-call', {
          mode: 'embed',
          from: 'obsidian',
          to: 'outer-layout',
        });
        ctx.assert.assertEqual(embedIpc.status, 403, 'Direct call across Embed boundary must return 403');
        ctx.assert.assertEqual(embedIpc.data.code, 'isolation_boundary_violation', 'Embed boundary must emit isolation_boundary_violation');

        // 3. Register real host sessions in SessionPool before Tier 0 -> 1 -> 2 -> 3 escalation & revocation
        const t311Nonce = crypto.randomUUID().slice(0, 8);
        for (const sessSpec of [
          { session_id: `t311-obs-${t311Nonce}`, app_id: 'obsidian', slot_id: `slot-obs-${t311Nonce}`, page_id: 'workspace', status: 'foreground', x: 0, y: 0, width: 960, height: 900, focused: true },
          { session_id: `t311-fe-${t311Nonce}`, app_id: 'file-explorer', slot_id: `slot-fe-${t311Nonce}`, page_id: 'workspace', status: 'foreground', x: 960, y: 0, width: 480, height: 900, focused: false },
          { session_id: `t311-chess-${t311Nonce}`, app_id: 'chess', slot_id: `slot-chess-${t311Nonce}`, page_id: 'games', status: 'foreground', x: 0, y: 0, width: 720, height: 720, focused: false },
          { session_id: `t311-irc-${t311Nonce}`, app_id: 'irc', slot_id: `slot-irc-${t311Nonce}`, page_id: 'workspace', status: 'background', escalated: true },
        ]) {
          const reg = await postJson(ctx, baseUrl, '/api/sessions', sessSpec);
          ctx.assert.assertEqual(reg.status, 201, `Register host session ${sessSpec.session_id}`);
        }

        const t0 = await postJson(ctx, baseUrl, '/api/layout/introspect', { tier: 0, grants: [], slot_id: `slot-obs-${t311Nonce}` });
        ctx.assert.assertEqual(t0.status, 200, 'Tier 0 must succeed');
        ctx.assert.assertDeepEqual(t0.data.own_rect, { x: 0, y: 0, w: 960, h: 900 }, 'Tier 0 must reflect real session geometry');
        const t1Deny = await postJson(ctx, baseUrl, '/api/layout/introspect', { tier: 1, grants: [] });
        ctx.assert.assertEqual(t1Deny.status, 403, 'Tier 1 denied before grant');
        const t1Ok = await postJson(ctx, baseUrl, '/api/layout/introspect', { tier: 1, grants: ['layout.inspect.page'], requester: `t311-obs-${t311Nonce}` });
        ctx.assert.assertEqual(t1Ok.status, 200, 'Tier 1 granted must succeed');
        ctx.assert.assert(t1Ok.data.slots.length >= 2, 'Tier 1 must return current page slots');
        ctx.assert.assert(t1Ok.data.slots.some((s) => s.app_id === 'obsidian'), 'Tier 1 must include registered obsidian slot');
        ctx.assert.assert(t1Ok.data.slots.some((s) => s.app_id === 'file-explorer'), 'Tier 1 must include registered file-explorer slot');

        const t2Ok = await postJson(ctx, baseUrl, '/api/layout/introspect', { tier: 2, grants: ['layout.inspect.pages'] });
        ctx.assert.assertEqual(t2Ok.status, 200, 'Tier 2 granted must succeed');
        ctx.assert.assert(t2Ok.data.pages.length >= 2, 'Tier 2 must return workspace pages');
        ctx.assert.assert(t2Ok.data.pages.some((p) => p.page_id === 'workspace'), 'Tier 2 must include workspace page');
        ctx.assert.assert(t2Ok.data.pages.some((p) => p.page_id === 'games'), 'Tier 2 must include games page');

        const t3Wild = await postJson(ctx, baseUrl, '/api/layout/introspect', { tier: 3, grants: ['*'] });
        ctx.assert.assertEqual(t3Wild.status, 403, 'Tier 3 MUST reject wildcard *');
        const t3Ok = await postJson(ctx, baseUrl, '/api/layout/introspect', { tier: 3, grants: ['layout.inspect.background'] });
        ctx.assert.assertEqual(t3Ok.status, 200, 'Tier 3 explicit non-wildcard grant must succeed');
        ctx.assert.assert(t3Ok.data.background_sessions.length >= 1, 'Tier 3 must return background session metadata');
        ctx.assert.assert(t3Ok.data.background_sessions.some((s) => s.session_id === `t311-irc-${t311Nonce}`), 'Tier 3 must include registered background irc session');

        // Immediate revocation on next frame
        const t3Revoked = await postJson(ctx, baseUrl, '/api/layout/introspect', { tier: 3, grants: [] });
        ctx.assert.assertEqual(t3Revoked.status, 403, 'Revoking Tier 3 must immediately deny on next frame');
      },
    },

    // T3-12
    {
      id: 't3.permission_ux_two_key_gate_unknown_library_gate',
      tier: 3,
      suite: 'permissions',
      features: [66, 69, 70],
      edgeCases: ['EC-10', 'EC-16'],
      title: 'Play Store-style CapNotice, Two-Key Client Gate, CLASS_UNKNOWN fail-closed, and exhaustive compile-time library_gate',
      tags: ['tier3', 'permissions', 'cap-notice', 'two-key', 'library-gate'],
      async run(ctx) {
        const baseUrl = resolveHttpBase(ctx);

        // 1. Play Store-style CapNotice (client_side vs server_side separated, delta-only, no default choice, honesty line)
        const notice = await postJson(ctx, baseUrl, '/api/caps/notice', {
          baseline: ['layout.self', 'time.tick'],
          requested: ['layout.self', 'time.tick', 'http.fetch', 'client.file.read'],
          policy: 'grant-on-use',
        });
        ctx.assert.assertEqual(notice.status, 200, 'CapNotice endpoint must return 200');
        ctx.assert.assertEqual(notice.data.delta_count, 2, 'CapNotice must show delta-only new classes (N \\ B)');
        ctx.assert.assertEqual(notice.data.default_choice, null, 'NoticeChoice MUST have no Default');
        ctx.assert.assertEqual(notice.data.client_side.length, 1, 'client_side must isolate client.file.read');
        ctx.assert.assertEqual(notice.data.client_side[0].deniable, true, 'client_side notice entries must be deniable');
        ctx.assert.assertEqual(notice.data.server_side.length, 1, 'server_side must isolate http.fetch');
        ctx.assert.assertEqual(notice.data.server_side[0].deniable, false, 'server_side notice entries are disclosure-only');
        ctx.assert.assertEqual(
          notice.data.honesty_line,
          'This world may ask for more while you are connected; those requests are decided as they happen, not by this notice.',
          'Exact GRANT_ON_USE_HONESTY_LINE required for grant-on-use policy',
        );
        const explicitNotice = await postJson(ctx, baseUrl, '/api/caps/notice', {
          baseline: ['layout.self'],
          requested: ['layout.self', 'http.fetch'],
          policy: 'explicit',
        });
        ctx.assert.assertEqual(explicitNotice.status, 200, 'Explicit policy CapNotice must return 200');
        ctx.assert.assertEqual(explicitNotice.data.honesty_line, null, 'Explicit policy MUST omit GRANT_ON_USE_HONESTY_LINE (honesty_line === null)');

        // 2. Provider registry exit proof (EC-10)
        const cat = await getJson(ctx, baseUrl, '/api/caps/client-catalog');
        ctx.assert.assertDeepEqual(cat.data.entries, ['client.file.read', 'client.notify'], 'CLIENT_CATALOG_ENTRIES exact match');

        // 3. Two-Key Client Gate (world_grant ∩ local_user_opt_in, no grant-on-use for client)
        const gouClient = await postJson(ctx, baseUrl, '/api/caps/two-key-check', {
          capability: 'client.file.read',
          world_grant: true,
          local_user_opt_in: true,
          policy: 'grant-on-use',
        });
        ctx.assert.assertEqual(gouClient.status, 403, 'Grant-on-use must be forbidden for side:client');

        const worldOnly = await postJson(ctx, baseUrl, '/api/caps/two-key-check', {
          capability: 'client.file.read',
          world_grant: true,
          local_user_opt_in: false,
        });
        ctx.assert.assertEqual(worldOnly.status, 403, 'World grant alone MUST NOT satisfy Two-Key Client Gate');
        ctx.assert.assertEqual(worldOnly.data.gate, 'missing_local_user_opt_in', 'Must name missing local_user_opt_in gate');

        const localOnly = await postJson(ctx, baseUrl, '/api/caps/two-key-check', {
          capability: 'client.notify',
          world_grant: false,
          local_user_opt_in: true,
        });
        ctx.assert.assertEqual(localOnly.status, 403, 'Local opt-in alone MUST NOT satisfy Two-Key Client Gate');
        ctx.assert.assertEqual(localOnly.data.gate, 'missing_world_grant', 'Must name missing world_grant gate');

        const bothKeys = await postJson(ctx, baseUrl, '/api/caps/two-key-check', {
          capability: 'client.file.read',
          world_grant: true,
          local_user_opt_in: true,
        });
        ctx.assert.assertEqual(bothKeys.status, 200, 'Both keys present must satisfy Two-Key Client Gate');

        // 4. CLASS_UNKNOWN fail-closed
        const unk = await postJson(ctx, baseUrl, '/api/caps/classify', { capability: 'rogue.exfil.v9' });
        ctx.assert.assertEqual(unk.data.class_id, 'unknown', 'Unknown capability must resolve to CLASS_UNKNOWN');
        ctx.assert.assertEqual(unk.data.purity, 'Impure(Unknown)', 'Unknown capability must classify as Impure(Unknown)');
        ctx.assert.assertEqual(unk.data.disclosing, true, 'Unknown capability must be disclosing');
        ctx.assert.assertEqual(unk.data.subsumed_by_wildcard, false, 'CLASS_UNKNOWN must be subsumed by nothing');
        ctx.assert.assertEqual(
          unk.data.sentence,
          'Do something this version of the app cannot describe.',
          'Exact CLASS_UNKNOWN disclosing sentence required',
        );

        // 5. Compile-time library_gate exhaustive refusal
        const gate = await postJson(ctx, baseUrl, '/api/caps/library-gate', {
          platform_surface: ['layout.self', 'time.tick', 'http.fetch'],
          world_requested: ['layout.self'],
          transitive_reqs: ['time.tick', 'exec.python', 'rogue.exfil.v9'],
        });
        ctx.assert.assertEqual(gate.status, 400, 'library_gate must refuse unmet transitive requirements');
        ctx.assert.assertEqual(gate.data.code, 'import_requirement_unmet', 'Expected import_requirement_unmet');
        ctx.assert.assertEqual(gate.data.excess.length, 3, 'library_gate must list EVERY excess requirement without short-circuiting');
        const subreasons = gate.data.excess.map((e) => e.subreason).sort();
        ctx.assert.assertDeepEqual(subreasons, ['not_on_platform', 'not_requested', 'unknown_requirement'], 'All 3 gate subreasons required');
      },
    },

    // T3-13
    {
      id: 't3.core_graph_talk_page_version_pin_reco_read_authority',
      tier: 3,
      suite: 'knowledge',
      features: [25, 29, 49, 28],
      edgeCases: ['EC-6'],
      title: 'Core Graph multi-parent nest + Cobweb live vs snapshot + Per-Object Talk Page version pinning & hash chain + Recommendations read-authority filtering',
      tags: ['tier3', 'core-graph', 'talk-page', 'recommendations'],
      async run(ctx) {
        const baseUrl = resolveHttpBase(ctx);
        const docId = `doc-t313-${crypto.randomUUID().slice(0, 8)}`;

        // 1. Create Core Graph doc with multi-parent nests + pinned snapshot, then Talk Page post pinned to v1 BEFORE advancing to v2
        const cgCreate = await postJson(ctx, baseUrl, '/api/core-graph/object', {
          id: docId,
          title: 'Core Graph Document',
          body: 'Initial Cobweb source paragraph',
          owner: 'alice',
          actor: 'alice',
          object_policy: 'public',
          version: 'v1',
          nests: ['nest-research', 'nest-inbox'],
          pinned_snapshot_body: 'Initial Cobweb source paragraph',
        });
        ctx.assert.assertEqual(cgCreate.status, 200, 'Core Graph doc creation must succeed');

        const posted = await postJson(ctx, baseUrl, '/api/talk/post', {
          object_id: docId,
          pinned_version: 'v1',
          author: 'alice',
          body: 'Review comment anchored to v1',
        });
        ctx.assert.assertEqual(posted.status, 200, 'Talk page post must succeed');
        ctx.assert.assertEqual(posted.data.post.domain, 'id.talk-post/v1', 'Must use exact TALK_POST_DOMAIN');

        // Advance Core Graph doc to v2 -> Cobweb live updates, snapshot stays pinned, Talk post keeps v1 pin!
        await postJson(ctx, baseUrl, '/api/core-graph/edit', {
          id: docId,
          actor: 'alice',
          version: 'v2',
          body: 'Updated Cobweb live paragraph v2',
        });
        const cg = await getJson(ctx, baseUrl, `/api/core-graph/object?id=${encodeURIComponent(docId)}`);
        ctx.assert.assertEqual(cg.data.object_id, docId, 'Multi-parent nest must preserve single object_id identity');
        ctx.assert.assertIncludes(cg.data.also_in[0], 'also in', 'Multi-parent nest must expose "also in ..."');
        ctx.assert.assertEqual(cg.data.cobweb_live.body, 'Updated Cobweb live paragraph v2', 'Cobweb live must reflect v2 edit');
        ctx.assert.assertEqual(cg.data.cobweb_snapshot.body, 'Initial Cobweb source paragraph', 'Cobweb snapshot must remain pinned');

        const talkList = await getJson(ctx, baseUrl, `/api/talk/list?object_id=${encodeURIComponent(docId)}`);
        const anchored = talkList.data.posts.find((p) => p.id === posted.data.post.id);
        ctx.assert.assertEqual(anchored.pinned_version, 'v1', 'Talk post MUST keep pinned_version v1 (never silently retargeted to v2)');

        // Cross-author & cross-object supersede refused
        const crossAuthor = await postJson(ctx, baseUrl, '/api/talk/supersede', {
          target_post_id: anchored.id,
          author: 'bob',
          object_id: docId,
        });
        ctx.assert.assertEqual(crossAuthor.status, 403, 'Cross-author supersede must be refused');
        const crossObj = await postJson(ctx, baseUrl, '/api/talk/supersede', {
          target_post_id: anchored.id,
          author: 'alice',
          object_id: `${docId}-other`,
        });
        ctx.assert.assertEqual(crossObj.status, 403, 'Cross-object supersede must be refused');

        // Tombstone redaction preserves hash chain, whereas 1-byte tamper breaks verify_chain signature
        const redactRes = await postJson(ctx, baseUrl, '/api/talk/redact', { post_id: anchored.id });
        ctx.assert.assertEqual(redactRes.data.entry.body, null, 'Redaction must drop body');
        ctx.assert.assertEqual(redactRes.data.entry.body_hash, anchored.body_hash, 'Redaction must preserve body_hash');
        const chainOk = await postJson(ctx, baseUrl, '/api/talk/verify-chain', { object_id: docId });
        ctx.assert.assertEqual(chainOk.data.ok, true, 'Hash-chained changelog must stay valid after tombstone redaction');
        ctx.assert.assertEqual(chainOk.data.verified_count, 1, 'Isolated per-object changelog must contain exactly 1 verified entry');

        const tamperedEntry = { ...redactRes.data.entry, author: 'mallory' };
        const chainBad = await postJson(ctx, baseUrl, '/api/talk/verify-chain', { entries: [tamperedEntry] });
        ctx.assert.assertEqual(chainBad.data.ok, false, '1-byte tamper in changelog entry MUST fail verify_chain');
        ctx.assert.assertEqual(chainBad.data.error, 'chain_tamper_detected', 'Tampered genesis entry must fail cryptographic signature verification');

        // 2. Dynamically ingest 11 subject-scoped recommendation edges, then verify read-authority filtering,
        //    no self-reco, 48h TTL, k=5 floor, opt-out & <=20% popularity cap
        const ingestRes = await postJson(ctx, baseUrl, '/api/recommendations/edges', {
          edges: [
            { subject_id: docId, object_id: docId, title: 'Self', signal: 'cooccur', score: 0.99, is_public: true, cohort_k: 20, age_hours: 1 },
            { subject_id: docId, object_id: 'private-secret-99', title: 'Private Secret', signal: 'cooccur', score: 0.95, readable_by: ['authorized-member'], is_public: false, cohort_k: 12, age_hours: 2 },
            { subject_id: docId, object_id: 'expired-old-1', title: 'Expired Edge', signal: 'cooccur', score: 0.90, is_public: true, cohort_k: 12, age_hours: 72, expires_at_ms: Date.now() - 1000 },
            { subject_id: docId, object_id: 'low-k-anon-1', title: 'Low K Anon', signal: 'similar-user', score: 0.88, is_public: true, cohort_k: 3, age_hours: 3 },
            { subject_id: docId, object_id: 'sim-valid-1', title: 'Sim Valid', signal: 'similar-user', score: 0.85, is_public: true, cohort_k: 8, age_hours: 4 },
            { subject_id: docId, object_id: 'co-valid-1', title: 'Co Valid 1', signal: 'cooccur', score: 0.80, is_public: true, cohort_k: 15, age_hours: 5 },
            { subject_id: docId, object_id: 'co-valid-2', title: 'Co Valid 2', signal: 'content', score: 0.78, is_public: true, cohort_k: 15, age_hours: 6 },
            { subject_id: docId, object_id: 'co-valid-3', title: 'Co Valid 3', signal: 'content', score: 0.75, is_public: true, cohort_k: 15, age_hours: 7 },
            { subject_id: docId, object_id: 'co-valid-4', title: 'Co Valid 4', signal: 'cooccur', score: 0.72, is_public: true, cohort_k: 15, age_hours: 8 },
            { subject_id: docId, object_id: 'pop-top1-a', title: 'Pop Top1 A', signal: 'cooccur', score: 0.92, is_public: true, cohort_k: 50, age_hours: 2, top1_pct: true },
            { subject_id: docId, object_id: 'pop-top1-b', title: 'Pop Top1 B', signal: 'cooccur', score: 0.91, is_public: true, cohort_k: 45, age_hours: 2, top1_pct: true },
          ],
        });
        ctx.assert.assertEqual(ingestRes.status, 201, 'POST /api/recommendations/edges must ingest candidate edges');

        // Positive control: authorized-member DOES see private-secret-99
        const recAuth = await getJson(ctx, baseUrl, `/api/recommendations?subject=${encodeURIComponent(docId)}&viewer=authorized-member&opt_out=false`);
        const idsAuth = recAuth.data.items.map((x) => x.object_id);
        ctx.assert.assertIncludes(idsAuth, 'private-secret-99', 'Authorized viewer MUST see readable private object');

        const recOut = await getJson(ctx, baseUrl, `/api/recommendations?subject=${encodeURIComponent(docId)}&viewer=outsider&opt_out=false`);
        const idsOut = recOut.data.items.map((x) => x.object_id);
        ctx.assert.assertNotIncludes(idsOut, 'private-secret-99', 'Private unreadable object MUST NEVER appear in outsider recommendations');
        ctx.assert.assertNotIncludes(idsOut, docId, 'Self-recommendation forbidden');
        ctx.assert.assertNotIncludes(idsOut, 'expired-old-1', 'Expired (>48h TTL) reco edge must be dropped');
        ctx.assert.assertNotIncludes(idsOut, 'low-k-anon-1', 'similar-user edge with k < 5 must be dropped');
        ctx.assert.assertIncludes(idsOut, 'sim-valid-1', 'Valid k >= 5 similar-user edge should appear when opted-in');
        const topPopCount = recOut.data.items.filter((x) => x.top1_pct).length;
        ctx.assert.assert(topPopCount / recOut.data.items.length <= 0.2, 'Top-1% popularity cap must be <= 20% of slots');

        const recOptOut = await getJson(ctx, baseUrl, `/api/recommendations?subject=${encodeURIComponent(docId)}&viewer=outsider&opt_out=true`);
        ctx.assert.assert(
          recOptOut.data.items.every((x) => x.signal !== 'similar-user'),
          'Opt-out must exclude all similar-user recommendations',
        );
        ctx.assert.assert(
          recOptOut.data.items.some((x) => x.signal === 'cooccur'),
          'Opt-out must retain public cooccur recommendations',
        );
      },
    },

    // T3-14
    {
      id: 't3.deterministic_physics_replay_game_post_handoff_fork',
      tier: 3,
      suite: 'games',
      features: [5, 6, 8, 13],
      edgeCases: ['EC-2', 'EC-15'],
      title: 'Deterministic fixed-point Asteroids/Pacifism replay across fresh WASM & stdio instances + GamePost/Turn/SavePoint/Handoff/Fork attestation',
      tags: ['tier3', 'physics', 'determinism', 'wasm', 'boards'],
      async run(ctx) {
        const baseUrl = resolveHttpBase(ctx);
        const astPath = requireWasmTarget(ctx, 'asteroids', 'web');
        const pacPath = requireWasmTarget(ctx, 'pacifism', 'web');

        const drive = (sess, steps) => {
          for (const st of steps) {
            if (st.host) sess.sendHostEvent(st.host);
            else sess.update(st.p, st.v);
          }
        };

        // 1. Asteroids: dual fresh WasmAppSession determinism + toroidal wrap + asteroid split + mid-run snapshot/restore continuation
        const astTrace = [
          { p: 1, v: 'w' }, { p: 1, v: 'w' }, { p: 1, v: ' ' }, { p: 1, v: ' ' }, { p: 1, v: ' ' },
          { host: { cap: 'time.tick', now: 100, interval: 100 } },
          { host: { cap: 'time.tick', now: 200, interval: 100 } },
          { p: 1, v: 'h' },
          { host: { cap: 'time.tick', now: 300, interval: 100 } },
          { p: 1, v: 'a' }, { p: 1, v: 'w' },
          { host: { cap: 'time.tick', now: 400, interval: 100 } },
          { host: { cap: 'time.tick', now: 500, interval: 100 } },
          { host: { cap: 'time.tick', now: 600, interval: 100 } },
        ];
        const a1 = await ctx.probes.wasm.WasmAppSession.open(astPath, { prefix: 'web', seed: 1337n });
        const a2 = await ctx.probes.wasm.WasmAppSession.open(astPath, { prefix: 'web', seed: 1337n });
        drive(a1, astTrace);
        drive(a2, astTrace);
        ctx.assert.assertEqual(a1.recordsRaw(), a2.recordsRaw(), 'Asteroids WASM dual replay recordsRaw() must be byte-for-byte identical');
        ctx.assert.assertEqual(a1.view(), a2.view(), 'Asteroids WASM dual replay view() must be byte-for-byte identical');
        ctx.assert.assertEqual(a1.snapshot(), a2.snapshot(), 'Asteroids WASM dual replay snapshot() must be byte-for-byte identical');

        const aMid = await ctx.probes.wasm.WasmAppSession.open(astPath, { prefix: 'web', seed: 1337n });
        drive(aMid, astTrace.slice(0, 7));
        const midSnap = aMid.snapshot();
        const aRestored = await ctx.probes.wasm.WasmAppSession.open(astPath, { prefix: 'web', seed: 9999n });
        aRestored.restore(midSnap);
        drive(aRestored, astTrace.slice(7));
        ctx.assert.assertEqual(aRestored.recordsRaw(), a1.recordsRaw(), 'Post-restore Asteroids continuation MUST match continuous run byte-for-byte');
        ctx.assert.assertEqual(aRestored.snapshot(), a1.snapshot(), 'Post-restore Asteroids snapshot MUST match continuous run');

        const astRec = a1.records();
        ctx.assert.assert(
          Number.isSafeInteger(astRec.ship_x) && astRec.ship_x >= 0 && astRec.ship_x < astRec.arena_w,
          'Toroidal wraparound must keep ship_x within [0, arena_w) in integer fixed-point',
        );
        ctx.assert.assert(
          Number.isSafeInteger(astRec.ship_y) && astRec.ship_y >= 0 && astRec.ship_y < astRec.arena_h,
          'Toroidal wraparound must keep ship_y within [0, arena_h) in integer fixed-point',
        );
        ctx.assert.assert(
          astRec.medium_count > 0 || astRec.small_count > 0,
          'Laser fire must split asteroids into medium/small fragments',
        );

        // 2. Pacifism: dual fresh WasmAppSession determinism + gate multiplier chain + fatal gate-post hit & clean restart
        const pacTrace = [
          { p: 1, v: 'd' }, { p: 1, v: 'd' }, { p: 1, v: 'd' }, { p: 1, v: 'd' }, { p: 1, v: 'd' },
          { host: { cap: 'time.tick', now: 100, interval: 100 } },
        ];
        const p1 = await ctx.probes.wasm.WasmAppSession.open(pacPath, { prefix: 'web', seed: 2026n });
        const p2 = await ctx.probes.wasm.WasmAppSession.open(pacPath, { prefix: 'web', seed: 2026n });
        drive(p1, pacTrace);
        drive(p2, pacTrace);
        ctx.assert.assertEqual(p1.recordsRaw(), p2.recordsRaw(), 'Pacifism WASM dual replay recordsRaw() must be byte-for-byte identical');
        ctx.assert.assertEqual(p1.snapshot(), p2.snapshot(), 'Pacifism WASM dual replay snapshot() must be byte-for-byte identical');
        const pMid = await ctx.probes.wasm.WasmAppSession.open(pacPath, { prefix: 'web', seed: 2026n });
        drive(pMid, pacTrace.slice(0, 3));
        const pRestored = await ctx.probes.wasm.WasmAppSession.open(pacPath, { prefix: 'web', seed: 9999n });
        pRestored.restore(pMid.snapshot());
        drive(pRestored, pacTrace.slice(3));
        ctx.assert.assertEqual(pRestored.recordsRaw(), p1.recordsRaw(), 'Post-restore Pacifism continuation MUST match continuous run');
        ctx.assert.assert(p1.records().multiplier > 1, 'Pacifism gate pass must increment multiplier chain');

        const pDead = await ctx.probes.wasm.WasmAppSession.open(pacPath, { prefix: 'web', seed: 2026n });
        pDead.update(1, 'w');
        pDead.update(1, 'w');
        for (let i = 0; i < 5; i++) pDead.update(1, 'd');
        pDead.sendHostEvent({ cap: 'time.tick', now: 100, interval: 100 });
        ctx.assert.assertEqual(pDead.records().phase, 'lost', 'Gate-post hit must reach clean lost state');
        pDead.update(1, 'r');
        ctx.assert.assertEqual(pDead.records().phase, 'playing', 'Restart after gate-post loss must cleanly reset to playing');

        // 3. Playable Board Posts & Succession Saves (#2053, #2054)
        const pkg = { hash: 'blake3:deadbeef01', version: '1.0.0' };
        const participants = [{ author: 'alice', role: 'p1' }, { author: 'bob', role: 'p2' }];
        const gp = await postJson(ctx, baseUrl, '/api/boards/game/lifecycle', {
          op: 'create_post',
          package: pkg,
          participants,
        });
        ctx.assert.assertEqual(gp.data.auto_executed, false, 'GamePost must be data-only and never auto-execute');

        const selfAcc = await postJson(ctx, baseUrl, '/api/boards/game/lifecycle', {
          op: 'accept_challenge',
          post_author: 'alice',
          acceptor: 'alice',
        });
        ctx.assert.assertEqual(selfAcc.status, 403, 'Author cannot accept own GamePost challenge');

        const wrongTurn = await postJson(ctx, baseUrl, '/api/boards/game/lifecycle', {
          op: 'submit_turn',
          participants,
          turn_index: 1,
          signer: 'alice', // index 1 % 2 === 1 -> must be bob!
          prev_turn: 'turn-0',
          action: 'thrust',
        });
        ctx.assert.assertEqual(wrongTurn.status, 403, 'GameTurn wrong-seat signer MUST be rejected');
        ctx.assert.assertEqual(wrongTurn.data.error, 'wrong_turn_signer', 'Expected wrong_turn_signer');

        // Competing turns on same prev_turn preserved as branches
        const br1 = await postJson(ctx, baseUrl, '/api/boards/game/lifecycle', {
          op: 'submit_turn', participants, turn_index: 1, signer: 'bob', prev_turn: 'turn-0', action: 'left',
        });
        const br2 = await postJson(ctx, baseUrl, '/api/boards/game/lifecycle', {
          op: 'submit_turn', participants, turn_index: 1, signer: 'bob', prev_turn: 'turn-0', action: 'right',
        });
        ctx.assert.assertNotEqual(br1.data.branch_id, br2.data.branch_id, 'Competing turns must preserve distinct branch IDs');

        // SavePoint package hash+version match + hash-only (no raw blob)
        const badSp = await postJson(ctx, baseUrl, '/api/boards/game/lifecycle', {
          op: 'save_point', author: 'alice', package: { hash: 'blake3:wrong', version: '1.0.0' }, expected_package: pkg, frontier: 't1', state_hash: 'h1',
        });
        ctx.assert.assertEqual(badSp.status, 400, 'SavePoint package mismatch must be rejected');
        const goodSp = await postJson(ctx, baseUrl, '/api/boards/game/lifecycle', {
          op: 'save_point', author: 'alice', package: pkg, expected_package: pkg, frontier: 't1', state_hash: 'h1',
        });
        ctx.assert.assertEqual(goodSp.status, 200, 'Valid SavePoint must succeed');

        // Handoff + Fork seat/provenance preservation
        const badHo = await postJson(ctx, baseUrl, '/api/boards/game/lifecycle', {
          op: 'handoff', actor: 'bob', save_point_author: 'alice', recipient: 'carol',
        });
        ctx.assert.assertEqual(badHo.status, 403, 'Only save-point author may initiate handoff');
        const badHoAcc = await postJson(ctx, baseUrl, '/api/boards/game/lifecycle', {
          op: 'accept_handoff', actor: 'dave', named_recipient: 'carol',
        });
        ctx.assert.assertEqual(badHoAcc.status, 403, 'Only named recipient may accept handoff');

        const forkOk = await postJson(ctx, baseUrl, '/api/boards/game/lifecycle', {
          op: 'fork',
          save_point: 'sp-1',
          fork_author: 'bob',
          original_participants: participants,
          fork_participants: [{ author: 'alice', role: 'p1' }, { author: 'bob', role: 'p2' }],
          turn_index: 1,
        });
        ctx.assert.assertEqual(forkOk.status, 200, 'Seated participant fork must succeed');
        ctx.assert.assertEqual(forkOk.data.fork.save_point, 'sp-1', 'Fork must cite source save_point provenance');
        ctx.assert.assertEqual(forkOk.data.fork.next_signer, 'bob', 'Fork must preserve phase-aligned signer rotation');
      },
    },

    // T3-15
    {
      id: 't3.git_dco_conform_manifest_drive_parity_am_replay',
      tier: 3,
      suite: 'pipeline',
      features: [71, 72, 73, 30],
      edgeCases: ['EC-12'],
      title: 'Full Git DCO + .conform.yaml + format-patch --binary + PR_SERIES_MANIFEST (#30 Bedside & Away) + Drive parity + isolated git am replay',
      tags: ['tier3', 'pipeline', 'git', 'dco', 'manifest', 'drive'],
      async run(ctx) {
        if (!ctx.repoRoot || !fs.existsSync(path.join(ctx.repoRoot, '.git'))) {
          ctx.assert.missingArtifact('git repository (.git)', ctx.repoRoot);
        }
        const manifestJsonPath = ctx.targets?.manifestJson ?? path.join(ctx.repoRoot, 'PR_SERIES_MANIFEST.json');
        const manifestMdPath = ctx.targets?.manifestMd ?? path.join(ctx.repoRoot, 'PR_SERIES_MANIFEST.md');
        ctx.assert.assertFileExists(manifestJsonPath, 'PR_SERIES_MANIFEST.json');
        ctx.assert.assertFileExists(manifestMdPath, 'PR_SERIES_MANIFEST.md');

        const gp = ctx.probes.git_drive;
        // 1. Linear rebased history + .conform.yaml (agents forbidden) + DCO trailer
        const conformRes = gp.verifyCommitsConformAndDco(ctx.repoRoot, {
          baseRef: ctx.baseRef,
          headRef: ctx.headRef,
          requireConform: true,
          requireLinear: true,
          forbidAgentsScope: true,
        });
        ctx.assert.assertNoViolations(conformRes, 'verifyCommitsConformAndDco');

        // 2. Deterministic format-patch --binary
        const patchDir = ctx.mkTempDir('t3-15-patches-');
        const fpRes = gp.generateFormatPatches(ctx.repoRoot, {
          baseRef: ctx.baseRef,
          headRef: ctx.headRef,
          outDir: patchDir,
          expectedCommits: conformRes.data.commits,
        });
        ctx.assert.assertNoViolations(fpRes, 'generateFormatPatches');

        // 3. PR_SERIES_MANIFEST.{json,md} parity + Feature #30 Bedside & Away (#11967) triage
        const manRes = gp.verifyPrSeriesManifest({
          repoPath: ctx.repoRoot,
          baseRef: ctx.baseRef,
          headRef: ctx.headRef,
          manifestJsonPath,
          manifestMdPath,
          expectedCommits: conformRes.data.commits,
          expectedPatches: fpRes.patches,
          requireFeature30Triage: true,
        });
        ctx.assert.assertNoViolations(manRes, 'verifyPrSeriesManifest');

        // 4. Drive 1:1 parity (explicit mode + drivePath + resolved branchName)
        const resolvedBranch = normalizeBranchCandidate(ctx.branchName)
          ?? resolveGitBranchName(ctx.repoRoot, ctx.headRef, manifestJsonPath);
        const driveRes = gp.verifyDriveParity({
          expectedPatches: fpRes.patches,
          mode: ctx.driveMode,
          drivePath: ctx.drivePath,
          driveRepoName: ctx.driveRepoName ?? 'developing-today-code',
          driveRootId: ctx.driveRootId ?? manRes.data?.manifest?.drive_root_id ?? DEFAULT_DRIVE_ROOT_ID,
          branchName: resolvedBranch,
          branchFolderId: ctx.branchFolderId ?? null,
        });
        ctx.assert.assertNoViolations(driveRes, 'verifyDriveParity');

        // 5. Isolated read-only git am replay (NO --3way) proving exact HEAD^{tree} match
        const replayRes = gp.verifyReadOnlyGitAmReplay({
          repoPath: ctx.repoRoot,
          baseRef: ctx.baseRef,
          headRef: ctx.headRef,
          patchPaths: fpRes.patches.map((p) => p.fullPath),
        });
        ctx.assert.assertNoViolations(replayRes, 'verifyReadOnlyGitAmReplay');
        ctx.assert.assertEqual(replayRes.data.treeMatches, true, 'Replayed HEAD^{tree} MUST match target HEAD^{tree}');
      },
    },
  ];
}
